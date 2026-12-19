use anyhow::Result;

use super::settings_override;
use crate::{Cheat, CheatContext};

const PROPERTY: &str = "PlayerDamageMultiplier";

/// damage_multiplier: scales SurvivalGameModeSettings.PlayerDamageMultiplier (the game-mode "player damage"
/// setting, 1.25 on Relaxed) by the option's value. The HealthComponent damage pipeline applies it to every hit
/// instigated by a SurvivalPlayerController, after armour/resistances. Combines multiplicatively with one_hit_kills.
#[derive(Default)]
pub struct DamageMultiplier {
    value: f64,
}

impl Cheat for DamageMultiplier {
    fn id(&self) -> &'static str {
        "damage_multiplier"
    }

    fn set_value(&mut self, value: f64) {
        self.value = value;
    }

    fn initialize(&mut self, ctx: &mut CheatContext) -> Result<()> {
        settings_override::validate(&ctx.unreal, PROPERTY)
    }

    fn reset(&mut self) {
        settings_override::reset(self.id());
    }

    fn tick(&mut self, ctx: &mut CheatContext) -> Result<()> {
        settings_override::set_factor(&ctx.unreal, PROPERTY, self.id(), Some(self.value.max(1.0)))
    }

    fn disable(&mut self, ctx: &mut CheatContext) -> Result<()> {
        settings_override::set_factor(&ctx.unreal, PROPERTY, self.id(), None)
    }
}
