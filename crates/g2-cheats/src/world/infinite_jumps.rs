use anyhow::Result;
use g2_unreal::UnrealEngine;

use crate::{Cheat, CheatContext};

const MANY: i32 = 10000;

/// Tier 1: Character.JumpMaxCount raised so CanJumpInternal (JumpCurrentCount < JumpMaxCount) allows air jumps.
#[derive(Default)]
pub struct InfiniteJumps {
    pawn: u64,
    original: i32,
}

/// The local pawn when it is a Character (the jump fields live there), else 0.
fn character_pawn(u: &UnrealEngine) -> Result<u64> {
    let pawn = u.local_pawn()?;
    Ok(if pawn != 0 && u.is_a(pawn, "Character") { pawn } else { 0 })
}

impl Cheat for InfiniteJumps {
    fn id(&self) -> &'static str {
        "infinite_jumps"
    }

    fn initialize(&mut self, ctx: &mut CheatContext) -> Result<()> {
        let u = &ctx.unreal;
        u.checked_offset::<i32>("Character", "JumpMaxCount")?;
        u.checked_offset::<i32>("Character", "JumpCurrentCount")?;
        Ok(())
    }

    fn reset(&mut self) {
        self.pawn = 0;
    }

    fn tick(&mut self, ctx: &mut CheatContext) -> Result<()> {
        let u = &ctx.unreal;
        let pawn = character_pawn(u)?;
        if pawn == 0 {
            return Ok(());
        }
        let current: i32 = u.read(pawn, "Character", "JumpMaxCount")?;
        if pawn != self.pawn || current != MANY {
            self.pawn = pawn;
            self.original = current;
        }
        if current != MANY {
            u.write(pawn, "Character", "JumpMaxCount", MANY)?;
        }
        // Keep the counter far from the limit even during very long air time.
        if u.read::<i32>(pawn, "Character", "JumpCurrentCount")? > MANY / 2 {
            u.write(pawn, "Character", "JumpCurrentCount", 1i32)?;
        }
        Ok(())
    }

    fn disable(&mut self, ctx: &mut CheatContext) -> Result<()> {
        let u = &ctx.unreal;
        let pawn = character_pawn(u)?;
        if pawn != 0 && pawn == self.pawn && u.read::<i32>(pawn, "Character", "JumpMaxCount")? == MANY {
            u.write(pawn, "Character", "JumpMaxCount", self.original)?;
        }
        self.pawn = 0;
        Ok(())
    }
}
