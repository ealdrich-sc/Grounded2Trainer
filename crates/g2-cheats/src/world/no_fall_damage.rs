use anyhow::Result;

use crate::{Cheat, CheatContext};

/// Tier 2: clears SurvivalCharacter.bTakeFallDamage on the player; the game's fall-damage check
/// returns this byte (unless its own unreflected override flag is set).
#[derive(Default)]
pub struct NoFallDamage {
    pawn: u64,
    original: bool,
}

impl Cheat for NoFallDamage {
    fn id(&self) -> &'static str {
        "no_fall_damage"
    }

    fn initialize(&mut self, ctx: &mut CheatContext) -> Result<()> {
        ctx.unreal.offset("SurvivalCharacter", "bTakeFallDamage")?;
        Ok(())
    }

    fn reset(&mut self) {
        self.pawn = 0;
    }

    fn tick(&mut self, ctx: &mut CheatContext) -> Result<()> {
        let u = &ctx.unreal;
        let pawn = u.local_pawn()?;
        if pawn == 0 {
            return Ok(());
        }
        if pawn != self.pawn {
            if !u.is_a(pawn, "SurvivalCharacter") {
                return Ok(());
            }
            self.pawn = pawn;
            self.original = u.read_bool(pawn, "SurvivalCharacter", "bTakeFallDamage")?;
        }
        if u.read_bool(pawn, "SurvivalCharacter", "bTakeFallDamage")? {
            u.write_bool(pawn, "SurvivalCharacter", "bTakeFallDamage", false)?;
        }
        Ok(())
    }

    fn disable(&mut self, ctx: &mut CheatContext) -> Result<()> {
        let u = &ctx.unreal;
        let pawn = u.local_pawn()?;
        if pawn != 0 && pawn == self.pawn && self.original {
            u.write_bool(pawn, "SurvivalCharacter", "bTakeFallDamage", true)?;
        }
        self.pawn = 0;
        Ok(())
    }
}
