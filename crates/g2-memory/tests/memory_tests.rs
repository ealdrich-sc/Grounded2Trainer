//! Port of tests/G2.Tests/MemoryTests.cs (pattern and patch manager) plus helper checks.

use std::sync::Arc;

use g2_memory::fake::FakeMemory;
use g2_memory::{is_user_ptr, MemoryExt, PatchManager, Pattern};

#[test]
fn finds_exact_and_wildcard_matches() {
    let data = [0x00, 0x48, 0x8B, 0x05, 0x11, 0x22, 0x48, 0x8B, 0x0D, 0x33];
    assert_eq!(Some(1), Pattern::parse("48 8B 05").unwrap().find(&data, 0));
    assert_eq!(vec![1, 6], Pattern::parse("48 8B ??").unwrap().find_all(&data, usize::MAX));
    assert_eq!(Some(5), Pattern::parse("?? 48 8B 0D").unwrap().find(&data, 0));
    assert_eq!(None, Pattern::parse("48 8B 0D 33 44").unwrap().find(&data, 0));
}

#[test]
fn matches_at_buffer_end() {
    let data = [0x01, 0x02, 0x03];
    assert_eq!(Some(1), Pattern::parse("02 03").unwrap().find(&data, 0));
    assert_eq!(Some(0), Pattern::parse("? 02 03").unwrap().find(&data, 0));
}

#[test]
fn rejects_bad_patterns() {
    for text in ["", "?? ??", "4G", "123"] {
        assert!(Pattern::parse(text).is_err(), "{text:?} should be rejected");
    }
}

const CODE: u64 = 0x1_4000_0000;

#[test]
fn apply_and_restore_round_trips() {
    let mem = Arc::new(FakeMemory::new());
    mem.map(CODE, 0x100);
    mem.poke(CODE + 0x10, &[0x74, 0x05]);
    {
        let mut patches = PatchManager::new(mem.clone());
        assert!(patches.apply(CODE + 0x10, &[0xEB, 0x05], &[0x74]));
        assert_eq!(0xEB, mem.read_u8(CODE + 0x10));
        assert!(patches.is_applied(CODE + 0x10));
    }
    assert_eq!(0x74, mem.read_u8(CODE + 0x10)); // drop restored it
    assert_eq!(2, mem.protected_writes());
}

#[test]
fn refuses_when_expected_bytes_differ() {
    let mem = Arc::new(FakeMemory::new());
    mem.map(CODE, 0x100);
    mem.poke(CODE, &[0x90]);
    let mut patches = PatchManager::new(mem.clone());
    assert!(!patches.apply(CODE, &[0xC3], &[0x74]));
    assert_eq!(0x90, mem.read_u8(CODE));
}

#[test]
fn detour_jumps_to_cave_and_back() {
    let mem = Arc::new(FakeMemory::new());
    mem.map(CODE, 0x100);
    const CAVE: u64 = CODE + 0x10_0000;
    mem.map(CAVE, 0x1000);
    let original: Vec<u8> = (0..7).map(|i| 0xA0 + i).collect();
    mem.poke(CODE + 0x20, &original);

    let mut patches = PatchManager::with_allocator(mem.clone(), Box::new(|_, _| CAVE), Box::new(|_| {}));
    let got = patches.detour(CODE + 0x20, 7, |_| vec![0x90, 0x90], 0x1000);

    assert_eq!(CAVE, got);
    assert_eq!(0xE9, mem.read_u8(CODE + 0x20));
    assert_eq!((CAVE - (CODE + 0x25)) as i32, mem.read_i32(CODE + 0x21));
    assert_eq!(vec![0x90, 0x90], mem.peek(CODE + 0x25, 2)); // padding
    assert_eq!(0xE9, mem.read_u8(CAVE + 2)); // jmp back after the 2-byte body
    assert_eq!(((CODE + 0x27) as i64 - (CAVE + 7) as i64) as i32, mem.read_i32(CAVE + 3));

    patches.restore_all();
    assert_eq!(original, mem.peek(CODE + 0x20, 7));
}

#[test]
fn detour_without_allocator_fails() {
    let mem = Arc::new(FakeMemory::new());
    mem.map(CODE, 0x100);
    let mut patches = PatchManager::new(mem.clone());
    assert_eq!(0, patches.detour(CODE, 5, |_| vec![], 0x1000));
}

#[test]
fn typed_helpers_and_user_ptr() {
    let mem = FakeMemory::new();
    mem.map(0x10_0000, 0x100);
    assert!(mem.write_f32(0x10_0000, 1.5));
    assert_eq!(1.5, mem.read_f32(0x10_0000));
    assert!(mem.write(0x10_0010, [1.0f64, 2.0, 3.0]));
    assert_eq!([1.0, 2.0, 3.0], mem.read::<[f64; 3]>(0x10_0010));
    assert_eq!(0, mem.read_u64(0x20_0000)); // unmapped -> default
    assert_eq!(None, mem.read_bytes(0x20_0000, 4));
    assert!(!is_user_ptr(0x1000));
    assert!(!is_user_ptr(0x7FFF_FFFF_FFFF));
    assert!(is_user_ptr(0x10000));
    assert_eq!(0, mem.read_u32(0x100)); // not a user pointer
    assert!(!mem.write_u32(0x100, 1));
}
