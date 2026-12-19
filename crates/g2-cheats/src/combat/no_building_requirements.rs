use anyhow::Result;

use super::settings_override;
use crate::{Cheat, CheatContext};

const PROPERTY: &str = "bAutoCompleteBuildings";

/// no_building_requirements: forces SurvivalGameModeSettings.bAutoCompleteBuildings = true, the flag the Creative
/// preset uses. SurvivalModeManagerComponent::ShouldAutoCompleteBuildings returns it, and Building actors query it
/// (through their cached GameModeManagerComponent) when deciding whether a blueprint still needs materials.
#[derive(Default)]
pub struct NoBuildingRequirements;

impl Cheat for NoBuildingRequirements {
    fn id(&self) -> &'static str {
        "no_building_requirements"
    }

    fn initialize(&mut self, ctx: &mut CheatContext) -> Result<()> {
        settings_override::validate(&ctx.unreal, PROPERTY)
    }

    fn reset(&mut self) {
        settings_override::reset(self.id());
    }

    fn tick(&mut self, ctx: &mut CheatContext) -> Result<()> {
        settings_override::set_flag(&ctx.unreal, PROPERTY, self.id(), Some(true))
    }

    fn disable(&mut self, ctx: &mut CheatContext) -> Result<()> {
        settings_override::set_flag(&ctx.unreal, PROPERTY, self.id(), None)
    }
}
