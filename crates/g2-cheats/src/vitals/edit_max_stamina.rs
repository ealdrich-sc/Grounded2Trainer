use anyhow::Result;

use super::shared::{self, FloatHold};
use crate::{Cheat, CheatContext};

/// Tier 1: sets StaminaComponent.MaxStamina (the base; GetMaxStamina adds a stat bonus on top) to Value.
pub struct EditMaxStamina {
    value: f64,
    max: FloatHold,
}

impl Default for EditMaxStamina {
    fn default() -> Self {
        EditMaxStamina { value: 0.0, max: FloatHold::new("StaminaComponent", "MaxStamina") }
    }
}

impl Cheat for EditMaxStamina {
    fn id(&self) -> &'static str {
        "edit_max_stamina"
    }

    fn set_value(&mut self, value: f64) {
        self.value = value;
    }

    fn initialize(&mut self, ctx: &mut CheatContext) -> Result<()> {
        let u = &ctx.unreal;
        shared::require(u, "SurvivalCharacter", &["StaminaComponent"])?;
        shared::require(u, "StaminaComponent", &["MaxStamina"])
    }

    fn reset(&mut self) {
        self.max.forget();
        shared::reset();
    }

    fn tick(&mut self, ctx: &mut CheatContext) -> Result<()> {
        if self.value > 0.0 {
            let u = &ctx.unreal;
            self.max.set(u, shared::component(u, "StaminaComponent")?, self.value as f32)?;
        }
        Ok(())
    }

    fn disable(&mut self, ctx: &mut CheatContext) -> Result<()> {
        let u = &ctx.unreal;
        self.max.restore(u, shared::component(u, "StaminaComponent")?)
    }
}
