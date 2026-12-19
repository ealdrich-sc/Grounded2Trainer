use anyhow::Result;

use super::shared;
use crate::{Cheat, CheatContext};

/// Tier 1: holds HealthComponent.CurrentDamage at 0 (current health = effective max - CurrentDamage) while alive.
#[derive(Default)]
pub struct InfiniteHealth;

impl Cheat for InfiniteHealth {
    fn id(&self) -> &'static str {
        "infinite_health"
    }

    fn initialize(&mut self, ctx: &mut CheatContext) -> Result<()> {
        let u = &ctx.unreal;
        shared::require(u, "SurvivalCharacter", &["HealthComponent"])?;
        shared::require(u, "HealthComponent", &["CurrentDamage", "HealthState"])
    }

    fn reset(&mut self) {
        shared::reset();
    }

    fn tick(&mut self, ctx: &mut CheatContext) -> Result<()> {
        let u = &ctx.unreal;
        let health = shared::component(u, "HealthComponent")?;
        if health == 0 || u.read::<u8>(health, "HealthComponent", "HealthState")? != 0 {
            return Ok(()); // 0 = EHealthState::Alive
        }
        if u.read::<f32>(health, "HealthComponent", "CurrentDamage")? > 0.0 {
            u.write(health, "HealthComponent", "CurrentDamage", 0.0f32)?;
        }
        Ok(())
    }
}
