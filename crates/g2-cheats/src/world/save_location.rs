use anyhow::Result;

use super::shared::{slot, PlayerLocation};
use crate::{Cheat, CheatContext};

/// Action: stores the player's root-component world location in slot Value (trainer memory only).
#[derive(Default)]
pub struct SaveLocation {
    value: f64,
}

impl Cheat for SaveLocation {
    fn id(&self) -> &'static str {
        "save_location"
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
        let here = loc.get(&ctx.unreal)?;
        loc.save(slot(self.value), here);
        Ok(())
    }
}
