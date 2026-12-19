//! Port of `EditRawScience.cs`.

use anyhow::Result;
use g2_memory::MemoryExt;

use super::shared::{at, party_component};
use crate::{Cheat, CheatContext};

/// Tier 1: holds PartyComponent.ScienceFound (the party's Raw Science balance) at Value.
#[derive(Default)]
pub struct EditRawScience {
    value: f64,
    science: u64,
}

impl Cheat for EditRawScience {
    fn id(&self) -> &'static str {
        "edit_raw_science"
    }

    fn set_value(&mut self, value: f64) {
        self.value = value;
    }

    fn initialize(&mut self, ctx: &mut CheatContext) -> Result<()> {
        let u = &ctx.unreal;
        self.science = u.checked_offset::<i32>("PartyComponent", "ScienceFound")?;
        u.offset("InGameGameState", "PartyComponent")?;
        Ok(())
    }

    fn tick(&mut self, ctx: &mut CheatContext) -> Result<()> {
        let u = &ctx.unreal;
        let party = party_component(u)?;
        if party == 0 {
            return Ok(());
        }
        let m = u.memory();
        let want = self.value.clamp(0.0, 999_999_999.0) as i32;
        if m.read_i32(at(party, self.science)) != want {
            m.write_i32(at(party, self.science), want);
        }
        Ok(())
    }
}
