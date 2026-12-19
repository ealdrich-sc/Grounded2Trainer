use std::collections::HashMap;
use std::time::{Duration, Instant};

use anyhow::Result;
use g2_memory::{is_user_ptr, MemoryExt};
use g2_unreal::ObjectArray;

use crate::{Cheat, CheatContext};

const RESCAN_EVERY: Duration = Duration::from_secs(3);

/// Tier 1: Actor.CustomTimeDilation = Value on every non-player Character (creatures, NPCs).
/// The list comes from PersistentLevel's actor array (located at runtime as the TArray whose first element
/// is the WorldSettings actor, an engine invariant) and is rebuilt every few seconds, which is far cheaper
/// than re-reading the whole object table. Every tick re-reads the level (a save load or level change drops the
/// list at once) and every write first checks that the address still holds an object of the class seen at scan time.
pub struct AiSpeed {
    /// Actor -> (class at capture time, game's own value).
    originals: HashMap<u64, (u64, f32)>,
    class_verdict: HashMap<u64, bool>,
    targets: Vec<(u64, u64)>,
    /// `None` = never scanned (C# DateTime.MinValue).
    last_scan: Option<Instant>,
    /// -1 = not located yet.
    actors_offset: i64,
    dilation: u64,
    level: u64,
    value: f64,
}

impl Default for AiSpeed {
    fn default() -> Self {
        AiSpeed {
            originals: HashMap::new(),
            class_verdict: HashMap::new(),
            targets: Vec::new(),
            last_scan: None,
            actors_offset: -1,
            dilation: 0,
            level: 0,
            value: 0.0,
        }
    }
}

impl AiSpeed {
    fn current_level(ctx: &CheatContext) -> Result<u64> {
        let u = &ctx.unreal;
        u.read_object(u.world()?, "World", "PersistentLevel")
    }

    /// True when the object at `actor` still has the class pointer recorded at scan time.
    fn still_is(ctx: &CheatContext, actor: u64, cls: u64) -> bool {
        ctx.process.read_ptr(actor.wrapping_add(ObjectArray::OFF_CLASS)) == cls
    }

    /// Non-player Characters currently in the persistent level; also drops originals of actors that are gone.
    fn scan(&mut self, ctx: &CheatContext, level: u64) -> Result<Vec<(u64, u64)>> {
        let mut result = Vec::new();
        if level != self.level {
            self.level = level;
            self.actors_offset = -1;
            self.originals.clear();
        }
        if level == 0 {
            return Ok(result);
        }
        if self.actors_offset < 0 {
            self.actors_offset = Self::find_actors_array(ctx, level)?; // retried while the level is still loading
        }
        if self.actors_offset < 0 {
            return Ok(result);
        }

        let u = &ctx.unreal;
        let p = &ctx.process;
        let local_pawn = u.local_pawn()?;
        for actor in u.read_object_array(level.wrapping_add(self.actors_offset as u64), 1_000_000) {
            if actor == 0 || actor == local_pawn || !is_user_ptr(actor) {
                continue;
            }
            let cls = p.read_ptr(actor.wrapping_add(ObjectArray::OFF_CLASS));
            if cls == 0 {
                continue;
            }
            let matches = *self.class_verdict.entry(cls).or_insert_with(|| {
                u.class_derives_from(cls, "Character") && !u.class_derives_from(cls, "SurvivalPlayerCharacter")
            });
            if matches {
                result.push((actor, cls));
            }
        }
        let alive: HashMap<u64, u64> = result.iter().copied().collect();
        self.originals.retain(|a, (cls, _)| alive.get(a) == Some(cls));
        Ok(result)
    }

    /// Offset of ULevel::Actors: a TArray of actors whose element 0 is the level's WorldSettings.
    fn find_actors_array(ctx: &CheatContext, level: u64) -> Result<i64> {
        let u = &ctx.unreal;
        let p = &ctx.process;
        let settings = u.read_object(level, "Level", "WorldSettings")?;
        if settings == 0 {
            return Ok(-1);
        }
        let limit = u.offset("Level", "WorldSettings")?;
        for off in (0x28..limit).step_by(8) {
            let data = p.read_ptr(level.wrapping_add(off));
            let num = p.read_i32(level.wrapping_add(off + 8));
            let max = p.read_i32(level.wrapping_add(off + 12));
            if num > 0 && num <= max && is_user_ptr(data) && p.read_ptr(data) == settings {
                return Ok(off as i64);
            }
        }
        Ok(-1)
    }
}

impl Cheat for AiSpeed {
    fn id(&self) -> &'static str {
        "ai_speed"
    }

    fn set_value(&mut self, value: f64) {
        self.value = value;
    }

    fn initialize(&mut self, ctx: &mut CheatContext) -> Result<()> {
        let u = &ctx.unreal;
        u.offset("World", "PersistentLevel")?;
        u.offset("Level", "WorldSettings")?;
        self.dilation = u.checked_offset::<f32>("Actor", "CustomTimeDilation")?;
        Ok(())
    }

    fn reset(&mut self) {
        self.originals.clear();
        self.class_verdict.clear();
        self.targets = Vec::new();
        self.last_scan = None;
        self.actors_offset = -1;
        self.level = 0;
    }

    fn enable(&mut self, _ctx: &mut CheatContext) -> Result<()> {
        self.last_scan = None;
        Ok(())
    }

    fn tick(&mut self, ctx: &mut CheatContext) -> Result<()> {
        let level = Self::current_level(ctx)?;
        if level != self.level {
            // Save load / level change: every cached address belongs to the old level.
            self.targets.clear();
            self.originals.clear();
            self.last_scan = None;
        }
        if self.last_scan.is_none_or(|t| t.elapsed() > RESCAN_EVERY) {
            self.targets = self.scan(ctx, level)?;
            self.last_scan = Some(Instant::now());
        }
        let want = self.value as f32;
        let p = &ctx.process;
        for &(a, cls) in &self.targets {
            if !Self::still_is(ctx, a, cls) {
                continue;
            }
            let addr = a.wrapping_add(self.dilation);
            let Some(cur) = p.try_read_value::<f32>(addr) else { continue };
            self.originals.entry(a).or_insert((cls, cur));
            if cur != want {
                p.write(addr, want);
            }
        }
        Ok(())
    }

    fn disable(&mut self, ctx: &mut CheatContext) -> Result<()> {
        let level = Self::current_level(ctx)?;
        for (a, cls) in self.scan(ctx, level)? {
            if let Some(&(original_class, original_value)) = self.originals.get(&a) {
                if original_class == cls && Self::still_is(ctx, a, cls) {
                    ctx.process.write(a.wrapping_add(self.dilation), original_value);
                }
            }
        }
        self.originals.clear();
        self.targets.clear();
        Ok(())
    }
}
