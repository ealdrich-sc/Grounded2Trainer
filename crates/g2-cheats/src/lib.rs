//! Trainer options and the host that runs them (port of `src/G2.Cheats` core).
//!
//! - [`CATALOG`] / [`catalog`] / [`find_definition`]: the 38 [`CheatDefinition`]s in display order.
//! - [`Cheat`]: one option (`id`, `set_value`, `initialize`, `reset`, `enable`, `disable`, `tick`, `apply`); each
//!   call gets `&mut` [`CheatContext`] (`process`, `image`, `unreal`, `patches`). Return `anyhow` errors with
//!   user-readable messages. Register implementations in `vitals` / `world` / `inventory` / `combat` `::cheats()`;
//!   [`registry::all`] concatenates them. Shared state between cheats: use module-level statics
//!   (e.g. `static X: Mutex<..>`) cleared from `reset`, like the C# static helpers.
//! - [`CheatHost`]: worker thread (attach retry every 3 s, tick every ~50 ms, detach on game exit);
//!   `start`, `stop` (also on drop: disable all, reset all, restore patches), `toggle`, `set_enabled`, `trigger`,
//!   `set_value` (clamped), `entries` / `entry` snapshots, `change_count`, `status_text`, `process_name`,
//!   `process_id`, `is_attached`. Change notification via [`HostOptions::on_change`].
//! - [`Hotkey`]: parse / display catalog hotkeys, `normalize_numpad`.
//!
//! ```no_run
//! use std::sync::Arc;
//! use anyhow::Result;
//! use g2_cheats::{Cheat, CheatContext, CheatHost, HostOptions};
//!
//! struct InfiniteStamina;
//! impl Cheat for InfiniteStamina {
//!     fn id(&self) -> &'static str { "infinite_stamina" }
//!     fn tick(&mut self, ctx: &mut CheatContext) -> Result<()> {
//!         let u = &ctx.unreal;
//!         let pawn = u.local_pawn()?;
//!         let comp = u.read_object(pawn, "SurvivalCharacter", "StaminaComponent")?;
//!         if comp != 0 { u.write(comp, "StaminaComponent", "CurrentStamina", 100.0f32)?; }
//!         Ok(())
//!     }
//! }
//!
//! let host = CheatHost::new(HostOptions {
//!     on_change: Some(Arc::new(|| println!("changed"))),
//!     cheats: Some(vec![Box::new(InfiniteStamina) as Box<dyn Cheat>]),
//!     ..Default::default()
//! });
//! host.start();
//! host.toggle("infinite_stamina");
//! for e in host.entries() { println!("{} {:?} {:?}", e.definition.name, e.status, e.message); }
//! host.stop();
//! ```

mod catalog;
mod cheat;
mod host;
mod hotkey;

#[cfg(feature = "combat")]
pub mod combat;
#[cfg(feature = "inventory")]
pub mod inventory;
pub mod registry;
#[cfg(feature = "vitals")]
pub mod vitals;
#[cfg(feature = "world")]
pub mod world;

pub use catalog::{catalog, find_definition, CheatDefinition, CheatKind, CATALOG};
pub use cheat::{Cheat, CheatContext};
pub use host::{ChangeCallback, CheatEntry, CheatHost, CheatStatus, HostOptions};
pub use hotkey::{Hotkey, HotkeyModifier};
