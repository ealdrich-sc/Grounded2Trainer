use anyhow::Result;

use super::shared::day_clock;
use crate::{Cheat, CheatContext};

/// Tier 1: CalendarComponent.TimeMultiplier = 0 (shared with time_pass_speed through the day clock).
#[derive(Default)]
pub struct FreezeDaytime;

impl Cheat for FreezeDaytime {
    fn id(&self) -> &'static str {
        "freeze_daytime"
    }

    fn initialize(&mut self, ctx: &mut CheatContext) -> Result<()> {
        day_clock::resolve(&ctx.unreal)
    }

    fn reset(&mut self) {
        day_clock::reset(true);
    }

    fn enable(&mut self, _ctx: &mut CheatContext) -> Result<()> {
        day_clock::set_frozen(true);
        Ok(())
    }

    fn tick(&mut self, ctx: &mut CheatContext) -> Result<()> {
        day_clock::sync(&ctx.unreal)
    }

    fn disable(&mut self, ctx: &mut CheatContext) -> Result<()> {
        day_clock::set_frozen(false);
        day_clock::sync(&ctx.unreal)
    }
}
