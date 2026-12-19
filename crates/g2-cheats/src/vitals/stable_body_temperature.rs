use anyhow::Result;

use super::shared;
use crate::{Cheat, CheatContext};

/// Tier 1: holds BodyTemperatureComponent.CurrentBodyTemperature at 0 (neutral; negative = chill toward MaxChill,
/// positive = sizzle).
#[derive(Default)]
pub struct StableBodyTemperature;

impl Cheat for StableBodyTemperature {
    fn id(&self) -> &'static str {
        "stable_body_temperature"
    }

    fn initialize(&mut self, ctx: &mut CheatContext) -> Result<()> {
        let u = &ctx.unreal;
        shared::require(u, "SurvivalCharacter", &["BodyTemperatureComponent"])?;
        shared::require(u, "BodyTemperatureComponent", &["CurrentBodyTemperature", "CurrentBodyTemperaturePerSecond"])
    }

    fn reset(&mut self) {
        shared::reset();
    }

    fn tick(&mut self, ctx: &mut CheatContext) -> Result<()> {
        const CLASS: &str = "BodyTemperatureComponent";
        let u = &ctx.unreal;
        let temperature = shared::component(u, CLASS)?;
        if temperature == 0 {
            return Ok(());
        }
        if u.read::<f32>(temperature, CLASS, "CurrentBodyTemperature")? != 0.0 {
            u.write(temperature, CLASS, "CurrentBodyTemperature", 0.0f32)?;
        }
        if u.read::<f32>(temperature, CLASS, "CurrentBodyTemperaturePerSecond")? != 0.0 {
            u.write(temperature, CLASS, "CurrentBodyTemperaturePerSecond", 0.0f32)?;
        }
        Ok(())
    }
}
