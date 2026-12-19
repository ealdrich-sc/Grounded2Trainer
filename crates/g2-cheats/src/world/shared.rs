//! Helpers shared by the world/movement cheats (port of WorldShared.cs): [`Vec3`], [`FloatOverride`],
//! the movement / world-settings lookups, the day clock and the player location slots.

use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard};

use anyhow::{anyhow, bail, Result};
use g2_memory::{is_user_ptr, MemoryExt, Pod};
use g2_unreal::UnrealEngine;
use iced_x86::{Decoder, DecoderOptions, Mnemonic, OpKind, Register};

use crate::CheatContext;

/// Locks a shared-state mutex; a panic elsewhere must not make the state unusable.
fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// UE5 FVector (three doubles).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Vec3 {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

#[cfg(test)]
impl Vec3 {
    pub const fn new(x: f64, y: f64, z: f64) -> Self {
        Vec3 { x, y, z }
    }
}

impl Pod for Vec3 {
    const SIZE: usize = 24;
    fn from_bytes(bytes: &[u8]) -> Self {
        Vec3 {
            x: f64::from_bytes(&bytes[0..8]),
            y: f64::from_bytes(&bytes[8..16]),
            z: f64::from_bytes(&bytes[16..24]),
        }
    }
    fn to_bytes(&self, out: &mut [u8]) {
        self.x.to_bytes(&mut out[0..8]);
        self.y.to_bytes(&mut out[8..16]);
        self.z.to_bytes(&mut out[16..24]);
    }
}

/// Holds one float property at "original transformed by the option's value" and can put the original back.
/// The original is re-captured when the object changes (respawn, level load) or the game itself writes a new value.
pub struct FloatOverride {
    class_name: &'static str,
    property: &'static str,
    obj: u64,
    original: f32,
    written: f32,
}

impl FloatOverride {
    pub const fn new(class_name: &'static str, property: &'static str) -> Self {
        FloatOverride { class_name, property, obj: 0, original: 0.0, written: 0.0 }
    }

    pub fn apply(&mut self, u: &UnrealEngine, obj: u64, compute: impl FnOnce(f32) -> f32) -> Result<()> {
        if !is_user_ptr(obj) {
            return Ok(());
        }
        let current: f32 = u.read(obj, self.class_name, self.property)?;
        if obj != self.obj || current != self.written {
            self.obj = obj;
            self.original = current;
        }
        let want = compute(self.original);
        if current != want {
            u.write(obj, self.class_name, self.property, want)?;
        }
        self.written = want;
        Ok(())
    }

    /// Restores the original on `current_obj` if it is still the object we changed.
    pub fn restore(&mut self, u: &UnrealEngine, current_obj: u64) -> Result<()> {
        let obj = std::mem::take(&mut self.obj);
        if obj != 0 && current_obj == obj && u.read::<f32>(obj, self.class_name, self.property)? == self.written {
            u.write(obj, self.class_name, self.property, self.original)?;
        }
        Ok(())
    }

    /// Drops the captured object and original (game exited). Touches no game memory.
    pub fn forget(&mut self) {
        self.obj = 0;
        self.original = 0.0;
        self.written = 0.0;
    }
}

// ------------------------------------------------------------------------------------------------ WorldChain

/// The pawn's CharacterMovementComponent, or 0 when the pawn is not a Character (spectator, vehicle, cutscene pawn).
pub fn movement(u: &UnrealEngine, pawn: u64) -> Result<u64> {
    if !is_user_ptr(pawn) || !u.is_a(pawn, "Character") {
        return Ok(0);
    }
    let cmc = u.read_object(pawn, "Character", "CharacterMovement")?;
    Ok(if is_user_ptr(cmc) && u.is_a(cmc, "CharacterMovementComponent") { cmc } else { 0 })
}

pub fn world_settings(u: &UnrealEngine) -> Result<u64> {
    let level = u.read_object(u.world()?, "World", "PersistentLevel")?;
    u.read_object(level, "Level", "WorldSettings")
}

// ------------------------------------------------------------------------------------------------ DayClock

