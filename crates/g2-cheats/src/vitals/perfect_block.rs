use anyhow::Result;

use super::shared::{self, FloatHold};
use crate::{Cheat, CheatContext};

/// Seconds.
const WINDOW: f32 = 1_000_000.0;

/// Tier 1: widens BlockComponent.PerfectBlockWindow(/Mounted) so IsInPerfectBlockWindow (window > now - block
/// start) is always true while blocking.
pub struct PerfectBlock {
    window: FloatHold,
    mounted: FloatHold,
}

impl Default for PerfectBlock {
    fn default() -> Self {
        PerfectBlock {
            window: FloatHold::new("BlockComponent", "PerfectBlockWindow"),
            mounted: FloatHold::new("BlockComponent", "PerfectBlockWindowMounted"),
        }
    }
}

impl Cheat for PerfectBlock {
    fn id(&self) -> &'static str {
        "perfect_block"
    }

    fn initialize(&mut self, ctx: &mut CheatContext) -> Result<()> {
        let u = &ctx.unreal;
        shared::require(u, "SurvivalCharacter", &["BlockComponent"])?;
        shared::require(u, "BlockComponent", &["PerfectBlockWindow", "PerfectBlockWindowMounted"])
    }

    fn reset(&mut self) {
        self.window.forget();
        self.mounted.forget();
        shared::reset();
    }

    fn tick(&mut self, ctx: &mut CheatContext) -> Result<()> {
        let u = &ctx.unreal;
        let block = shared::component(u, "BlockComponent")?;
        self.window.set(u, block, WINDOW)?;
        self.mounted.set(u, block, WINDOW)
    }

    fn disable(&mut self, ctx: &mut CheatContext) -> Result<()> {
        let u = &ctx.unreal;
        let block = shared::component(u, "BlockComponent")?;
        self.window.restore(u, block)?;
        self.mounted.restore(u, block)
    }
}
