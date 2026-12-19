//! In-memory stand-in for a process, for unit tests (here and in the crates built on top).

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

use crate::memory::Memory;

/// A set of mapped regions. Reads/writes succeed only when entirely inside one region.
#[derive(Default)]
pub struct FakeMemory {
    regions: Mutex<BTreeMap<u64, Vec<u8>>>,
    protected_writes: AtomicUsize,
}

impl FakeMemory {
    pub fn new() -> Self {
        Self::default()
    }

    /// Maps `size` zero bytes at `address`.
    pub fn map(&self, address: u64, size: usize) {
        self.map_bytes(address, vec![0; size]);
    }

    /// Maps the given bytes at `address`.
    pub fn map_bytes(&self, address: u64, data: Vec<u8>) {
        self.regions.lock().unwrap().insert(address, data);
    }

    /// Copy of `len` mapped bytes at `address` (panics when unmapped).
    pub fn peek(&self, address: u64, len: usize) -> Vec<u8> {
        let mut buf = vec![0; len];
        assert!(self.try_read(address, &mut buf), "unmapped read at {address:#x}");
        buf
    }

    /// Writes into mapped memory (panics when unmapped).
    pub fn poke(&self, address: u64, data: &[u8]) {
        assert!(self.try_write(address, data), "unmapped write at {address:#x}");
    }

    /// Number of `try_write_protected` calls so far.
    pub fn protected_writes(&self) -> usize {
        self.protected_writes.load(Ordering::Relaxed)
    }

    fn with_region<R>(&self, address: u64, len: usize, f: impl FnOnce(&mut [u8]) -> R) -> Option<R> {
        let mut regions = self.regions.lock().unwrap();
        let (&start, data) = regions.range_mut(..=address).next_back()?;
        let off = (address - start) as usize;
        if address.checked_add(len as u64)? > start + data.len() as u64 {
            return None;
        }
        Some(f(&mut data[off..off + len]))
    }
}

impl Memory for FakeMemory {
    fn try_read(&self, address: u64, buffer: &mut [u8]) -> bool {
        self.with_region(address, buffer.len(), |r| buffer.copy_from_slice(r)).is_some()
    }

    fn try_write(&self, address: u64, data: &[u8]) -> bool {
        self.with_region(address, data.len(), |r| r.copy_from_slice(data)).is_some()
    }

    fn try_write_protected(&self, address: u64, data: &[u8]) -> bool {
        self.protected_writes.fetch_add(1, Ordering::Relaxed);
        self.try_write(address, data)
    }
}