/// Day/night clock shared by freeze_daytime and time_pass_speed: both drive CalendarComponent.TimeMultiplier
/// (CalendarComponent::TickComponent does CurrentTime += dt * GameToRealTimeRatio * TimeMultiplier * mode factor).
/// Freeze wins over speed; the game's own value comes back when both are off.
pub mod day_clock {
    use super::*;

    struct State {
        frozen: bool,
        speed: Option<f64>,
        multiplier: FloatOverride,
        state_checked: u64,
        state_ok: bool,
    }

    static STATE: Mutex<State> = Mutex::new(State {
        frozen: false,
        speed: None,
        multiplier: FloatOverride::new("CalendarComponent", "TimeMultiplier"),
        state_checked: 0,
        state_ok: false,
    });

    pub fn set_frozen(frozen: bool) {
        lock(&STATE).frozen = frozen;
    }

    pub fn set_speed(speed: Option<f64>) {
        lock(&STATE).speed = speed;
    }

    /// Called from each clock cheat's `reset` (game exited / before attach): drops that cheat's request and, once
    /// neither is left, forgets the captured original and cached address. Clearing only when the last user leaves keeps
    /// the host's per-cheat "disable, reset" sequence on shutdown from losing the original the other cheat still restores.
    /// Idempotent; touches no game memory.
    pub fn reset(freeze: bool) {
        let mut s = lock(&STATE);
        if freeze {
            s.frozen = false;
        } else {
            s.speed = None;
        }
        if s.frozen || s.speed.is_some() {
            return;
        }
        s.multiplier.forget();
        s.state_checked = 0;
        s.state_ok = false;
    }

    pub fn resolve(u: &UnrealEngine) -> Result<()> {
        u.offset("World", "GameState")?;
        u.offset("SurvivalGameState", "CalendarComponent")?;
        u.offset("CalendarComponent", "TimeMultiplier")?;
        Ok(())
    }

    fn calendar(s: &mut State, u: &UnrealEngine) -> Result<u64> {
        let gs = u.read_object(u.world()?, "World", "GameState")?;
        if gs == 0 {
            return Ok(0);
        }
        if gs != s.state_checked {
            s.state_checked = gs;
            s.state_ok = u.is_a(gs, "SurvivalGameState");
        }
        if s.state_ok {
            u.read_object(gs, "SurvivalGameState", "CalendarComponent")
        } else {
            Ok(0)
        }
    }

    pub fn sync(u: &UnrealEngine) -> Result<()> {
        let mut guard = lock(&STATE);
        let s = &mut *guard;
        let calendar = calendar(s, u)?;
        if !s.frozen && s.speed.is_none() {
            return s.multiplier.restore(u, calendar);
        }
        // Speed is always set here unless frozen (checked above).
        let (frozen, speed) = (s.frozen, s.speed.unwrap_or_default());
        s.multiplier.apply(u, calendar, |original| if frozen { 0.0 } else { (original as f64 * speed) as f32 })
    }

    #[cfg(test)]
    pub(crate) fn snapshot() -> (bool, Option<f64>) {
        let s = lock(&STATE);
        (s.frozen, s.speed)
    }
}

// ------------------------------------------------------------------------------------------------ PlayerLocation

/// Lift added on arrival so the movement component sees no floor, starts falling and refreshes
/// the mesh/camera/physics transforms instead of leaving them at the old spot until the player moves.
const ARRIVAL_LIFT: f64 = 20.0;
/// Largest distance (cm) accepted between RelativeLocation and the ComponentToWorld translation of the unattached root.
const MATCH_TOLERANCE: f64 = 1.0;

/// Slot number from the option's value: rounded (half to even, like C# Math.Round) and clamped to 1..=9.
/// NaN passes through the clamp and converts to 0, matching .NET's saturating (int) cast.
pub fn slot(value: f64) -> i32 {
    value.round_ties_even().clamp(1.0, 9.0) as i32
}

