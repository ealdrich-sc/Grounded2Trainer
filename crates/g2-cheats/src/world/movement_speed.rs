use anyhow::Result;

use super::shared::{movement, FloatOverride};
use crate::{Cheat, CheatContext};

const CMC: &str = "MaineCharMovementComponent";
const PROPS: [&str; 3] = ["CustomGroundSpeedMultiplier", "CustomSwimSpeedMultiplier", "CustomFlySpeedMultiplier"];

/// Tier 1: MaineCharMovementComponent.Custom{Ground,Swim,Fly}SpeedMultiplier = original × Value
/// (the game's GetMaxSpeed multiplies CurrentMaxGroundSpeed / swim / fly speeds by these).
pub struct MovementSpeed {
    overrides: [FloatOverride; 3],
    checked_cmc: u64,
    is_maine: bool,
    value: f64,
}

impl Default for MovementSpeed {
    fn default() -> Self {
        MovementSpeed {
            overrides: PROPS.map(|p| FloatOverride::new(CMC, p)),
            checked_cmc: 0,
            is_maine: false,
            value: 0.0,
        }
    }
}

impl MovementSpeed {
    fn current_cmc(&mut self, ctx: &CheatContext) -> Result<u64> {
        let u = &ctx.unreal;
        let cmc = movement(u, u.local_pawn()?)?;
        if cmc == 0 {
            return Ok(0);
        }
        if cmc != self.checked_cmc {
            self.checked_cmc = cmc;
            self.is_maine = u.is_a(cmc, CMC);
        }
        Ok(if self.is_maine { cmc } else { 0 })
    }
}

impl Cheat for MovementSpeed {
    fn id(&self) -> &'static str {
        "movement_speed"
    }

    fn set_value(&mut self, value: f64) {
        self.value = value;
    }

    fn initialize(&mut self, ctx: &mut CheatContext) -> Result<()> {
        let u = &ctx.unreal;
        u.offset("Character", "CharacterMovement")?;
        for p in PROPS {
            u.offset(CMC, p)?;
        }
        Ok(())
    }

    fn reset(&mut self) {
        for o in &mut self.overrides {
            o.forget();
        }
        self.checked_cmc = 0;
        self.is_maine = false;
    }

    fn tick(&mut self, ctx: &mut CheatContext) -> Result<()> {
        let cmc = self.current_cmc(ctx)?;
        let factor = self.value as f32;
        for o in &mut self.overrides {
            o.apply(&ctx.unreal, cmc, |original| original * factor)?;
        }
        Ok(())
    }

    fn disable(&mut self, ctx: &mut CheatContext) -> Result<()> {
        let cmc = self.current_cmc(ctx)?;
        for o in &mut self.overrides {
            o.restore(&ctx.unreal, cmc)?;
        }
        Ok(())
    }
}
