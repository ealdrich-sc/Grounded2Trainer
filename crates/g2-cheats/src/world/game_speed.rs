use anyhow::Result;

use super::shared::{world_settings, FloatOverride};
use crate::{Cheat, CheatContext};

/// Tier 1: World.PersistentLevel.WorldSettings.TimeDilation = original × Value
/// (the engine clamps the result to WorldSettings Min/MaxGlobalTimeDilation, 0.0001 to 20).
pub struct GameSpeed {
    dilation: FloatOverride,
    value: f64,
}

impl Default for GameSpeed {
    fn default() -> Self {
        GameSpeed { dilation: FloatOverride::new("WorldSettings", "TimeDilation"), value: 0.0 }
    }
}

impl Cheat for GameSpeed {
    fn id(&self) -> &'static str {
        "game_speed"
    }

    fn set_value(&mut self, value: f64) {
        self.value = value;
    }

    fn initialize(&mut self, ctx: &mut CheatContext) -> Result<()> {
        let u = &ctx.unreal;
        u.offset("World", "PersistentLevel")?;
        u.offset("Level", "WorldSettings")?;
        u.offset("WorldSettings", "TimeDilation")?;
        Ok(())
    }

    fn reset(&mut self) {
        self.dilation.forget();
    }

    fn tick(&mut self, ctx: &mut CheatContext) -> Result<()> {
        let u = &ctx.unreal;
        let factor = self.value as f32;
        self.dilation.apply(u, world_settings(u)?, |original| original * factor)
    }

    fn disable(&mut self, ctx: &mut CheatContext) -> Result<()> {
        let u = &ctx.unreal;
        self.dilation.restore(u, world_settings(u)?)
    }
}
