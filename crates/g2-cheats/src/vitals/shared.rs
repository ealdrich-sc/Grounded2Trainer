//! Object chains and value holds shared by the vitals cheats (port of `VitalsShared.cs`).

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex, MutexGuard};

use anyhow::{anyhow, bail, Result};
use g2_memory::{is_user_ptr, MemoryExt, Pod};
use g2_unreal::{ObjectArray, UnrealEngine};

// ---------------------------------------------------------------- object chains (C# `VitalsChain`)
// Every call re-reads from the root, so respawns and reloads are picked up.

/// Class pointer -> "derives from SurvivalCharacter". Class objects live as long as the process; cleared by [`reset`].
static PAWN_CLASS_VERDICT: LazyLock<Mutex<HashMap<u64, bool>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

fn verdicts() -> MutexGuard<'static, HashMap<u64, bool>> {
    PAWN_CLASS_VERDICT.lock().unwrap_or_else(|e| e.into_inner())
}

/// Forgets cached verdicts (game exited). Called by every vitals cheat that uses [`component`]; idempotent,
/// touches no game memory.
pub fn reset() {
    verdicts().clear();
}

/// A component of the local player's SurvivalCharacter (e.g. "HealthComponent"), or 0 when there is no pawn or the
/// controlled pawn is something else (spectator/death cam, mount, cutscene pawn) whose layout differs.
pub fn component(ue: &UnrealEngine, property: &str) -> Result<u64> {
    let pawn = ue.local_pawn()?;
    if !is_user_ptr(pawn) {
        return Ok(0);
    }
    let cls = ue.memory().read_ptr(pawn.wrapping_add(ObjectArray::OFF_CLASS)); // read live every call: the verdict follows the object's real class
    if !is_user_ptr(cls) {
        return Ok(0);
    }
    let ok = *verdicts().entry(cls).or_insert_with(|| ue.class_derives_from(cls, "SurvivalCharacter"));
    if ok {
        ue.read_object(pawn, "SurvivalCharacter", property)
    } else {
        Ok(0)
    }
}

/// World.GameState.SurvivalModeManagerComponent.GameModeSettings (the live game-mode rules), or 0 in menus.
pub fn game_mode_settings(ue: &UnrealEngine) -> Result<u64> {
    let state = ue.read_object(ue.world()?, "World", "GameState")?;
    if !is_user_ptr(state) || !ue.is_a(state, "InGameGameState") {
        return Ok(0);
    }
    let manager = ue.read_object(state, "InGameGameState", "SurvivalModeManagerComponent")?;
    let settings = ue.read_object(manager, "SurvivalModeManagerComponent", "GameModeSettings")?;
    Ok(if is_user_ptr(settings) && ue.is_a(settings, "SurvivalGameModeSettings") { settings } else { 0 })
}

/// Errs (unavailable) when any of the named properties is missing in this game version.
pub fn require(ue: &UnrealEngine, class_name: &str, properties: &[&str]) -> Result<()> {
    for p in properties {
        ue.offset(class_name, p)?;
    }
    Ok(())
}

/// Offset (from the owning object) of `field` inside the struct property `struct_property`, taking the struct's
/// name from the reflected property and checking that `T` matches the field.
pub fn nested_offset<T: Pod>(ue: &UnrealEngine, class_name: &str, struct_property: &str, field: &str) -> Result<u64> {
    let p = ue
        .find_property(class_name, struct_property)
        .ok_or_else(|| anyhow!("{class_name}.{struct_property} not found in this game version."))?;
    let detail = match (&p.detail, p.type_name.as_str()) {
        (Some(d), "StructProperty") => d,
        _ => bail!("{class_name}.{struct_property} is {}, not a struct.", p.type_text()),
    };
    Ok((p.offset as i64 as u64).wrapping_add(ue.checked_offset::<T>(detail, field)?))
}

// ---------------------------------------------------------------- holds

/// Who a hold's captured original belongs to: (object, World). Pure bookkeeping shared by [`FloatHold`] and
/// [`BoolHold`]; it never touches game memory.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct Capture<T> {
    object: u64,
    world: u64,
    original: T,
}

impl<T: Copy + Default> Capture<T> {
    /// True when the captured original does not belong to (obj, world), so the game's value must be captured anew.
    fn is_stale(&self, obj: u64, world: u64) -> bool {
        obj != self.object || world != self.world
    }

    fn capture(&mut self, obj: u64, world: u64, original: T) {
        *self = Capture { object: obj, world, original };
    }

    /// True when `current` is still the object we changed (an old pawn may be freed). The World check is done
    /// separately by the caller, after this one, so the World is read only when needed (as in C#).
    fn owns(&self, current: u64) -> bool {
        self.object != 0 && self.object == current
    }

    /// After a restore attempt: the object is no longer ours (World and original are kept, as in C#).
    fn release(&mut self) {
        self.object = 0;
    }

    /// Drops the capture (game exited).
    fn forget(&mut self) {
        *self = Capture::default();
    }
}

