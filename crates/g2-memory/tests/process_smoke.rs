//! Exercises the real Win32 path (process lookup by name, OpenProcess, main module, ReadProcessMemory,
//! HasExited, image capture) by attaching READ-ONLY to this test process itself.

use g2_memory::{Memory, MemoryExt, ProcessMemory};

#[test]
fn attaches_read_only_to_own_process() {
    let exe = std::env::current_exe().unwrap();
    let name = exe.file_stem().unwrap().to_str().unwrap().to_string();
    let p = ProcessMemory::attach(true, &[name.as_str()]).unwrap().expect("own process found");
    assert_eq!(std::process::id(), p.process_id());
    assert!(p.process_name().eq_ignore_ascii_case(&name));
    assert!(!p.can_write());
    assert!(!p.has_exited());
    assert!(p.module_size() > 0x1000);
    assert_eq!(*b"MZ", p.read::<[u8; 2]>(p.base_address()));
    assert!(!p.try_write(p.base_address(), &[0])); // read-only handle refuses writes
    assert_eq!(0, p.allocate_near(p.base_address(), 0x1000));
    let image = p.capture_image();
    assert!(image.sections.iter().any(|s| s.executable));
    assert!(image.sections.iter().any(|s| s.name == ".text"));

    let value = 0x1234_5678_9ABC_DEF0u64;
    let local = Box::new(value);
    assert_eq!(value, p.read_u64(&*local as *const u64 as u64));
}

#[test]
fn missing_process_is_none() {
    assert!(ProcessMemory::attach(true, &["No-Such-Process-G2"]).unwrap().is_none());
}