/// True when the ComponentToWorld translation and RelativeLocation hold the same point (within tolerance).
pub fn locations_match(world: Vec3, relative: Vec3) -> bool {
    let (dx, dy, dz) = (world.x - relative.x, world.y - relative.y, world.z - relative.z);
    let distance = (dx * dx + dy * dy + dz * dz).sqrt();
    distance.is_finite() && distance <= MATCH_TOLERANCE
}

/// Iced's `Register::is_xmm` (XMM0..=XMM31 are contiguous), which needs the heavier `instr_info` feature.
fn is_xmm(r: Register) -> bool {
    (Register::XMM0 as u32..=Register::XMM31 as u32).contains(&(r as u32))
}

/// Scans the start of SceneComponent.K2_GetComponentLocation (code at `ip`) for the first 16-byte load
/// from the component (this = rcx) past RelativeLocation: that is ComponentToWorld.Translation.X/Y.
pub fn find_world_translation(code: &[u8], ip: u64, relative: i32) -> Option<i32> {
    let mut decoder = Decoder::with_ip(64, code, ip, DecoderOptions::NONE);
    for _ in 0..24 {
        let ins = decoder.decode();
        if ins.mnemonic() == Mnemonic::Ret || ins.is_invalid() {
            break;
        }
        // First 16-byte load from the component (this = rcx) is ComponentToWorld.Translation.X/Y.
        if ins.op1_kind() == OpKind::Memory
            && ins.memory_base() == Register::RCX
            && is_xmm(ins.op0_register())
            && ins.memory_displacement64() as i32 > relative
        {
            return Some(ins.memory_displacement64() as i32);
        }
    }
    None
}

/// Player position for save_location / teleport / undo_teleport. Slots live in trainer memory only.
/// Position = the root (capsule) component: RelativeLocation (the root has no parent, so it is the world
/// location) plus the unreflected ComponentToWorld translation, whose offset is read from the code of
/// SceneComponent.K2_GetComponentLocation at runtime. Both must be written or the next movement update
/// (which starts from ComponentToWorld) puts the player back.
pub struct PlayerLocation {
    slots: BTreeMap<i32, Vec3>,
    undo_point: Option<Vec3>,
    world_translation: i32,
}

static LOCATION: Mutex<PlayerLocation> = Mutex::new(PlayerLocation::new());

impl PlayerLocation {
    pub const fn new() -> Self {
        PlayerLocation { slots: BTreeMap::new(), undo_point: None, world_translation: -1 }
    }

