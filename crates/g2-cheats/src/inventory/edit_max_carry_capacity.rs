//! Port of `EditMaxCarryCapacity.cs`.

use anyhow::{bail, Result};
use g2_memory::MemoryExt;

use super::shared::{map_elements, tag_int_map_offset, TAG_INT_STRIDE};
use crate::{Cheat, CheatContext};

/// Tier 2: raises the max stack size. The item's max stack is looked up from its StackSizeTag in
/// GlobalItemData.StackSizes (TMap of GameplayTag to int) on every call, so while On every stackable entry
/// (original above 1) is set to max(original, Value). Single-item stacks stay 1. Originals are restored on Disable.
/// edit_item_amount reads these map values live as its upper limit, so while this is On it may fill stacks up to the
/// raised maximum; such stacks can remain above the normal maximum after Disable.
#[derive(Default)]
pub struct EditMaxCarryCapacity {
    value: f64,
    map: u64,
    /// Element address -> original value (addresses are distinct, so a list in capture order serves as the map).
    original: Vec<(u64, i32)>,
}

/// The value held in a StackSizes entry: unchanged for single-item stacks, else max(original, Value clamped to 1..=9999).
pub(super) fn carry_target(original: i32, value: f64) -> Option<i32> {
    if original <= 1 {
        return None;
    }
    Some(original.max(value.clamp(1.0, 9999.0) as i32))
}

impl Cheat for EditMaxCarryCapacity {
    fn id(&self) -> &'static str {
        "edit_max_carry_capacity"
    }

    fn set_value(&mut self, value: f64) {
        self.value = value;
    }

    fn initialize(&mut self, ctx: &mut CheatContext) -> Result<()> {
        let u = &ctx.unreal;
        let globals = u.find_instances("GlobalItemData").first().copied().unwrap_or(0);
        if globals == 0 {
            bail!("GlobalItemData not found.");
        }
        self.map = globals.wrapping_add(tag_int_map_offset(u, "GlobalItemData", "StackSizes")?);
        if map_elements(&**u.memory(), self.map, TAG_INT_STRIDE, 256).is_empty() {
            bail!("GlobalItemData.StackSizes is empty.");
        }
        Ok(())
    }

    fn reset(&mut self) {
        self.map = 0;
        self.original.clear();
    }

    fn enable(&mut self, ctx: &mut CheatContext) -> Result<()> {
        let m = ctx.unreal.memory();
        self.original.clear();
        for e in map_elements(&**m, self.map, TAG_INT_STRIDE, 256) {
            // pair {GameplayTag 8, int 4} + hash 8
            self.original.push((e, m.read_i32(e + 8)));
        }
        Ok(())
    }

    fn tick(&mut self, ctx: &mut CheatContext) -> Result<()> {
        let m = ctx.unreal.memory();
        for &(e, original) in &self.original {
            let Some(target) = carry_target(original, self.value) else { continue };
            if m.read_i32(e + 8) != target {
                m.write_i32(e + 8, target);
            }
        }
        Ok(())
    }

    fn disable(&mut self, ctx: &mut CheatContext) -> Result<()> {
        let m = ctx.unreal.memory();
        for &(e, original) in &self.original {
            m.write_i32(e + 8, original);
        }
        self.original.clear();
        Ok(())
    }
}
