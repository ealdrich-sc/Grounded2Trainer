use anyhow::Result;

use super::settings_override;
use crate::{Cheat, CheatContext};

const PROPERTY: &str = "PlayerDamageMultiplier";
const FACTOR: f64 = 100_000.0;

/// one_hit_kills: scales SurvivalGameModeSettings.PlayerDamageMultiplier by 100000.
/// The HealthComponent damage pipeline multiplies every hit whose DamageInfo.InstigatorController is a
/// SurvivalPlayerController by that field (see `settings_override`), so anything the player
/// damages takes its whole health in one hit. Hits with no instigator (fall damage) use the enemy multiplier
/// and are unaffected. Components with HealthComponent.MaxHits > 0 use a fixed hits-to-kill rule instead.
#[derive(Default)]
pub struct OneHitKills;

impl Cheat for OneHitKills {
    fn id(&self) -> &'static str {
        "one_hit_kills"
    }

    fn initialize(&mut self, ctx: &mut CheatContext) -> Result<()> {
        settings_override::validate(&ctx.unreal, PROPERTY)
    }

    fn reset(&mut self) {
        settings_override::reset(self.id());
    }

    fn tick(&mut self, ctx: &mut CheatContext) -> Result<()> {
        settings_override::set_factor(&ctx.unreal, PROPERTY, self.id(), Some(FACTOR))
    }

    fn disable(&mut self, ctx: &mut CheatContext) -> Result<()> {
        settings_override::set_factor(&ctx.unreal, PROPERTY, self.id(), None)
    }
}
