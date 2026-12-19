//! Unreal's global object table (FUObjectArray / FChunkedFixedUObjectArray).

use g2_memory::{is_user_ptr, le, MemoryExt, ModuleImage, SharedMemory};

/// Header fields common to every UObject.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct ObjectHeader {
    pub address: u64,
    pub index: i32,
    pub class: u64,
    pub name_index: i32,
    pub name_number: i32,
    pub outer: u64,
}

const CHUNK_ELEMENTS: usize = 0x10000;

/// Reads Unreal's global object table.
pub struct ObjectArray {
    memory: SharedMemory,
    address: u64,
    item_size: usize,
    item_object_offset: usize,
}

impl ObjectArray {
    pub const OFF_INDEX: u64 = 0x0C;
    pub const OFF_CLASS: u64 = 0x10;
    pub const OFF_NAME: u64 = 0x18;
    pub const OFF_OUTER: u64 = 0x20;
    pub const HEADER_SIZE: usize = 0x28;

    /// Address of the embedded FChunkedFixedUObjectArray (Objects**, PreAllocated, Max, Num, MaxChunks, NumChunks).
    pub fn address(&self) -> u64 {
        self.address
    }
    pub fn item_size(&self) -> usize {
        self.item_size
    }
    /// Offset of the UObject pointer inside each table item (0 on older engines, 8 on newer ones).
    pub fn item_object_offset(&self) -> usize {
        self.item_object_offset
    }

    /// Number of slots in use (live and free).
    pub fn count(&self) -> i32 {
        self.memory.read_i32(self.address + 0x14)
    }

    /// Locates the table by shape: consistent element/chunk counts, and objects whose InternalIndex matches their slot.
    /// Also detects the item size (0x18, 0x10, 0x14, 0x20) and the object pointer offset inside an item (0 or 8).
    pub fn find(memory: SharedMemory, image: &ModuleImage) -> Option<ObjectArray> {
        let d = &image.data;
        for s in image.sections.iter().filter(|s| s.writable) {
            let end = (s.rva + s.size).min(d.len()) as i64 - 0x20;
            let mut off = (s.rva + 7) & !7;
            while (off as i64) < end {
                let here = off;
                off += 8;
                let objects = le::u64_at(d, here);
                let max = le::i32_at(d, here + 0x10);
                let num = le::i32_at(d, here + 0x14);
                let max_chunks = le::i32_at(d, here + 0x18);
                let num_chunks = le::i32_at(d, here + 0x1C);
                if !is_user_ptr(objects) || image.contains(objects) {
                    continue;
                }
                if num < 1000 || num > max || max > 0x0400_0000 {
                    continue;
                }
                if num_chunks < 1 || num_chunks > max_chunks {
                    continue;
                }
                let ce = CHUNK_ELEMENTS as i32;
                // Chunks are never released, so more can be in use than the current count needs.
                if num_chunks < (num + ce - 1) / ce {
                    continue;
                }
                if max_chunks != max / ce && max_chunks != max / ce + 1 {
                    continue;
                }
                let chunk0 = memory.read_ptr(objects);
                for item_size in [0x18usize, 0x10, 0x14, 0x20] {
                    for object_offset in [0usize, 8] {
                        if object_offset + 8 <= item_size && looks_valid(&memory, chunk0, item_size, object_offset) {
                            return Some(ObjectArray {
                                memory,
                                address: image.to_address(here),
                                item_size,
                                item_object_offset: object_offset,
                            });
                        }
                    }
                }
            }
        }
        None
    }

    /// Reads the header of every live object. Takes on the order of a second for a full game.
    pub fn snapshot(&self) -> Vec<ObjectHeader> {
        let count = self.count().max(0) as usize;
        let mut result = Vec::with_capacity(count);
        let chunk_table = self.memory.read_ptr(self.address);
        let mut header = [0u8; Self::HEADER_SIZE];
        let mut first = 0usize;
        while first < count {
            let n = CHUNK_ELEMENTS.min(count - first);
            let chunk = self.memory.read_ptr(chunk_table + (first / CHUNK_ELEMENTS) as u64 * 8);
            if let Some(items) = self.memory.read_bytes(chunk, n * self.item_size) {
                for i in 0..n {
                    let obj = le::u64_at(&items, i * self.item_size + self.item_object_offset);
                    if !is_user_ptr(obj) || !self.memory.try_read(obj, &mut header) {
                        continue;
                    }
                    let h = parse_header(obj, &header);
                    if h.index as i64 != (first + i) as i64 {
                        continue; // slot was reused mid-read
                    }
                    result.push(h);
                }
            }
            first += CHUNK_ELEMENTS;
        }
        result
    }

    /// Live read of one object's header; `None` when not a readable user pointer.
    pub fn read_header(&self, obj: u64) -> Option<ObjectHeader> {
        let mut header = [0u8; Self::HEADER_SIZE];
        if !is_user_ptr(obj) || !self.memory.try_read(obj, &mut header) {
            return None;
        }
        Some(parse_header(obj, &header))
    }
}

fn parse_header(obj: u64, h: &[u8]) -> ObjectHeader {
    ObjectHeader {
        address: obj,
        index: le::i32_at(h, ObjectArray::OFF_INDEX as usize),
        class: le::u64_at(h, ObjectArray::OFF_CLASS as usize),
        name_index: le::i32_at(h, ObjectArray::OFF_NAME as usize),
        name_number: le::i32_at(h, ObjectArray::OFF_NAME as usize + 4),
        outer: le::u64_at(h, ObjectArray::OFF_OUTER as usize),
    }
}

fn looks_valid(memory: &SharedMemory, chunk0: u64, item_size: usize, object_offset: usize) -> bool {
    if !is_user_ptr(chunk0) {
        return false;
    }
    (0..6).all(|i| {
        let obj = memory.read_ptr(chunk0 + (i * item_size + object_offset) as u64);
        memory.try_read_value::<i32>(obj + ObjectArray::OFF_INDEX) == Some(i as i32)
    })
}
