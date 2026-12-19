use anyhow::Result;

use super::shared::FloatOverride;
use crate::{Cheat, CheatContext};

/// Tier 1: the player pawn's Actor.CustomTimeDilation = original × Value.
pub struct PlayerSpeed {
    dilation: FloatOverride,
    value: f64,
}

impl Default for PlayerSpeed {
    fn default() -> Self {
        PlayerSpeed { dilation: FloatOverride::new("Actor", "CustomTimeDilation"), value: 0.0 }
    }
}

impl Cheat for PlayerSpeed {
    fn id(&self) -> &'static str {
        "player_speed"
    }

    fn set_value(&mut self, value: f64) {
        self.value = value;
    }

    fn initialize(&mut self, ctx: &mut CheatContext) -> Result<()> {
        ctx.unreal.offset("Actor", "CustomTimeDilation")?;
        Ok(())
    }

    fn reset(&mut self) {
        self.dilation.forget();
    }

    fn tick(&mut self, ctx: &mut CheatContext) -> Result<()> {
        let u = &ctx.unreal;
        let factor = self.value as f32;
        self.dilation.apply(u, u.local_pawn()?, |original| original * factor)
    }

    fn disable(&mut self, ctx: &mut CheatContext) -> Result<()> {
        let u = &ctx.unreal;
        self.dilation.restore(u, u.local_pawn()?)
    }
}
