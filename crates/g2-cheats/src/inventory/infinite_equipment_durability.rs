//! Port of `InfiniteEquipmentDurability.cs`.

use std::collections::HashMap;

use anyhow::Result;
use g2_memory::MemoryExt;

use super::shared::{at, equipped_items, EQUIPMENT_SLOTS};
use crate::{Cheat, CheatContext};

/// Tier 1: holds Item.DurabilityRemaining of each equipped item at the highest value seen while On
/// (the true max depends on tier/enhancements and is not a stored property). Items without durability (0) are skipped.
#[derive(Default)]
pub struct InfiniteEquipmentDurability {
    durability: u64,
    row_name: u64,
    /// Item -> (row name when seen, highest durability seen).
    seen: HashMap<u64, Seen>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Seen {
    pub row: u64,
    pub max: f32,
}

/// Updates the record for one item (a different row name means the item object was reused: start over) and returns
/// the value to write, if any.
pub(super) fn track_durability(seen: Option<Seen>, row: u64, now: f32) -> (Seen, Option<f32>) {
    let mut s = match seen {
        Some(s) if s.row == row => s,
        _ => Seen { row, max: 0.0 },
    };
    if now > s.max && now < 1_000_000.0 {
        s.max = now;
    }
    let write = (s.max > 0.0 && now < s.max).then_some(s.max);
    (s, write)
}

impl Cheat for InfiniteEquipmentDurability {
    fn id(&self) -> &'static str {
        "infinite_equipment_durability"
    }

    fn initialize(&mut self, ctx: &mut CheatContext) -> Result<()> {
        let u = &ctx.unreal;
        self.durability = u.checked_offset::<f32>("Item", "DurabilityRemaining")?;
        self.row_name = u.offset("Item", "ItemDataRowHandle")?.wrapping_add(8); // DataTableRowHandle.RowName
        for slot in EQUIPMENT_SLOTS {
            u.offset("EquipmentComponent", slot)?;
        }
        u.offset("SurvivalCharacter", "EquipmentComponent")?;
        Ok(())
    }

    fn reset(&mut self) {
        self.seen.clear();
    }

    fn enable(&mut self, _ctx: &mut CheatContext) -> Result<()> {
        self.seen.clear();
        Ok(())
    }

    fn tick(&mut self, ctx: &mut CheatContext) -> Result<()> {
        let u = &ctx.unreal;
        let m = u.memory();
        for item in equipped_items(u)? {
            let now = m.read_f32(at(item, self.durability));
            let row = m.read_u64(at(item, self.row_name));
            let (s, write) = track_durability(self.seen.get(&item).copied(), row, now);
            self.seen.insert(item, s);
            if let Some(v) = write {
                m.write_f32(at(item, self.durability), v);
            }
        }
        Ok(())
    }
}
