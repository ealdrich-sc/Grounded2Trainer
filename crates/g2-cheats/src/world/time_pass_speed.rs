use anyhow::Result;

use super::shared::day_clock;
use crate::{Cheat, CheatContext};

/// Tier 1: CalendarComponent.TimeMultiplier = original × Value (the day/night clock rate; shared through the day clock).
#[derive(Default)]
pub struct TimePassSpeed {
    value: f64,
}

impl Cheat for TimePassSpeed {
    fn id(&self) -> &'static str {
        "time_pass_speed"
    }

    fn set_value(&mut self, value: f64) {
        self.value = value;
    }

    fn initialize(&mut self, ctx: &mut CheatContext) -> Result<()> {
        day_clock::resolve(&ctx.unreal)
    }

    fn reset(&mut self) {
        day_clock::reset(false);
    }

    fn tick(&mut self, ctx: &mut CheatContext) -> Result<()> {
        day_clock::set_speed(Some(self.value));
        day_clock::sync(&ctx.unreal)
    }

    fn disable(&mut self, ctx: &mut CheatContext) -> Result<()> {
        day_clock::set_speed(None);
        day_clock::sync(&ctx.unreal)
    }
}
