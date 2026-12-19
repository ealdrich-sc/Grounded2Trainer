//! Port of `FastBrainPower.cs`.

use anyhow::{bail, Result};
use g2_memory::MemoryExt;

use super::shared::{map_elements, tag_int_map_offset, TAG_INT_STRIDE};
use crate::{Cheat, CheatContext};

const MULTIPLIER: i32 = 10;

/// Tier 2: research ("brain power") progress is granted per analyzed resource from GlobalItemData.ResearchPoints
/// (TMap of rarity GameplayTag to int, read at grant time). While On every entry is multiplied by 10; restored on Disable.
#[derive(Default)]
pub struct FastBrainPower {
    map: u64,
    /// Element address -> original value (addresses are distinct, so a list in capture order serves as the map).
    original: Vec<(u64, i32)>,
}

/// Only plausible research values are captured (and later multiplied).
pub(super) fn is_plausible_research(v: i32) -> bool {
    v > 0 && v < 100_000
}

impl Cheat for FastBrainPower {
    fn id(&self) -> &'static str {
        "fast_brain_power"
    }

    fn initialize(&mut self, ctx: &mut CheatContext) -> Result<()> {
        let u = &ctx.unreal;
        let globals = u.find_instances("GlobalItemData").first().copied().unwrap_or(0);
        if globals == 0 {
            bail!("GlobalItemData not found.");
        }
        self.map = globals.wrapping_add(tag_int_map_offset(u, "GlobalItemData", "ResearchPoints")?);
        if map_elements(&**u.memory(), self.map, TAG_INT_STRIDE, 256).is_empty() {
            bail!("GlobalItemData.ResearchPoints is empty.");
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
            let v = m.read_i32(e + 8);
            if is_plausible_research(v) {
                self.original.push((e, v));
            }
        }
        Ok(())
    }

    fn tick(&mut self, ctx: &mut CheatContext) -> Result<()> {
        let m = ctx.unreal.memory();
        for &(e, original) in &self.original {
            if m.read_i32(e + 8) != original * MULTIPLIER {
                m.write_i32(e + 8, original * MULTIPLIER);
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
