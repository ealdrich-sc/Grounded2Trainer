//! Unreal's global FNamePool.

use std::cell::RefCell;
use std::collections::HashMap;

use g2_memory::{is_user_ptr, le, MemoryExt, ModuleImage, SharedMemory};

/// FNameEntryAllocator: lock(8) CurrentBlock(4) ByteCursor(4) Blocks[]
const BLOCKS_OFFSET: u64 = 0x10;
/// 65536 slots * stride 2
const BLOCK_BYTES: usize = 0x20000;
const STRIDE: usize = 2;

/// Reads Unreal's global FNamePool from the game process. Caches blocks and resolved names
/// (interior mutability: all methods take `&self`; not `Sync`, use from one thread at a time).
pub struct NamePool {
    memory: SharedMemory,
    address: u64,
    blocks: RefCell<HashMap<i32, Vec<u8>>>,
    cache: RefCell<HashMap<i32, String>>,
}

impl NamePool {
    /// Address of the pool global in the game module.
    pub fn address(&self) -> u64 {
        self.address
    }

    /// Locates the pool by shape rather than by code signature: a global whose first block
    /// starts with the entry "None" followed by "ByteProperty".
    pub fn find(memory: SharedMemory, image: &ModuleImage) -> Option<NamePool> {
        let d = &image.data;
        let mut head = [0u8; 0x20];
        for s in image.sections.iter().filter(|s| s.writable) {
            let end = (s.rva + s.size).min(d.len()) as i64 - 0x18;
            let mut off = (s.rva + 7) & !7;
            while (off as i64) < end {
                let current_block = le::u32_at(d, off + 8);
                let cursor = le::u32_at(d, off + 12);
                let block0 = le::u64_at(d, off + BLOCKS_OFFSET as usize);
                let candidate = current_block < 0x2000
                    && cursor as usize <= BLOCK_BYTES
                    && is_user_ptr(block0)
                    && !image.contains(block0)
                    && memory.try_read(block0, &mut head);
                if candidate {
                    if let Some(next) = is_entry(&head, 0, "None") {
                        if is_entry(&head, next, "ByteProperty").is_some() {
                            return Some(NamePool {
                                memory,
                                address: image.to_address(off),
                                blocks: RefCell::default(),
                                cache: RefCell::default(),
                            });
                        }
                    }
                }
                off += 8;
            }
        }
        None
    }

    /// Resolves an FName comparison index to its string ("" when invalid).
    pub fn get(&self, index: i32) -> String {
        if index < 0 {
            return String::new();
        }
        if let Some(cached) = self.cache.borrow().get(&index) {
            return cached.clone();
        }
        let name = self.read(index, true);
        if !name.is_empty() {
            self.cache.borrow_mut().insert(index, name.clone());
        }
        name
    }

    /// Resolves an 8-byte FName (index + number) the way Unreal prints it, e.g. "Foo_3".
    pub fn get_numbered(&self, index: i32, number: i32) -> String {
        let name = self.get(index);
        if number > 0 {
            format!("{name}_{}", number - 1)
        } else {
            name
        }
    }

    fn read(&self, index: i32, mut allow_reload: bool) -> String {
        let block_index = index >> 16;
        let offset = (index & 0xFFFF) as usize * STRIDE;
        if !self.blocks.borrow().contains_key(&block_index) {
            if block_index as u32 > self.memory.read_u32(self.address + 8) {
                return String::new(); // beyond CurrentBlock: not a real name
            }
            let ptr = self.memory.read_ptr(self.address + BLOCKS_OFFSET + block_index as u64 * 8);
            let Some(block) = self.memory.read_bytes(ptr, BLOCK_BYTES) else {
                return String::new();
            };
            self.blocks.borrow_mut().insert(block_index, block);
            allow_reload = false;
        }
        let decoded = {
            let blocks = self.blocks.borrow();
            let block = &blocks[&block_index];
            let header = le::u16_at(block, offset);
            let len = (header >> 6) as usize;
            let wide = header & 1 != 0;
            let bytes = if wide { len * 2 } else { len };
            if len == 0 || offset + 2 + bytes > block.len() {
                None
            } else {
                let raw = &block[offset + 2..offset + 2 + bytes];
                Some(if wide {
                    let units: Vec<u16> = raw.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
                    String::from_utf16_lossy(&units)
                } else {
                    raw.iter().map(|&b| b as char).collect() // Latin-1
                })
            }
        };
        match decoded {
            Some(s) => s,
            None => {
                // The newest block keeps growing after it was cached; refresh once.
                if !allow_reload {
                    return String::new();
                }
                self.blocks.borrow_mut().remove(&block_index);
                self.read(index, false)
            }
        }
    }
}

fn is_entry(block: &[u8], at: usize, expected: &str) -> Option<usize> {
    let header = le::u16_at(block, at);
    let len = (header >> 6) as usize;
    if header & 1 != 0 || len != expected.len() || at + 2 + len > block.len() {
        return None;
    }
    if &block[at + 2..at + 2 + len] != expected.as_bytes() {
        return None;
    }
    Some((at + 2 + len + STRIDE - 1) & !(STRIDE - 1))
}
