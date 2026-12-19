use anyhow::Result;

use super::shared::{self, BoolHold};
use crate::{Cheat, CheatContext};

/// Tier 2: clears GameModeSettings.bStaminaEnabled (what the dev "Stamina" cheat does);
/// StaminaComponent::ConsumeStamina skips when it is off.
pub struct InfiniteStamina {
    enabled: BoolHold,
}

impl Default for InfiniteStamina {
    fn default() -> Self {
        InfiniteStamina { enabled: BoolHold::new("SurvivalGameModeSettings", "bStaminaEnabled") }
    }
}

impl Cheat for InfiniteStamina {
    fn id(&self) -> &'static str {
        "infinite_stamina"
    }

    fn initialize(&mut self, ctx: &mut CheatContext) -> Result<()> {
        let u = &ctx.unreal;
        shared::require(u, "World", &["GameState"])?;
        shared::require(u, "InGameGameState", &["SurvivalModeManagerComponent"])?;
        shared::require(u, "SurvivalModeManagerComponent", &["GameModeSettings"])?;
        shared::require(u, "SurvivalGameModeSettings", &["bStaminaEnabled"])
    }

    fn reset(&mut self) {
        self.enabled.forget();
    }

    fn tick(&mut self, ctx: &mut CheatContext) -> Result<()> {
        let u = &ctx.unreal;
        self.enabled.set(u, shared::game_mode_settings(u)?, false)
    }

    fn disable(&mut self, ctx: &mut CheatContext) -> Result<()> {
        let u = &ctx.unreal;
        self.enabled.restore(u, shared::game_mode_settings(u)?)
    }
}
