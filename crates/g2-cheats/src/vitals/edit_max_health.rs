use anyhow::Result;

use super::shared::{self, FloatHold};
use crate::{Cheat, CheatContext};

/// Tier 1: sets HealthComponent.MaxHealth (the base; GetMaxHealth adds stat bonuses and multipliers on top) to Value,
/// never below CurrentDamage + 1 so current health (max - CurrentDamage) cannot go to zero or negative.
pub struct EditMaxHealth {
    value: f64,
    max: FloatHold,
}

impl Default for EditMaxHealth {
    fn default() -> Self {
        EditMaxHealth { value: 0.0, max: FloatHold::new("HealthComponent", "MaxHealth") }
    }
}

/// The MaxHealth to write for the requested `value` given the current `damage`: `value`, but at least
/// CurrentDamage + 1 (or 1 when the damage is not a positive finite number).
pub(crate) fn max_health_target(value: f64, damage: f32) -> f32 {
    let floor = if damage.is_finite() && damage > 0.0 { damage + 1.0 } else { 1.0 };
    (value as f32).max(floor)
}

impl Cheat for EditMaxHealth {
    fn id(&self) -> &'static str {
        "edit_max_health"
    }

    fn set_value(&mut self, value: f64) {
        self.value = value;
    }

    fn initialize(&mut self, ctx: &mut CheatContext) -> Result<()> {
        let u = &ctx.unreal;
        shared::require(u, "SurvivalCharacter", &["HealthComponent"])?;
        u.checked_offset::<f32>("HealthComponent", "MaxHealth")?;
        u.checked_offset::<f32>("HealthComponent", "CurrentDamage")?;
        Ok(())
    }

    fn reset(&mut self) {
        self.max.forget();
        shared::reset();
    }

    fn tick(&mut self, ctx: &mut CheatContext) -> Result<()> {
        if self.value <= 0.0 {
            return Ok(());
        }
        let u = &ctx.unreal;
        let health = shared::component(u, "HealthComponent")?;
        if health == 0 {
            return Ok(());
        }
        let damage = u.read::<f32>(health, "HealthComponent", "CurrentDamage")?;
        self.max.set(u, health, max_health_target(self.value, damage))
    }

    fn disable(&mut self, ctx: &mut CheatContext) -> Result<()> {
        let u = &ctx.unreal;
        self.max.restore(u, shared::component(u, "HealthComponent")?)
    }
}

#[cfg(test)]
mod tests {
    use super::max_health_target;

    #[test]
    fn uses_value_when_above_floor() {
        assert_eq!(max_health_target(200.0, 0.0), 200.0);
        assert_eq!(max_health_target(200.0, 50.0), 200.0);
    }

    #[test]
    fn never_below_damage_plus_one() {
        assert_eq!(max_health_target(10.0, 50.0), 51.0);
        assert_eq!(max_health_target(51.0, 50.0), 51.0);
    }

    #[test]
    fn floor_is_one_for_non_positive_or_non_finite_damage() {
        assert_eq!(max_health_target(0.5, 0.0), 1.0);
        assert_eq!(max_health_target(0.5, -20.0), 1.0);
        assert_eq!(max_health_target(0.5, f32::NAN), 1.0);
        assert_eq!(max_health_target(0.5, f32::INFINITY), 1.0);
        assert_eq!(max_health_target(300.0, f32::NAN), 300.0);
    }
}
