//! Port of `InfiniteTorchDuration.cs`.

use std::collections::HashMap;

use anyhow::{anyhow, Result};
use g2_memory::MemoryExt;

use super::shared::{at, equipped_items, find_row, off};
use crate::{Cheat, CheatContext};

/// Tier 1: torches burn by adding to Item.PowerUsed until it reaches the row's PowerData.TotalPowerTimeInHours;
/// we hold PowerUsed at 0 for equipped items whose item row has bIsLightSource.
#[derive(Default)]
pub struct InfiniteTorchDuration {
    power_used: u64,
    handle: u64,
    light_offset: u64,
    light_mask: u8,
    /// (DataTable, RowName) -> row has bIsLightSource.
    is_light: HashMap<(u64, u64), bool>,
}

impl Cheat for InfiniteTorchDuration {
    fn id(&self) -> &'static str {
        "infinite_torch_duration"
    }

    fn initialize(&mut self, ctx: &mut CheatContext) -> Result<()> {
        let u = &ctx.unreal;
        self.power_used = u.checked_offset::<f32>("Item", "PowerUsed")?;
        self.handle = u.offset("Item", "ItemDataRowHandle")?;
        let light = u
            .get_struct_by_name("BaseItemData")
            .and_then(|s| s.properties.iter().find(|p| p.name == "bIsLightSource").cloned())
            .ok_or_else(|| anyhow!("BaseItemData.bIsLightSource not found in this game version."))?;
        self.light_offset = off(light.offset);
        self.light_mask = light.bool_mask;
        u.offset("SurvivalCharacter", "EquipmentComponent")?;
        Ok(())
    }

    fn reset(&mut self) {
        self.is_light.clear();
    }

    fn tick(&mut self, ctx: &mut CheatContext) -> Result<()> {
        let u = &ctx.unreal;
        let m = u.memory();
        for item in equipped_items(u)? {
            if m.read_f32(at(item, self.power_used)) <= 0.0 {
                continue;
            }
            // DataTable, RowName
            let key = (m.read_ptr(at(item, self.handle)), m.read_u64(at(item, self.handle).wrapping_add(8)));
            let light = match self.is_light.get(&key) {
                Some(&light) => light,
                None => {
                    let row = find_row(u, key.0, key.1)?;
                    if row == 0 {
                        continue;
                    }
                    let light = m.read_u8(at(row, self.light_offset)) & self.light_mask != 0;
                    self.is_light.insert(key, light);
                    light
                }
            };
            if light {
                m.write_f32(at(item, self.power_used), 0.0);
            }
        }
        Ok(())
    }
}
