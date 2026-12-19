//! Port of `InstantItemCooldown.cs`.

use anyhow::Result;
use g2_memory::MemoryExt;

use super::shared::at;
use crate::{Cheat, CheatContext};

const TINY: f32 = 0.001;

/// Tier 1: clamps SurvivalPlayerController.ItemUseCooldownRemaining (the shared consumable/item-use cooldown) to a
/// tiny positive value, so the game's own tick ends it on the next frame and still fires OnItemUseCooldownEnd.
#[derive(Default)]
pub struct InstantItemCooldown {
    remaining: u64,
}

/// True when a remaining cooldown should be cut to [`TINY`] (implausibly long values are left alone).
pub(super) fn should_cut(left: f32) -> bool {
    left > TINY && left < 3600.0
}

impl Cheat for InstantItemCooldown {
    fn id(&self) -> &'static str {
        "instant_item_cooldown"
    }

    fn initialize(&mut self, ctx: &mut CheatContext) -> Result<()> {
        self.remaining = ctx.unreal.checked_offset::<f32>("SurvivalPlayerController", "ItemUseCooldownRemaining")?;
        Ok(())
    }

    fn tick(&mut self, ctx: &mut CheatContext) -> Result<()> {
        let u = &ctx.unreal;
        let pc = u.player_controller()?;
        if pc == 0 || !u.is_a(pc, "SurvivalPlayerController") {
            return Ok(());
        }
        let m = u.memory();
        let left = m.read_f32(at(pc, self.remaining));
        if should_cut(left) {
            m.write_f32(at(pc, self.remaining), TINY);
        }
        Ok(())
    }
}