/// Overrides one float property on one object and remembers the game's value so it can be put back.
/// The capture belongs to (object, World): a new world (save load, new session) invalidates it even if an object
/// happens to be allocated at the same address.
pub struct FloatHold {
    class_name: &'static str,
    property: &'static str,
    capture: Capture<f32>,
}

impl FloatHold {
    pub const fn new(class_name: &'static str, property: &'static str) -> Self {
        FloatHold { class_name, property, capture: Capture { object: 0, world: 0, original: 0.0 } }
    }

    pub fn set(&mut self, ue: &UnrealEngine, obj: u64, value: f32) -> Result<()> {
        if !is_user_ptr(obj) {
            return Ok(());
        }
        let world = ue.world()?;
        if self.capture.is_stale(obj, world) {
            let original = ue.read::<f32>(obj, self.class_name, self.property)?;
            self.capture.capture(obj, world, original);
        }
        if ue.read::<f32>(obj, self.class_name, self.property)? != value {
            ue.write(obj, self.class_name, self.property, value)?;
        }
        Ok(())
    }

    /// Puts the original back if `current` is still the object we changed (an old pawn may be freed).
    pub fn restore(&mut self, ue: &UnrealEngine, current: u64) -> Result<()> {
        if self.capture.owns(current) && ue.world()? == self.capture.world {
            ue.write(self.capture.object, self.class_name, self.property, self.capture.original)?;
        }
        self.capture.release();
        Ok(())
    }

    /// Drops the capture (game exited). Touches no game memory.
    pub fn forget(&mut self) {
        self.capture.forget();
    }
}

/// Overrides one (bitfield-aware) bool property on one object and remembers the game's value (per object and
/// World, see [`FloatHold`]).
pub struct BoolHold {
    class_name: &'static str,
    property: &'static str,
    capture: Capture<bool>,
}

impl BoolHold {
    pub const fn new(class_name: &'static str, property: &'static str) -> Self {
        BoolHold { class_name, property, capture: Capture { object: 0, world: 0, original: false } }
    }

    pub fn set(&mut self, ue: &UnrealEngine, obj: u64, value: bool) -> Result<()> {
        if !is_user_ptr(obj) {
            return Ok(());
        }
        let world = ue.world()?;
        if self.capture.is_stale(obj, world) {
            let original = ue.read_bool(obj, self.class_name, self.property)?;
            self.capture.capture(obj, world, original);
        }
        // Write only on change: the byte is shared with other flags the game may be updating.
        if ue.read_bool(obj, self.class_name, self.property)? != value {
            ue.write_bool(obj, self.class_name, self.property, value)?;
        }
        Ok(())
    }

    pub fn restore(&mut self, ue: &UnrealEngine, current: u64) -> Result<()> {
        if self.capture.owns(current)
            && ue.world()? == self.capture.world
            && ue.read_bool(self.capture.object, self.class_name, self.property)? != self.capture.original
        {
            ue.write_bool(self.capture.object, self.class_name, self.property, self.capture.original)?;
        }
        self.capture.release();
        Ok(())
    }

    /// Drops the capture (game exited). Touches no game memory.
    pub fn forget(&mut self) {
        self.capture.forget();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capture_is_stale_for_new_object_or_new_world() {
        let mut c = Capture::<f32>::default();
        assert!(c.is_stale(0x1000, 0x2000));
        c.capture(0x1000, 0x2000, 5.0);
        assert!(!c.is_stale(0x1000, 0x2000));
        assert!(c.is_stale(0x1008, 0x2000), "other object");
        assert!(c.is_stale(0x1000, 0x3000), "same address in a new world");
    }

    #[test]
    fn capture_ownership_and_release() {
        let mut c = Capture::<bool>::default();
        assert!(!c.owns(0), "nothing captured: never owns, not even the null object");
        c.capture(0x1000, 0x2000, true);
        assert!(c.owns(0x1000));
        assert!(!c.owns(0x1008));
        c.release();
        assert!(!c.owns(0x1000));
        // Release keeps the world: the next set on the same object in the same world must re-capture anyway,
        // because the object no longer matches.
        assert!(c.is_stale(0x1000, 0x2000));
    }

    #[test]
    fn capture_forget_clears_everything() {
        let mut c = Capture::<f32>::default();
        c.capture(0x1000, 0x2000, 7.5);
        c.forget();
        assert_eq!(c, Capture::default());
    }

    #[test]
    fn holds_start_empty_and_forget_resets() {
        let mut f = FloatHold::new("HealthComponent", "MaxHealth");
        assert_eq!(f.capture, Capture::default());
        f.capture.capture(0x1000, 0x2000, 1.0);
        f.forget();
        assert_eq!(f.capture, Capture::default());

        let mut b = BoolHold::new("Actor", "bCanBeDamaged");
        assert_eq!(b.capture, Capture::default());
        b.capture.capture(0x1000, 0x2000, true);
        b.forget();
        assert_eq!(b.capture, Capture::default());
    }

    #[test]
    fn reset_clears_pawn_class_verdicts() {
        verdicts().insert(0xDEAD_0000, true);
        reset();
        assert!(!verdicts().contains_key(&0xDEAD_0000));
    }
}
