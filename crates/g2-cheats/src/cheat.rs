//! The [`Cheat`] trait and the [`CheatContext`] passed into it.

use std::sync::Arc;

use anyhow::Result;
use g2_memory::{ModuleImage, PatchManager, ProcessMemory};
use g2_unreal::UnrealEngine;

/// Everything a cheat needs to reach the game. Valid from `initialize` until the game exits.
/// Fields are disjoint, so `let u = &ctx.unreal;` and `ctx.patches.apply(..)` can be used together.
pub struct CheatContext {
    pub process: Arc<ProcessMemory>,
    pub image: Arc<ModuleImage>,
    pub unreal: UnrealEngine,
    pub patches: PatchManager,
}

/// One trainer option. Register implementations in the group module's `cheats()` (see `crate::registry`);
/// `id()` must return a catalog id. All methods are called on the host's worker thread (or under the host lock),
/// never concurrently. Errors (`anyhow`) are shown to the user as-is, so write readable messages.
pub trait Cheat: Send {
    /// Id of the catalog entry this type implements, e.g. "infinite_health".
    fn id(&self) -> &'static str;

    /// The option's number box changed (unused for plain toggles). The host calls this before `initialize`,
    /// `enable`, `disable` and `apply`, and whenever the user changes the value; store it if you need it.
    fn set_value(&mut self, _value: f64) {}

    /// Resolve offsets and signatures once after attach. Return an error (with a message a user can read)
    /// when something this cheat needs is missing; the option then shows as unavailable.
    fn initialize(&mut self, _ctx: &mut CheatContext) -> Result<()> {
        Ok(())
    }

    /// Forget everything learned from the game: cached addresses, captured originals, shared static state.
    /// Called when the game goes away and before each `initialize`, so nothing from an old process is reused.
    /// Must not touch game memory (hence no context).
    fn reset(&mut self) {}

    /// Toggle switched on. Apply patches or capture original values here.
    fn enable(&mut self, _ctx: &mut CheatContext) -> Result<()> {
        Ok(())
    }

    /// Toggle switched off. Must undo everything `enable` and `tick` changed that would otherwise persist.
    fn disable(&mut self, _ctx: &mut CheatContext) -> Result<()> {
        Ok(())
    }

    /// Called about every 50 ms while the toggle is on. Keep it cheap; the player may be absent (menus, loading).
    fn tick(&mut self, _ctx: &mut CheatContext) -> Result<()> {
        Ok(())
    }

    /// For Action-kind options: the APPLY button or hotkey was pressed.
    fn apply(&mut self, _ctx: &mut CheatContext) -> Result<()> {
        Ok(())
    }
}
