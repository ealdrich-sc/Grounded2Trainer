//! External process memory access for the Grounded 2 trainer (port of `src/G2.Memory`).
//!
//! - [`Memory`]: `try_read` / `try_write` / `try_write_protected`. [`MemoryExt`] (blanket, import it) adds
//!   `read::<T>` / `write::<T>` for any [`Pod`] plus `read_ptr`, `read_u8/i32/u32/u64/f32/f64`,
//!   `write_*`, `read_bytes`, `try_read_value`. Unreadable addresses read as zero / default.
//! - [`is_user_ptr`]: plausibility check for x64 user-mode pointers.
//! - [`ProcessMemory`]: `attach(read_only, names)` (falls back over [`ProcessMemory::DEFAULT_PROCESS_NAMES`]),
//!   `has_exited`, `capture_image`, `allocate_near`, `free`. `Send + Sync`; share as `Arc<ProcessMemory>`.
//! - [`ModuleImage`]: snapshot of the main module (`scan`, `resolve_rip`, `is_code`, `sections`).
//! - [`Pattern`]: `"48 8B 05 ?? ?? ?? ??"` byte patterns.
//! - [`PatchManager`]: reversible `apply` / `restore` / `detour`; restores everything on drop.
//! - [`fake::FakeMemory`]: mapped-region fake for unit tests.
//!
//! ```no_run
//! use std::sync::Arc;
//! use g2_memory::{MemoryExt, ProcessMemory};
//! # fn main() -> anyhow::Result<()> {
//! if let Some(p) = ProcessMemory::attach(true, &[])? {
//!     let p = Arc::new(p);
//!     let image = p.capture_image();
//!     let hdr: u16 = p.read(p.base_address()); // b"MZ"
//!     println!("{} pid {} sections {} hdr {hdr:#x}", p.process_name(), p.process_id(), image.sections.len());
//! }
//! # Ok(()) }
//! ```

pub mod fake;
mod image;
mod memory;
mod patch;
mod pattern;
mod process;

pub use image::{ImageSection, ModuleImage};
pub use memory::{is_user_ptr, le, Memory, MemoryExt, Pod, PodKind};
pub use patch::{AllocateNear, Free, PatchManager, SharedMemory};
pub use pattern::Pattern;
pub use process::ProcessMemory;
