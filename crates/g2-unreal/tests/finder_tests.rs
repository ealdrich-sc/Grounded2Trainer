//! Port of tests/G2.Tests/UnrealFinderTests.cs: the name pool and object table are found by shape
//! in a synthetic module.

use std::sync::Arc;

use g2_memory::fake::FakeMemory;
use g2_memory::{ModuleImage, SharedMemory};
use g2_unreal::{NamePool, ObjectArray};

const IMAGE_BASE: u64 = 0x1_4000_0000;
const DATA_RVA: usize = 0x1000;

fn put(buf: &mut [u8], at: usize, bytes: &[u8]) {
    buf[at..at + bytes.len()].copy_from_slice(bytes);
}

/// A PE header with one writable ".data" section at DATA_RVA.
fn build_image() -> Vec<u8> {
    let mut image = vec![0u8; 0x3000];
    image[0] = b'M';
    image[1] = b'Z';
    put(&mut image, 0x3C, &0x80i32.to_le_bytes());
    put(&mut image, 0x80, &0x4550u32.to_le_bytes());
    put(&mut image, 0x86, &1u16.to_le_bytes()); // one section
    put(&mut image, 0x94, &0xF0u16.to_le_bytes()); // optional header size
    let table = 0x80 + 24 + 0xF0;
    put(&mut image, table, b".data");
    put(&mut image, table + 8, &0x2000i32.to_le_bytes());
    put(&mut image, table + 12, &(DATA_RVA as i32).to_le_bytes());
    put(&mut image, table + 36, &0xC000_0040u32.to_le_bytes());
    image
}

fn write_entry(block: &mut [u8], at: usize, name: &str) -> usize {
    put(block, at, &((name.len() as u16) << 6).to_le_bytes());
    put(block, at + 2, name.as_bytes());
    (at + 2 + name.len() + 1) & !1
}

#[test]
fn finds_name_pool_and_resolves_names() {
    let mem = Arc::new(FakeMemory::new());
    let mut image = build_image();
    const BLOCK0: u64 = 0x2000_0000;
    let mut block = vec![0u8; 0x20000];
    let next = write_entry(&mut block, 0, "None");
    let health = write_entry(&mut block, next, "ByteProperty");
    write_entry(&mut block, health, "Health");
    mem.map_bytes(BLOCK0, block);
    put(&mut image, DATA_RVA + 0x40 + 0x0C, &0x100u32.to_le_bytes()); // byte cursor
    put(&mut image, DATA_RVA + 0x40 + 0x10, &BLOCK0.to_le_bytes());
    mem.map_bytes(IMAGE_BASE, image.clone());

    let pool = NamePool::find(mem.clone() as SharedMemory, &ModuleImage::new(IMAGE_BASE, image)).expect("pool");

    assert_eq!(IMAGE_BASE + DATA_RVA as u64 + 0x40, pool.address());
    assert_eq!("None", pool.get(0));
    assert_eq!("ByteProperty", pool.get((next / 2) as i32));
    assert_eq!("Health", pool.get((health / 2) as i32));
    assert_eq!("Health_2", pool.get_numbered((health / 2) as i32, 3));
    assert_eq!("", pool.get(5 << 16)); // block beyond CurrentBlock
    assert_eq!("", pool.get(-1));
}

