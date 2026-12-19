use anyhow::Result;

use super::shared::{self, BoolHold};
use crate::{Cheat, CheatContext};

/// Tier 2: sets GameModeSettings.bCreaturesIgnorePlayers (the custom-game "creatures ignore players" rule, read
/// live by AI code).
pub struct StealthMode {
    ignore: BoolHold,
}

impl Default for StealthMode {
    fn default() -> Self {
        StealthMode { ignore: BoolHold::new("SurvivalGameModeSettings", "bCreaturesIgnorePlayers") }
    }
}

impl Cheat for StealthMode {
    fn id(&self) -> &'static str {
        "stealth_mode"
    }

    fn initialize(&mut self, ctx: &mut CheatContext) -> Result<()> {
        let u = &ctx.unreal;
        shared::require(u, "World", &["GameState"])?;
        shared::require(u, "InGameGameState", &["SurvivalModeManagerComponent"])?;
        shared::require(u, "SurvivalModeManagerComponent", &["GameModeSettings"])?;
        shared::require(u, "SurvivalGameModeSettings", &["bCreaturesIgnorePlayers"])
    }

    fn reset(&mut self) {
        self.ignore.forget();
    }

    fn tick(&mut self, ctx: &mut CheatContext) -> Result<()> {
        let u = &ctx.unreal;
        self.ignore.set(u, shared::game_mode_settings(u)?, true)
    }

    fn disable(&mut self, ctx: &mut CheatContext) -> Result<()> {
        let u = &ctx.unreal;
        self.ignore.restore(u, shared::game_mode_settings(u)?)
    }
}
