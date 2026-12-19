use anyhow::Result;

use super::shared::{movement, FloatOverride};
use crate::{Cheat, CheatContext};

/// Tier 1: the player's CharacterMovementComponent.GravityScale = original × Value
/// (Maine's GetGravityZ = CurrentGravityScaleOverride × GravityScale × world gravity, so glider/water overrides still stack).
pub struct Gravity {
    scale: FloatOverride,
    value: f64,
}

impl Default for Gravity {
    fn default() -> Self {
        Gravity { scale: FloatOverride::new("CharacterMovementComponent", "GravityScale"), value: 0.0 }
    }
}

impl Cheat for Gravity {
    fn id(&self) -> &'static str {
        "gravity"
    }

    fn set_value(&mut self, value: f64) {
        self.value = value;
    }

    fn initialize(&mut self, ctx: &mut CheatContext) -> Result<()> {
        let u = &ctx.unreal;
        u.offset("Character", "CharacterMovement")?;
        u.offset("CharacterMovementComponent", "GravityScale")?;
        Ok(())
    }

    fn reset(&mut self) {
        self.scale.forget();
    }

    fn tick(&mut self, ctx: &mut CheatContext) -> Result<()> {
        let u = &ctx.unreal;
        let factor = self.value as f32;
        self.scale.apply(u, movement(u, u.local_pawn()?)?, |original| original * factor)
    }

    fn disable(&mut self, ctx: &mut CheatContext) -> Result<()> {
        let u = &ctx.unreal;
        self.scale.restore(u, movement(u, u.local_pawn()?)?)
    }
}
