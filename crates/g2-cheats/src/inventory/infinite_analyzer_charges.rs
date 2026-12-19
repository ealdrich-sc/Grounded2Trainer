//! Port of `InfiniteAnalyzerCharges.cs`.

use std::time::{Duration, Instant};

use anyhow::{anyhow, bail, Result};
use g2_memory::MemoryExt;

use super::shared::{at, off};
use crate::{Cheat, CheatContext};

const RESCAN_INTERVAL: Duration = Duration::from_secs(30);

/// Tier 1: holds ResourceAnalyzerBuilding.PowerReservoir.ChargesStored (float) at MaxPowerCapacity (int; what GetChargeCapacity returns)
/// for every analyzer in the world. The analyzer list comes from a fresh read of the object table, taken when the
/// World changes (save load) and every 30 s; each analyzer is re-checked live before every write.
#[derive(Default)]
pub struct InfiniteAnalyzerCharges {
    charges: u64,
    capacity: u64,
    analyzers: Vec<u64>,
    /// Time of the next object-table scan; `None` = scan on the next tick (C# DateTime.MinValue).
    next_scan: Option<Instant>,
    world: u64,
}

impl Cheat for InfiniteAnalyzerCharges {
    fn id(&self) -> &'static str {
        "infinite_analyzer_charges"
    }

    fn initialize(&mut self, ctx: &mut CheatContext) -> Result<()> {
        let u = &ctx.unreal;
        let reservoir = u
            .find_property("ResourceAnalyzerBuilding", "PowerReservoir")
            .ok_or_else(|| anyhow!("ResourceAnalyzerBuilding.PowerReservoir not found in this game version."))?;
        let Some(detail) = reservoir.detail.as_deref() else {
            bail!("ResourceAnalyzerBuilding.PowerReservoir is not a struct.")
        };
        self.charges = off(reservoir.offset).wrapping_add(u.checked_offset::<f32>(detail, "ChargesStored")?);
        self.capacity = u.checked_offset::<i32>("ResourceAnalyzerBuilding", "MaxPowerCapacity")?;
        Ok(())
    }

    fn reset(&mut self) {
        self.analyzers = Vec::new();
        self.next_scan = None;
        self.world = 0;
    }

    fn enable(&mut self, _ctx: &mut CheatContext) -> Result<()> {
        self.next_scan = None;
        Ok(())
    }

    fn tick(&mut self, ctx: &mut CheatContext) -> Result<()> {
        let u = &ctx.unreal;
        let world = u.world()?;
        if world != self.world {
            self.world = world;
            self.analyzers.clear();
            self.next_scan = None;
        }
        if world == 0 {
            return Ok(());
        }
        let now = Instant::now();
        if self.next_scan.is_none_or(|t| now >= t) {
            u.refresh(); // re-read the object table so destroyed analyzers drop out and new ones appear
            self.analyzers = u.find_instances("ResourceAnalyzerBuilding");
            self.next_scan = Some(now + RESCAN_INTERVAL);
        }
        let m = u.memory();
        for &a in &self.analyzers {
            if !u.is_a(a, "ResourceAnalyzerBuilding") {
                continue; // live class check: destroyed or reused since the scan
            }
            let capacity = m.read_i32(at(a, self.capacity));
            if !(1..=1000).contains(&capacity) {
                continue;
            }
            if m.read_f32(at(a, self.charges)) < capacity as f32 {
                m.write_f32(at(a, self.charges), capacity as f32);
            }
        }
        Ok(())
    }
}
