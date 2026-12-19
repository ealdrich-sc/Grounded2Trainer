use anyhow::Result;

use super::shared::{slot, PlayerLocation};
use crate::{Cheat, CheatContext};

/// Action: writes slot Value into the root component's RelativeLocation and ComponentToWorld translation.
#[derive(Default)]
pub struct Teleport {
    value: f64,
}

impl Cheat for Teleport {
    fn id(&self) -> &'static str {
        "teleport"
    }

    fn set_value(&mut self, value: f64) {
        self.value = value;
    }

    fn initialize(&mut self, ctx: &mut CheatContext) -> Result<()> {
        PlayerLocation::shared().resolve(ctx)
    }

    fn reset(&mut self) {
        PlayerLocation::shared().reset();
    }

    fn apply(&mut self, ctx: &mut CheatContext) -> Result<()> {
        let mut loc = PlayerLocation::shared();
        let target = loc.slot_target(slot(self.value))?;
        let start = loc.get(&ctx.unreal)?;
        loc.set(&ctx.unreal, target)?;
        loc.set_undo_point(start);
        Ok(())
    }
}
