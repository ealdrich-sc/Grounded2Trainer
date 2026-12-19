//! Port of `EditMegaMilkMolar.cs`.

use anyhow::Result;
use g2_memory::MemoryExt;

use super::shared::{at, party_component, struct_size};
use crate::{Cheat, CheatContext};

/// Tier 1: Mega Milk Molars = party upgrade points. The game shows PartyUpgradePoints minus the cost of the
/// bought stack-size tiers (tier n costs n, so a tier-t upgrade has cost t(t+1)/2), so we hold
/// PartyComponent.PartyUpgradePoints at Value + spent to make the remaining balance equal Value.
#[derive(Default)]
pub struct EditMegaMilkMolar {
    value: f64,
    points: u64,
    upgrades: u64,
    tier_field: u64,
    element_size: u64,
}

/// Points spent on stack-size tiers given each upgrade's tier; `None` when a tier is out of range
/// (not the array we expect; write nothing).
pub(super) fn mega_molars_spent(tiers: impl IntoIterator<Item = i32>) -> Option<i64> {
    let mut spent = 0i64;
    for tier in tiers {
        if !(0..=100).contains(&tier) {
            return None;
        }
        spent += (tier * (tier + 1) / 2) as i64;
    }
    Some(spent)
}

impl Cheat for EditMegaMilkMolar {
    fn id(&self) -> &'static str {
        "edit_mega_milk_molar"
    }

    fn set_value(&mut self, value: f64) {
        self.value = value;
    }

    fn initialize(&mut self, ctx: &mut CheatContext) -> Result<()> {
        let u = &ctx.unreal;
        u.offset("InGameGameState", "PartyComponent")?;
        self.points = u.checked_offset::<i32>("PartyComponent", "PartyUpgradePoints")?;
        self.upgrades = u.offset("PartyComponent", "ItemStackUpgrades")?;
        self.tier_field = u.checked_offset::<i32>("ItemStackUpgrade", "Tier")?;
        self.element_size = struct_size(u, "ItemStackUpgrade")?;
        Ok(())
    }

    fn tick(&mut self, ctx: &mut CheatContext) -> Result<()> {
        let u = &ctx.unreal;
        let m = u.memory();
        let party = party_component(u)?;
        if party == 0 {
            return Ok(());
        }
        let data = m.read_ptr(at(party, self.upgrades));
        let num = m.read_i32(at(party, self.upgrades).wrapping_add(8));
        if !(0..=64).contains(&num) {
            return Ok(());
        }
        let tiers = (0..num as u64).map(|i| m.read_i32(at(data, i * self.element_size + self.tier_field)));
        let Some(spent) = mega_molars_spent(tiers) else { return Ok(()) };
        let want = (self.value + spent as f64).clamp(0.0, 999_999_999.0) as i32;
        if m.read_i32(at(party, self.points)) != want {
            m.write_i32(at(party, self.points), want);
        }
        Ok(())
    }
}
