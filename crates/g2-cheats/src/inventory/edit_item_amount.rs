//! Port of `EditItemAmount.cs`.

use anyhow::{anyhow, bail, Result};
use g2_memory::{is_user_ptr, MemoryExt, Pod};
use g2_unreal::UnrealEngine;

use super::shared::{at, find_row, map_elements, off, party_component, struct_size, tag_int_map_offset, TAG_INT_STRIDE};
use crate::{Cheat, CheatContext};

/// Tier 1 (action): writes Item.StackSize of the item in inventory slot 0 (lowest Item.InventorySlot) of the pawn's InventoryComponent.
/// The value is clamped to the item's maximum stack, computed the way the game's Item::GetMaxStackSize does it:
/// 1 when the item row cannot stack (uses power, has durability, can spoil), otherwise
/// GlobalItemData.StackSizes[row.StackSizeTag] + party stack-upgrade tier for that tag x GlobalItemData.ItemStackBonusPerTier.
/// Items whose maximum is 1 (tools, armour, ...) are refused. StackSizes is read live, so while edit_max_carry_capacity
/// is On (it raises those map values in place) its raised maximum is the limit.
/// Not replicated: one hard-coded "never stacks" tag in the game's CanStack check; such items normally map to 1 anyway.
#[derive(Default)]
pub struct EditItemAmount {
    value: f64,
    items: u64,
    slot: u64,
    stack: u64,
    handle: u64,
    handle_table: u64,
    handle_row: u64,
    stack_tag: u64,
    uses_power_offset: u64,
    uses_power_mask: u8,
    durability: u64,
    spoil_state: u64,
    bonus_per_tier: u64,
    upgrades: u64,
    upgrade_size: u64,
    upgrade_tag: u64,
    upgrade_tier: u64,
    stack_sizes: u64,
    globals: u64,
}

/// The value written to StackSize: Value clamped to 1..=min(max, 9999). `max` must be at least 2.
pub(super) fn stack_target(value: f64, max: i32) -> i32 {
    value.clamp(1.0, max.min(9999) as f64) as i32
}

/// Offset (from the owning object) of `field` inside the struct property `struct_property`.
fn nested_offset<T: Pod>(u: &UnrealEngine, class_name: &str, struct_property: &str, field: &str) -> Result<u64> {
    let p = u
        .find_property(class_name, struct_property)
        .ok_or_else(|| anyhow!("{class_name}.{struct_property} not found in this game version."))?;
    let Some(detail) = p.detail.as_deref() else { bail!("{class_name}.{struct_property} is not a struct.") };
    Ok(off(p.offset).wrapping_add(u.checked_offset::<T>(detail, field)?))
}

impl EditItemAmount {
    /// The item's maximum stack size as the game computes it (see the type comment).
    fn max_stack(&self, u: &UnrealEngine, item: u64) -> Result<i32> {
        let m = u.memory();
        let table = m.read_ptr(at(item, self.handle.wrapping_add(self.handle_table)));
        let row_name = m.read_u64(at(item, self.handle.wrapping_add(self.handle_row)));
        if !is_user_ptr(table) || !u.is_a(table, "DataTable") {
            bail!("The first item has no item data table.");
        }
        let row_struct = u.read_object(table, "DataTable", "RowStruct")?;
        if !u.class_derives_from(row_struct, "BaseItemData") {
            bail!("The first item's data table is not an item table.");
        }
        let row = find_row(u, table, row_name)?;
        if !is_user_ptr(row) {
            bail!("The first item's data row was not found.");
        }

        // CanStack: power users, items with durability and spoilable items never stack.
        if m.read_u8(at(row, self.uses_power_offset)) & self.uses_power_mask != 0 {
            return Ok(1);
        }
        if m.read_f32(at(row, self.durability)) > 0.0 {
            return Ok(1);
        }
        if m.read_u8(at(row, self.spoil_state)) != 0 {
            return Ok(1);
        }

        let tag = m.read_u64(at(row, self.stack_tag));
        let mut max = 0i32;
        for e in map_elements(&**m, self.stack_sizes, TAG_INT_STRIDE, 256) {
            // pair {GameplayTag 8, int 4} + hash 8
            if m.read_u64(e) == tag {
                max = m.read_i32(e + 8);
                break;
            }
        }

        let party = party_component(u)?;
        if party != 0 {
            let data = m.read_ptr(at(party, self.upgrades));
            let num = m.read_i32(at(party, self.upgrades).wrapping_add(8));
            if (1..=64).contains(&num) {
                for i in 0..num as u64 {
                    let e = at(data, i * self.upgrade_size);
                    if m.read_u64(at(e, self.upgrade_tag)) != tag {
                        continue;
                    }
                    let tier = m.read_i32(at(e, self.upgrade_tier));
                    if (1..=100).contains(&tier) {
                        max = max.wrapping_add(tier.wrapping_mul(m.read_i32(at(self.globals, self.bonus_per_tier))));
                    }
                    break;
                }
            }
        }
        Ok(max)
    }
}

