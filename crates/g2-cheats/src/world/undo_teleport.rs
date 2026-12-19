use anyhow::Result;

use super::shared::PlayerLocation;
use crate::{Cheat, CheatContext};

/// Action: teleports back to where the last teleport started (pressing again goes forward again).
#[derive(Default)]
pub struct UndoTeleport;

impl Cheat for UndoTeleport {
    fn id(&self) -> &'static str {
        "undo_teleport"
    }

    fn initialize(&mut self, ctx: &mut CheatContext) -> Result<()> {
        PlayerLocation::shared().resolve(ctx)
    }

    fn reset(&mut self) {
        PlayerLocation::shared().reset();
    }

    fn apply(&mut self, ctx: &mut CheatContext) -> Result<()> {
        let mut loc = PlayerLocation::shared();
        let back = loc.undo_target()?;
        let here = loc.get(&ctx.unreal)?;
        loc.set(&ctx.unreal, back)?;
        loc.set_undo_point(here);
        Ok(())
    }
}
