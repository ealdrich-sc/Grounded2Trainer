use anyhow::Result;

use super::shared::{self, BoolHold};
use crate::{Cheat, CheatContext};

/// Tier 2: clears Actor.bCanBeDamaged on the pawn; HealthComponent damage code zeroes every hit when it is false
/// (same as UE's "God" cheat).
pub struct GodMode {
    can_be_damaged: BoolHold,
}

impl Default for GodMode {
    fn default() -> Self {
        GodMode { can_be_damaged: BoolHold::new("Actor", "bCanBeDamaged") }
    }
}

impl Cheat for GodMode {
    fn id(&self) -> &'static str {
        "god_mode"
    }

    fn initialize(&mut self, ctx: &mut CheatContext) -> Result<()> {
        shared::require(&ctx.unreal, "Actor", &["bCanBeDamaged"])
    }

    fn reset(&mut self) {
        self.can_be_damaged.forget();
    }

    fn tick(&mut self, ctx: &mut CheatContext) -> Result<()> {
        let u = &ctx.unreal;
        self.can_be_damaged.set(u, u.local_pawn()?, false)
    }

    fn disable(&mut self, ctx: &mut CheatContext) -> Result<()> {
        let u = &ctx.unreal;
        self.can_be_damaged.restore(u, u.local_pawn()?)
    }
}