impl Cheat for EditItemAmount {
    fn id(&self) -> &'static str {
        "edit_item_amount"
    }

    fn set_value(&mut self, value: f64) {
        self.value = value;
    }

    fn initialize(&mut self, ctx: &mut CheatContext) -> Result<()> {
        let u = &ctx.unreal;
        u.offset("SurvivalCharacter", "InventoryComponent")?;
        self.items = u.offset("InventoryComponent", "Items")?;
        self.slot = u.checked_offset::<i32>("Item", "InventorySlot")?;
        self.stack = u.checked_offset::<i32>("Item", "StackSize")?;
        self.handle = u.offset("Item", "ItemDataRowHandle")?;
        self.handle_table = u.checked_offset::<u64>("DataTableRowHandle", "DataTable")?;
        self.handle_row = u.checked_offset::<u64>("DataTableRowHandle", "RowName")?;

        self.stack_tag = u.checked_offset::<u64>("BaseItemData", "StackSizeTag")?;
        let power = u
            .find_property("BaseItemData", "PowerData")
            .ok_or_else(|| anyhow!("BaseItemData.PowerData not found in this game version."))?;
        let uses_power = u
            .find_property(power.detail.as_deref().unwrap_or("ItemPowerData"), "UsesPower")
            .ok_or_else(|| anyhow!("ItemPowerData.UsesPower not found in this game version."))?;
        self.uses_power_offset = off(power.offset.wrapping_add(uses_power.offset));
        self.uses_power_mask = uses_power.bool_mask;
        self.durability = nested_offset::<f32>(u, "BaseItemData", "EquippableData", "Durability")?;
        self.spoil_state = nested_offset::<u8>(u, "BaseItemData", "SpoilData", "SpoilState")?;

        self.globals = u.find_instances("GlobalItemData").first().copied().unwrap_or(0);
        if self.globals == 0 {
            bail!("GlobalItemData not found.");
        }
        self.stack_sizes = self.globals.wrapping_add(tag_int_map_offset(u, "GlobalItemData", "StackSizes")?);
        self.bonus_per_tier = u.checked_offset::<i32>("GlobalItemData", "ItemStackBonusPerTier")?;
        u.offset("InGameGameState", "PartyComponent")?;
        self.upgrades = u.offset("PartyComponent", "ItemStackUpgrades")?;
        self.upgrade_size = struct_size(u, "ItemStackUpgrade")?;
        self.upgrade_tag = u.checked_offset::<u64>("ItemStackUpgrade", "ItemStackTag")?;
        self.upgrade_tier = u.checked_offset::<i32>("ItemStackUpgrade", "Tier")?;
        Ok(())
    }

    fn reset(&mut self) {
        self.stack_sizes = 0;
        self.globals = 0;
    }

    fn apply(&mut self, ctx: &mut CheatContext) -> Result<()> {
        let u = &ctx.unreal;
        let m = u.memory();
        let pawn = u.local_pawn()?;
        let inventory = u.read_object(pawn, "SurvivalCharacter", "InventoryComponent")?;
        if inventory == 0 || !u.is_a(pawn, "SurvivalCharacter") || !u.is_a(inventory, "InventoryComponent") {
            bail!("No player inventory (not in game?).");
        }
        let mut first = 0u64;
        let mut best = i32::MAX;
        for item in u.read_object_array(at(inventory, self.items), 512) {
            if item == 0 || !u.is_a(item, "Item") {
                continue;
            }
            let slot = m.read_i32(at(item, self.slot));
            if slot >= 0 && slot < best {
                (best, first) = (slot, item);
            }
        }
        if first == 0 {
            bail!("The inventory is empty.");
        }
        if m.read_i32(at(first, self.stack)) < 1 {
            bail!("The first item has no stack count.");
        }
        let max = self.max_stack(u, first)?;
        if max <= 1 {
            bail!("The first item does not stack (its maximum is 1).");
        }
        m.write_i32(at(first, self.stack), stack_target(self.value, max));
        Ok(())
    }
}
