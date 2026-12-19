use anyhow::Result;

use super::settings_override;
use crate::{Cheat, CheatContext};

const PROPERTY: &str = "EnemyDamageMultiplier";

/// defense_multiplier: divides SurvivalGameModeSettings.EnemyDamageMultiplier (the game-mode "enemy damage"
/// setting, 0.5 on Relaxed) by the option's value. The HealthComponent damage pipeline applies that field (times the
/// NG+ scale) to every hit whose instigator is NOT a SurvivalPlayerController - creatures, and instigator-less damage
/// such as falls. Side effect: it is not limited to the player as victim, so creature-vs-creature,
/// creature-vs-building and pet/mount damage (AI controllers) are reduced by the same factor.
#[derive(Default)]
pub struct DefenseMultiplier {
    value: f64,
}

impl Cheat for DefenseMultiplier {
    fn id(&self) -> &'static str {
        "defense_multiplier"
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
        settings_override::set_factor(&ctx.unreal, PROPERTY, self.id(), Some(1.0 / self.value.max(1.0)))
    }

    fn disable(&mut self, ctx: &mut CheatContext) -> Result<()> {
        settings_override::set_factor(&ctx.unreal, PROPERTY, self.id(), None)
    }
}