#[test]
fn finds_object_array_and_snapshots() {
    let mem = Arc::new(FakeMemory::new());
    let mut image = build_image();
    const CHUNK_TABLE: u64 = 0x3000_0000;
    const CHUNK0: u64 = 0x3100_0000;
    const OBJECTS_BASE: u64 = 0x4000_0000;
    const COUNT: usize = 1500;
    const ITEM_SIZE: usize = 0x18;
    const OBJECT_SIZE: usize = 0x30;

    let mut table = vec![0u8; 0x10];
    put(&mut table, 0, &CHUNK0.to_le_bytes());
    mem.map_bytes(CHUNK_TABLE, table);
    let mut items = vec![0u8; COUNT * ITEM_SIZE];
    let mut objects = vec![0u8; COUNT * OBJECT_SIZE];
    for i in 0..COUNT {
        put(&mut items, i * ITEM_SIZE, &(OBJECTS_BASE + (i * OBJECT_SIZE) as u64).to_le_bytes());
        put(&mut objects, i * OBJECT_SIZE + ObjectArray::OFF_INDEX as usize, &(i as i32).to_le_bytes());
        put(&mut objects, i * OBJECT_SIZE + ObjectArray::OFF_NAME as usize, &(100 + i as i32).to_le_bytes());
    }
    mem.map_bytes(CHUNK0, items);
    mem.map_bytes(OBJECTS_BASE, objects);
    let at = DATA_RVA + 0x200;
    put(&mut image, at, &CHUNK_TABLE.to_le_bytes());
    put(&mut image, at + 0x10, &0x20000i32.to_le_bytes()); // max elements
    put(&mut image, at + 0x14, &(COUNT as i32).to_le_bytes());
    put(&mut image, at + 0x18, &2i32.to_le_bytes()); // max chunks
    put(&mut image, at + 0x1C, &1i32.to_le_bytes()); // chunks in use
    mem.map_bytes(IMAGE_BASE, image.clone());

    let array = ObjectArray::find(mem.clone() as SharedMemory, &ModuleImage::new(IMAGE_BASE, image)).expect("array");

    assert_eq!(ITEM_SIZE, array.item_size());
    assert_eq!(0, array.item_object_offset());
    let snapshot = array.snapshot();
    assert_eq!(COUNT, snapshot.len());
    assert_eq!(100 + 42, snapshot[42].name_index);
    assert_eq!(OBJECTS_BASE + 42 * OBJECT_SIZE as u64, snapshot[42].address);
    assert_eq!(Some(snapshot[42]), array.read_header(snapshot[42].address));
}

#[test]
fn detects_item_object_offset_8() {
    // Newer engines: 0x18-byte items with the object pointer at +8.
    let mem = Arc::new(FakeMemory::new());
    let mut image = build_image();
    const CHUNK_TABLE: u64 = 0x3000_0000;
    const CHUNK0: u64 = 0x3100_0000;
    const OBJECTS_BASE: u64 = 0x4000_0000;
    const COUNT: usize = 1200;
    let mut table = vec![0u8; 0x10];
    put(&mut table, 0, &CHUNK0.to_le_bytes());
    mem.map_bytes(CHUNK_TABLE, table);
    let mut items = vec![0u8; COUNT * 0x18];
    let mut objects = vec![0u8; COUNT * 0x30];
    for i in 0..COUNT {
        put(&mut items, i * 0x18 + 8, &(OBJECTS_BASE + (i * 0x30) as u64).to_le_bytes());
        put(&mut objects, i * 0x30 + 0x0C, &(i as i32).to_le_bytes());
    }
    mem.map_bytes(CHUNK0, items);
    mem.map_bytes(OBJECTS_BASE, objects);
    let at = DATA_RVA + 0x300;
    put(&mut image, at, &CHUNK_TABLE.to_le_bytes());
    put(&mut image, at + 0x10, &0x10000i32.to_le_bytes());
    put(&mut image, at + 0x14, &(COUNT as i32).to_le_bytes());
    put(&mut image, at + 0x18, &1i32.to_le_bytes());
    put(&mut image, at + 0x1C, &1i32.to_le_bytes());
    mem.map_bytes(IMAGE_BASE, image.clone());

    let array = ObjectArray::find(mem.clone() as SharedMemory, &ModuleImage::new(IMAGE_BASE, image)).expect("array");
    assert_eq!(0x18, array.item_size());
    assert_eq!(8, array.item_object_offset());
    assert_eq!(COUNT, array.snapshot().len());
}
