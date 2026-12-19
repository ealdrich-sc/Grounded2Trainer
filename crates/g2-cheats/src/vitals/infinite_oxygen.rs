use anyhow::Result;
use g2_memory::MemoryExt;

use super::shared;
use crate::{Cheat, CheatContext};

/// Tier 1: holds SurvivalComponent.CurrentBreath at BreathSettings.MaxValue (GetBreathRatio = CurrentBreath / MaxValue).
#[derive(Default)]
pub struct InfiniteOxygen {
    /// Offset of BreathSettings.MaxValue from the SurvivalComponent.
    max: u64,
}

impl Cheat for InfiniteOxygen {
    fn id(&self) -> &'static str {
        "infinite_oxygen"
    }

    fn initialize(&mut self, ctx: &mut CheatContext) -> Result<()> {
        let u = &ctx.unreal;
        shared::require(u, "SurvivalCharacter", &["SurvivalComponent"])?;
        shared::require(u, "SurvivalComponent", &["CurrentBreath"])?;
        self.max = shared::nested_offset::<f32>(u, "SurvivalComponent", "BreathSettings", "MaxValue")?;
        Ok(())
    }

    fn reset(&mut self) {
        shared::reset();
    }

    fn tick(&mut self, ctx: &mut CheatContext) -> Result<()> {
        let u = &ctx.unreal;
        let survival = shared::component(u, "SurvivalComponent")?;
        if survival == 0 {
            return Ok(());
        }
        let max = ctx.process.read::<f32>(survival.wrapping_add(self.max));
        if max > 0.0 && u.read::<f32>(survival, "SurvivalComponent", "CurrentBreath")? < max {
            u.write(survival, "SurvivalComponent", "CurrentBreath", max)?;
        }
        Ok(())
    }
}
