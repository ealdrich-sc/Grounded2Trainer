//! Reversible code patches and detours.

use std::collections::HashMap;
use std::sync::Arc;

use crate::memory::{Memory, MemoryExt};
use crate::ProcessMemory;

/// Shared memory handle type used across the crates.
pub type SharedMemory = Arc<dyn Memory + Send + Sync>;
/// `allocate_near(near, size) -> address` (0 on failure).
pub type AllocateNear = Box<dyn Fn(u64, usize) -> u64 + Send + Sync>;
/// `free(address)`.
pub type Free = Box<dyn Fn(u64) + Send + Sync>;

/// Applies code patches and detours, remembering original bytes so every change can be undone.
/// Dropping it (or [`PatchManager::restore_all`]) puts the game's code back exactly as it was.
pub struct PatchManager {
    memory: SharedMemory,
    allocate_near: Option<AllocateNear>,
    free: Option<Free>,
    originals: HashMap<u64, Vec<u8>>,
    /// patch site -> cave
    caves: HashMap<u64, u64>,
}

impl PatchManager {
    /// Patches only (no detours: [`Self::detour`] returns 0).
    pub fn new(memory: SharedMemory) -> Self {
        PatchManager { memory, allocate_near: None, free: None, originals: HashMap::new(), caves: HashMap::new() }
    }

    /// With a cave allocator, for detours (tests pass fakes here).
    pub fn with_allocator(memory: SharedMemory, allocate_near: AllocateNear, free: Free) -> Self {
        PatchManager {
            memory,
            allocate_near: Some(allocate_near),
            free: Some(free),
            originals: HashMap::new(),
            caves: HashMap::new(),
        }
    }

    /// For the live process: caves come from [`ProcessMemory::allocate_near`].
    pub fn for_process(process: Arc<ProcessMemory>) -> Self {
        let a = process.clone();
        let f = process.clone();
        Self::with_allocator(process, Box::new(move |near, size| a.allocate_near(near, size)), Box::new(move |addr| f.free(addr)))
    }

    pub fn is_applied(&self, address: u64) -> bool {
        self.originals.contains_key(&address)
    }

    /// Overwrites code at `address`. When `expected` is non-empty, the patch is refused unless the current
    /// bytes start with it (guards against a game update moving the code). Already applied -> true.
    pub fn apply(&mut self, address: u64, patch: &[u8], expected: &[u8]) -> bool {
        if self.originals.contains_key(&address) {
            return true;
        }
        let Some(original) = self.memory.read_bytes(address, patch.len()) else {
            return false;
        };
        if !expected.is_empty() {
            let n = expected.len().min(original.len());
            if original[..n] != expected[..] {
                return false;
            }
        }
        if !self.memory.try_write_protected(address, patch) {
            return false;
        }
        self.originals.insert(address, original);
        true
    }

    /// Redirects execution at `address` into a new code cave. The cave runs `build_body`'s code, then jumps
    /// back to `address + stolen_length`. The body must itself reproduce any stolen instructions it still needs
    /// (position-dependent instructions cannot be copied blindly). `stolen_length` must be at least 5 and end on
    /// an instruction boundary. `build_body` gets the cave address. C# default `cave_size` is 0x1000.
    /// Returns the cave address, or 0 on failure (including a jump out of rel32 range).
    pub fn detour(
        &mut self,
        address: u64,
        stolen_length: usize,
        build_body: impl FnOnce(u64) -> Vec<u8>,
        cave_size: usize,
    ) -> u64 {
        if let Some(&existing) = self.caves.get(&address) {
            return existing;
        }
        if stolen_length < 5 {
            return 0;
        }
        let Some(alloc) = &self.allocate_near else { return 0 };
        let cave = alloc(address, cave_size);
        if cave == 0 {
            return 0;
        }

        let body = build_body(cave);
        let mut code = body.clone();
        code.extend_from_slice(&[0; 5]);
        let mut site = vec![0x90u8; stolen_length];
        let ok = write_jmp(&mut code, body.len(), cave + body.len() as u64, address + stolen_length as u64)
            && write_jmp(&mut site, 0, address, cave)
            && code.len() <= cave_size
            && self.memory.try_write(cave, &code)
            && self.apply(address, &site, &[]);
        if !ok {
            if let Some(free) = &self.free {
                free(cave);
            }
            return 0;
        }
        self.caves.insert(address, cave);
        cave
    }

    /// Puts the original bytes back. True when nothing was applied there.
    pub fn restore(&mut self, address: u64) -> bool {
        let Some(original) = self.originals.get(&address) else { return true };
        if !self.memory.try_write_protected(address, original) {
            return false;
        }
        self.originals.remove(&address);
        // The cave is intentionally not freed here: a game thread may still be executing inside it.
        self.caves.remove(&address);
        true
    }

    pub fn restore_all(&mut self) {
        let addresses: Vec<u64> = self.originals.keys().copied().collect();
        for a in addresses {
            self.restore(a);
        }
    }
}

impl Drop for PatchManager {
    fn drop(&mut self) {
        self.restore_all();
    }
}

/// Writes `jmp rel32` at buffer[offset]; false when the target is out of rel32 range.
fn write_jmp(buffer: &mut [u8], offset: usize, from: u64, to: u64) -> bool {
    let rel = (to as i64).wrapping_sub(from.wrapping_add(5) as i64);
    let Ok(rel) = i32::try_from(rel) else { return false };
    buffer[offset] = 0xE9;
    buffer[offset + 1..offset + 5].copy_from_slice(&rel.to_le_bytes());
    true
}
