//! External reader for the game's Unreal Engine 5 reflection data (port of `src/G2.Unreal`).
//!
//! - [`UnrealEngine::attach`]`(memory, image)` finds the [`NamePool`] and [`ObjectArray`] by shape, snapshots
//!   all objects and calibrates the [`UnrealLayout`]. Errors carry user-readable messages.
//! - Objects: `refresh`, `snapshot`, `name_of`, `class_name_of`, `path_of`, `is_a` (live), `class_derives_from`,
//!   `find_instances` (skips `Default__` templates), `find_object`.
//! - Reflection: `find_struct`, `get_struct`, `get_struct_by_name`, `find_property`, `offset`, `checked_offset::<T>`,
//!   `get_functions`, `get_enum_names`.
//! - Typed access (type-checked against the reflected property): `read::<T>`, `write::<T>`, `read_object`,
//!   `read_bool`, `write_bool`, `read_object_array`. Raw access via `memory()` + `g2_memory::MemoryExt`.
//! - Local player chain: `game_engine`, `game_instance`, `world`, `local_player`, `player_controller`, `local_pawn`.
//!
//! All methods take `&self` (caches use interior mutability); the engine is `Send`, not `Sync`.
//!
//! ```no_run
//! use std::sync::Arc;
//! use g2_memory::{ProcessMemory, SharedMemory};
//! use g2_unreal::UnrealEngine;
//! # fn main() -> anyhow::Result<()> {
//! let process = Arc::new(ProcessMemory::attach(true, &[])?.expect("game not running"));
//! let image = Arc::new(process.capture_image());
//! let ue = UnrealEngine::attach(process.clone() as SharedMemory, image)?;
//! let pawn = ue.local_pawn()?;
//! if pawn != 0 {
//!     let hc = ue.read_object(pawn, "SurvivalCharacter", "HealthComponent")?;
//!     println!("{} health component {hc:#x}", ue.class_name_of(pawn));
//! }
//! # Ok(()) }
//! ```

mod engine;
mod names;
mod objects;
mod reflection;

pub use engine::UnrealEngine;
pub use names::NamePool;
pub use objects::{ObjectArray, ObjectHeader};
pub use reflection::{FunctionInfo, PropertyInfo, StructInfo, UnrealLayout};
