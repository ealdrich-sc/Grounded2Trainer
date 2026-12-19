//! Port of `EditMilkMolar.cs`.

use std::collections::HashMap;

use anyhow::{anyhow, bail, Result};
use g2_memory::{is_user_ptr, MemoryExt};

use super::shared::{at, field_offset, find_row, off, party_component, struct_size};
use crate::{Cheat, CheatContext};

/// Tier 1: Milk Molars = personal upgrade points. The game shows PartyComponent.PersonalUpgradePoints minus what the
/// local player spent (sum over PlayerUpgradeComponent.PlayerUpgrades of each bought tier's cost from
/// Table_PlayerUpgrades: CustomCost when set, else BaseCost + tier), so we hold the total at Value + spent.
#[derive(Default)]
pub struct EditMilkMolar {
    value: f64,
    points: u64,
    upgrades: u64,
    upgrade_size: u64,
    tier_field: u64,
    base_cost: u64,
    tiers: u64,
    tier_size: u64,
    custom_cost: u64,
    table: u64,
    /// Upgrade row name -> row memory in the upgrades table.
    rows: HashMap<u64, u64>,
}

/// Cost the game charged for tiers 1..=`tier` of one upgrade: the tier's CustomCost when set (`custom_cost(t - 1)`
/// returns it), else `base_cost + t`. Tiers past the row's tier array (beyond one extra) cost nothing.
pub(super) fn upgrade_spent(tier: i32, tier_count: i32, base_cost: i32, mut custom_cost: impl FnMut(i32) -> Option<i32>) -> i64 {
    let mut spent = 0i64;
    for t in 1..=tier {
        if tier_count < t - 1 {
            continue; // the game charges nothing here
        }
        let custom = if t - 1 < tier_count { custom_cost(t - 1) } else { None };
        spent += custom.unwrap_or(base_cost.wrapping_add(t)) as i64;
    }
    spent
}

impl Cheat for EditMilkMolar {
    fn id(&self) -> &'static str {
        "edit_milk_molar"
    }

    fn set_value(&mut self, value: f64) {
        self.value = value;
    }

    fn initialize(&mut self, ctx: &mut CheatContext) -> Result<()> {
        let u = &ctx.unreal;
        u.offset("InGameGameState", "PartyComponent")?;
        self.points = u.checked_offset::<i32>("PartyComponent", "PersonalUpgradePoints")?;
        self.upgrades = u.offset("PlayerUpgradeComponent", "PlayerUpgrades")?;
        u.offset("SurvivalPlayerState", "PlayerUpgradeComponent")?;
        self.upgrade_size = struct_size(u, "PlayerUpgrade")?;
        self.tier_field = u.checked_offset::<i32>("PlayerUpgrade", "Tier")?;
        self.base_cost = u.checked_offset::<i32>("PlayerUpgradeData", "BaseCost")?;
        self.tiers = field_offset(u, "PlayerUpgradeData", "Tiers")?;
        self.tier_size = struct_size(u, "PlayerUpgradeTier")?;
        let custom_cost = u
            .find_property("PlayerUpgradeTier", "CustomCost")
            .ok_or_else(|| anyhow!("PlayerUpgradeTier.CustomCost not found in this game version."))?;
        // TOptional<int>: int value, then bool IsSet
        if custom_cost.type_name != "OptionalProperty"
            || custom_cost.detail.as_deref() != Some("IntProperty")
            || custom_cost.element_size < 5
        {
            bail!(
                "PlayerUpgradeTier.CustomCost is {} ({} bytes), not an optional int.",
                custom_cost.type_text(),
                custom_cost.element_size
            );
        }
        self.custom_cost = off(custom_cost.offset);
        let globals = u.find_instances("GlobalTableData").first().copied().unwrap_or(0);
        self.table = u.read_object(globals, "GlobalTableData", "PlayerUpgradesTable")?;
        if self.table == 0 || !u.is_a(self.table, "DataTable") {
            bail!("GlobalTableData.PlayerUpgradesTable not found.");
        }
        Ok(())
    }

    fn reset(&mut self) {
        self.rows.clear();
        self.table = 0;
    }

    fn tick(&mut self, ctx: &mut CheatContext) -> Result<()> {
        let u = &ctx.unreal;
        let m = u.memory();
        let party = party_component(u)?;
        let state = u.read_object(u.player_controller()?, "Controller", "PlayerState")?;
        let upgrades = u.read_object(state, "SurvivalPlayerState", "PlayerUpgradeComponent")?;
        if party == 0
            || upgrades == 0
            || !u.is_a(upgrades, "PlayerUpgradeComponent")
            || u.is_a(upgrades, "PlayerBuggyUpgradeComponent")
        {
            return Ok(());
        }

        let data = m.read_ptr(at(upgrades, self.upgrades));
        let num = m.read_i32(at(upgrades, self.upgrades).wrapping_add(8));
        if !(0..=256).contains(&num) {
            return Ok(());
        }
        let mut spent = 0i64;
        for i in 0..num as u64 {
            let e = at(data, i * self.upgrade_size);
            let tier = m.read_i32(at(e, self.tier_field));
            let name = m.read_u64(e);
            let row = match self.rows.get(&name) {
                Some(&row) => row,
                None => {
                    let row = find_row(u, self.table, name)?;
                    if row != 0 {
                        self.rows.insert(name, row);
                    }
                    row
                }
            };
            if !(0..=100).contains(&tier) || !is_user_ptr(row) {
                return Ok(()); // unexpected data; write nothing
            }
            let base_cost = m.read_i32(at(row, self.base_cost));
            let tiers = m.read_ptr(at(row, self.tiers));
            let tier_count = m.read_i32(at(row, self.tiers).wrapping_add(8));
            spent += upgrade_spent(tier, tier_count, base_cost, |index| {
                let te = at(tiers, index as u64 * self.tier_size);
                // TOptional<int>: value, then IsSet
                (m.read_u8(at(te, self.custom_cost).wrapping_add(4)) != 0).then(|| m.read_i32(at(te, self.custom_cost)))
            });
        }
        let want = (self.value + spent as f64).clamp(0.0, 999_999_999.0) as i32;
        if m.read_i32(at(party, self.points)) != want {
            m.write_i32(at(party, self.points), want);
        }
        Ok(())
    }
}