    /// The state shared by save_location, teleport and undo_teleport.
    pub fn shared() -> MutexGuard<'static, PlayerLocation> {
        lock(&LOCATION)
    }

    /// Forgets the derived ComponentToWorld offset (game exited); slots are positions, not addresses, and are kept.
    /// Called by every location cheat; idempotent, touches no game memory.
    pub fn reset(&mut self) {
        self.world_translation = -1;
    }

    pub fn resolve(&mut self, ctx: &CheatContext) -> Result<()> {
        let u = &ctx.unreal;
        u.offset("Actor", "RootComponent")?;
        u.offset("SceneComponent", "AttachParent")?;
        let relative = u.offset("SceneComponent", "RelativeLocation")? as i32;
        u.offset("Character", "CharacterMovement")?;
        u.offset("MovementComponent", "Velocity")?;
        if self.world_translation > 0 {
            return Ok(());
        }

        let scene = u.find_struct("SceneComponent");
        let native = u
            .get_functions(scene)
            .into_iter()
            .find(|f| f.name == "K2_GetComponentLocation")
            .map_or(0, |f| f.native);
        if native == 0 {
            bail!("SceneComponent.K2_GetComponentLocation code not found.");
        }
        let code = ctx
            .process
            .read_bytes(native, 96)
            .ok_or_else(|| anyhow!("Cannot read K2_GetComponentLocation code."))?;
        match find_world_translation(&code, native, relative) {
            Some(off) => {
                self.world_translation = off;
                Ok(())
            }
            None => bail!("ComponentToWorld offset not recognised in K2_GetComponentLocation."),
        }
    }

    /// The local player's root component and pawn, or a readable error.
    fn root(u: &UnrealEngine) -> Result<(u64, u64)> {
        let pawn = u.local_pawn()?;
        if pawn == 0 {
            bail!("No player in the world.");
        }
        let root = u.read_object(pawn, "Actor", "RootComponent")?;
        if root == 0 {
            bail!("Player has no root component.");
        }
        if u.read_object(root, "SceneComponent", "AttachParent")? != 0 {
            bail!("Player is attached to something (mounted/seated); detach first.");
        }
        Ok((root, pawn))
    }

    /// Reads the ComponentToWorld translation and checks it against RelativeLocation: the root has no attach parent,
    /// so both must hold the same point. A mismatch means the derived offset is wrong (rotation, scale, another field).
    fn verified_world_translation(&self, u: &UnrealEngine, root: u64) -> Result<Vec3> {
        if self.world_translation <= 0 {
            bail!("ComponentToWorld offset not resolved.");
        }
        let world = u
            .memory()
            .try_read_value::<Vec3>(root.wrapping_add(self.world_translation as u64))
            .ok_or_else(|| anyhow!("Cannot read the player's world location."))?;
        let relative: Vec3 = u.read(root, "SceneComponent", "RelativeLocation")?;
        if !locations_match(world, relative) {
            bail!("Player world location does not match RelativeLocation (ComponentToWorld offset not recognised); nothing was written.");
        }
        Ok(world)
    }

    pub fn get(&self, u: &UnrealEngine) -> Result<Vec3> {
        let (root, _) = Self::root(u)?;
        self.verified_world_translation(u, root)
    }

    pub fn set(&self, u: &UnrealEngine, target: Vec3) -> Result<()> {
        let (root, pawn) = Self::root(u)?;
        self.verified_world_translation(u, root)?;
        let v = Vec3 { z: target.z + ARRIVAL_LIFT, ..target };
        u.write(root, "SceneComponent", "RelativeLocation", v)?;
        u.memory().write(root.wrapping_add(self.world_translation as u64), v);
        let cmc = movement(u, pawn)?;
        if cmc != 0 {
            u.write(cmc, "MovementComponent", "Velocity", Vec3::default())?; // no carried fall speed
        }
        Ok(())
    }

    /// save_location: stores `position` in slot `slot`.
    pub fn save(&mut self, slot: i32, position: Vec3) {
        self.slots.insert(slot, position);
    }

    /// teleport's slot lookup, or the C# message when the slot was never saved.
    pub fn slot_target(&self, slot: i32) -> Result<Vec3> {
        self.slots
            .get(&slot)
            .copied()
            .ok_or_else(|| anyhow!("Location slot {slot} is empty; use Save Location first."))
    }

    /// undo_teleport's target, or the C# message when nothing was teleported yet.
    pub fn undo_target(&self) -> Result<Vec3> {
        self.undo_point.ok_or_else(|| anyhow!("Nothing to undo yet."))
    }

    pub fn set_undo_point(&mut self, point: Vec3) {
        self.undo_point = Some(point);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slot_rounds_and_clamps() {
        assert_eq!(slot(1.0), 1);
        assert_eq!(slot(4.4), 4);
        assert_eq!(slot(4.6), 5);
        assert_eq!(slot(2.5), 2); // banker's rounding like C# Math.Round
        assert_eq!(slot(3.5), 4);
        assert_eq!(slot(0.0), 1);
        assert_eq!(slot(-7.0), 1);
        assert_eq!(slot(9.4), 9);
        assert_eq!(slot(1e12), 9);
        assert_eq!(slot(f64::INFINITY), 9);
        assert_eq!(slot(f64::NAN), 0);
    }

    #[test]
    fn slots_and_undo() {
        let mut p = PlayerLocation::new();
        assert_eq!(p.slot_target(3).unwrap_err().to_string(), "Location slot 3 is empty; use Save Location first.");
        assert_eq!(p.undo_target().unwrap_err().to_string(), "Nothing to undo yet.");
        p.save(3, Vec3::new(1.0, 2.0, 3.0));
        p.save(3, Vec3::new(4.0, 5.0, 6.0));
        assert_eq!(p.slot_target(3).unwrap(), Vec3::new(4.0, 5.0, 6.0));
        assert!(p.slot_target(4).is_err());
        p.set_undo_point(Vec3::new(7.0, 8.0, 9.0));
        assert_eq!(p.undo_target().unwrap(), Vec3::new(7.0, 8.0, 9.0));
    }

    #[test]
    fn reset_keeps_slots_and_undo() {
        let mut p = PlayerLocation::new();
        p.world_translation = 0x1E0;
        p.save(1, Vec3::new(1.0, 1.0, 1.0));
        p.set_undo_point(Vec3::new(2.0, 2.0, 2.0));
        p.reset();
        assert_eq!(p.world_translation, -1);
        assert!(p.slot_target(1).is_ok());
        assert!(p.undo_target().is_ok());
    }

    #[test]
    fn locations_match_tolerance() {
        let a = Vec3::new(100.0, 200.0, 300.0);
        assert!(locations_match(a, a));
        assert!(locations_match(a, Vec3::new(100.5, 200.5, 300.5)));
        assert!(!locations_match(a, Vec3::new(101.0, 201.0, 300.0)));
        assert!(!locations_match(a, Vec3::new(f64::NAN, 200.0, 300.0)));
        assert!(!locations_match(Vec3::new(f64::INFINITY, 0.0, 0.0), Vec3::default()));
    }

    #[test]
    fn vec3_pod_roundtrip() {
        let v = Vec3::new(1.5, -2.25, 1e10);
        let mut b = [0u8; 24];
        v.to_bytes(&mut b);
        assert_eq!(&b[0..8], &1.5f64.to_le_bytes());
        assert_eq!(Vec3::from_bytes(&b), v);
    }

    #[test]
    fn finds_component_to_world_load() {
        // mov rax,[rdx+20h]; movups xmm0,[rcx+1E0h]; movsd xmm1,[rcx+1F0h]; ret
        let code = [
            0x48, 0x8B, 0x42, 0x20, //
            0x0F, 0x10, 0x81, 0xE0, 0x01, 0x00, 0x00, //
            0xF2, 0x0F, 0x10, 0x89, 0xF0, 0x01, 0x00, 0x00, //
            0xC3,
        ];
        assert_eq!(find_world_translation(&code, 0x1_4000_0000, 0x128), Some(0x1E0));
        // A load at or below RelativeLocation does not count.
        assert_eq!(find_world_translation(&code, 0x1_4000_0000, 0x1F0), None);
    }

    #[test]
    fn xmm_range() {
        assert!(is_xmm(Register::XMM0) && is_xmm(Register::XMM15) && is_xmm(Register::XMM31));
        assert!(!is_xmm(Register::YMM0) && !is_xmm(Register::RAX) && !is_xmm(Register::None));
    }

    #[test]
    fn stops_at_ret_and_ignores_other_bases() {
        // movups xmm0,[rdx+1E0h]; ret; movups xmm0,[rcx+1E0h]
        let code = [0x0F, 0x10, 0x82, 0xE0, 0x01, 0x00, 0x00, 0xC3, 0x0F, 0x10, 0x81, 0xE0, 0x01, 0x00, 0x00];
        assert_eq!(find_world_translation(&code, 0x1000, 0x100), None);
        assert_eq!(find_world_translation(&[], 0x1000, 0x100), None);
    }

    #[test]
    fn day_clock_reset_drops_only_own_request() {
        // The only test touching the day clock statics.
        day_clock::set_frozen(true);
        day_clock::set_speed(Some(2.0));
        day_clock::reset(true);
        assert_eq!(day_clock::snapshot(), (false, Some(2.0)));
        day_clock::set_frozen(true);
        day_clock::reset(false);
        assert_eq!(day_clock::snapshot(), (true, None));
        day_clock::reset(true);
        assert_eq!(day_clock::snapshot(), (false, None));
    }

    #[test]
    fn float_override_forget() {
        let mut f = FloatOverride::new("A", "B");
        f.obj = 5;
        f.original = 1.0;
        f.written = 2.0;
        f.forget();
        assert_eq!((f.obj, f.original, f.written), (0, 0.0, 0.0));
    }
}
