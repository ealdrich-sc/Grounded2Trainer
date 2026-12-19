//! Shared, reversible overrides on the live game-mode settings object:
//! World.GameState (InGameGameState) .SurvivalModeManagerComponent .GameModeSettings (SurvivalGameModeSettings).
//!
//! That object (e.g. BP_RelaxedModeSettings_C, instanced per session from the chosen difficulty) is what the
//! game's native getters read every time they are asked, e.g.
//!   SurvivalModeManagerComponent::DoRecipesRequireIngredients -> GameModeSettings.bRecipesRequireIngredients
//!   SurvivalModeManagerComponent::ShouldAutoCompleteBuildings -> GameModeSettings.bAutoCompleteBuildings
//!   HealthComponent damage pipeline: damage *= instigator is a SurvivalPlayerController
//!        ? GameModeSettings.PlayerDamageMultiplier : GameModeSettings.EnemyDamageMultiplier (x NG+ scale)
//! The shipped Creative preset sets exactly these flags (bAutoCompleteBuildings=1, bRecipesRequireIngredients=0).
//!
//! Several cheats may touch the same field (one_hit_kills and damage_multiplier both scale PlayerDamageMultiplier),
//! so each cheat registers a factor/flag under its own id and this module writes the combined result, remembering the
//! game's own value so it can be put back once no cheat uses the field. All calls happen on the host worker thread
//! (the mutex only makes the static sound; it is never contended).

use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard};

use anyhow::Result;
use g2_memory::is_user_ptr;
use g2_unreal::UnrealEngine;

const SETTINGS_CLASS: &str = "SurvivalGameModeSettings";

/// The game accesses the bookkeeping needs. Implemented by [`UnrealEngine`]; unit tests use a fake, so the
/// factor/flag rules can be checked without a game.
pub(crate) trait SettingsBackend {
    fn world(&self) -> Result<u64>;
    fn read_object(&self, obj: u64, class_name: &str, property: &str) -> Result<u64>;
    fn is_a(&self, obj: u64, class_name: &str) -> bool;
    fn read_f32(&self, obj: u64, class_name: &str, property: &str) -> Result<f32>;
    /// Result of the write itself is ignored, as in C#.
    fn write_f32(&self, obj: u64, class_name: &str, property: &str, value: f32) -> Result<()>;
    fn read_bool(&self, obj: u64, class_name: &str, property: &str) -> Result<bool>;
    /// Result of the write itself is ignored, as in C#.
    fn write_bool(&self, obj: u64, class_name: &str, property: &str, value: bool) -> Result<()>;
}

impl SettingsBackend for UnrealEngine {
    fn world(&self) -> Result<u64> {
        UnrealEngine::world(self)
    }
    fn read_object(&self, obj: u64, class_name: &str, property: &str) -> Result<u64> {
        UnrealEngine::read_object(self, obj, class_name, property)
    }
    fn is_a(&self, obj: u64, class_name: &str) -> bool {
        UnrealEngine::is_a(self, obj, class_name)
    }
    fn read_f32(&self, obj: u64, class_name: &str, property: &str) -> Result<f32> {
        self.read::<f32>(obj, class_name, property)
    }
    fn write_f32(&self, obj: u64, class_name: &str, property: &str, value: f32) -> Result<()> {
        self.write(obj, class_name, property, value).map(|_| ())
    }
    fn read_bool(&self, obj: u64, class_name: &str, property: &str) -> Result<bool> {
        UnrealEngine::read_bool(self, obj, class_name, property)
    }
    fn write_bool(&self, obj: u64, class_name: &str, property: &str, value: bool) -> Result<()> {
        UnrealEngine::write_bool(self, obj, class_name, property, value).map(|_| ())
    }
}

/// Insertion-ordered owner map (C# `Dictionary<string, T>`: updating a key keeps its position).
type Owners<T> = Vec<(&'static str, T)>;

fn set_owner<T>(owners: &mut Owners<T>, owner: &'static str, value: Option<T>) {
    let pos = owners.iter().position(|(o, _)| *o == owner);
    match (value, pos) {
        (Some(v), Some(i)) => owners[i].1 = v,
        (Some(v), None) => owners.push((owner, v)),
        (None, Some(i)) => {
            owners.remove(i);
        }
        (None, None) => {}
    }
}

fn remove_owner<T>(owners: &mut Owners<T>, owner: &str) {
    owners.retain(|(o, _)| *o != owner);
}

#[derive(Default)]
struct FloatSlot {
    factors: Owners<f64>,
    captured: bool,
    original: f32,
    written: f32,
}

#[derive(Default)]
struct BoolSlot {
    owners: Owners<bool>,
    captured: bool,
    original: bool,
    written: bool,
}

/// All bookkeeping (the C# static fields). The module-level [`STATE`] holds the live instance.
pub(crate) struct State {
    floats: BTreeMap<&'static str, FloatSlot>,
    bools: BTreeMap<&'static str, BoolSlot>,
    /// Settings object and World the captured originals belong to (last non-zero values seen).
    settings: u64,
    settings_world: u64,
    /// World the cached class verdicts below were taken in.
    verdict_world: u64,
    last_game_state: u64,
    last_game_state_ok: bool,
    last_checked_settings: u64,
    last_settings_ok: bool,
}

static STATE: Mutex<State> = Mutex::new(State::new());

fn state() -> MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

/// Called from each user's `Cheat::reset` (game exited / before attach). Drops the owner's factors and flags; once
/// no owner is left, forgets every captured original and cached address. Doing the full clear only when the last
/// owner leaves keeps the host's "disable, reset" sequence on shutdown from losing originals another cheat still
/// needs to restore. Idempotent; touches no game memory.
pub(crate) fn reset(owner: &str) {
    state().reset(owner);
}

/// Errs when the reflected chain or the property is missing in this game version.
pub(crate) fn validate(u: &UnrealEngine, property: &str) -> Result<()> {
    u.offset("World", "GameState")?;
    u.offset("InGameGameState", "SurvivalModeManagerComponent")?;
    u.offset("SurvivalModeManagerComponent", "GameModeSettings")?;
    u.offset(SETTINGS_CLASS, property)?;
    Ok(())
}

/// Registers (`Some`) or removes (`None`) a multiplier on a float field, then writes the result.
pub(crate) fn set_factor(u: &UnrealEngine, property: &'static str, owner: &'static str, factor: Option<f64>) -> Result<()> {
    state().set_factor(u, property, owner, factor)
}

/// Registers (`Some`) or removes (`None`) a forced value on a bool field, then writes the result.
pub(crate) fn set_flag(u: &UnrealEngine, property: &'static str, owner: &'static str, value: Option<bool>) -> Result<()> {
    state().set_flag(u, property, owner, value)
}

impl State {
    pub(crate) const fn new() -> Self {
        State {
            floats: BTreeMap::new(),
            bools: BTreeMap::new(),
            settings: 0,
            settings_world: 0,
            verdict_world: 0,
            last_game_state: 0,
            last_game_state_ok: false,
            last_checked_settings: 0,
            last_settings_ok: false,
        }
    }

    pub(crate) fn reset(&mut self, owner: &str) {
        for s in self.floats.values_mut() {
            remove_owner(&mut s.factors, owner);
        }
        for s in self.bools.values_mut() {
            remove_owner(&mut s.owners, owner);
        }
        if self.floats.values().any(|s| !s.factors.is_empty()) || self.bools.values().any(|s| !s.owners.is_empty()) {
            return;
        }
        *self = State::new();
    }

    /// The live settings object, or 0 in menus / loading.
    fn resolve(&mut self, u: &dyn SettingsBackend, world: u64) -> Result<u64> {
        if !is_user_ptr(world) {
            return Ok(0);
        }
        if world != self.verdict_world {
            // New world: an address checked in the old one may now hold a different object.
            self.verdict_world = world;
            self.last_game_state = 0;
            self.last_checked_settings = 0;
            self.last_game_state_ok = false;
            self.last_settings_ok = false;
        }
        let game_state = u.read_object(world, "World", "GameState")?;
        if !is_user_ptr(game_state) {
            return Ok(0);
        }
        if game_state != self.last_game_state {
            self.last_game_state = game_state;
            self.last_game_state_ok = u.is_a(game_state, "InGameGameState");
        }
        if !self.last_game_state_ok {
            return Ok(0);
        }
        let manager = u.read_object(game_state, "InGameGameState", "SurvivalModeManagerComponent")?;
        if !is_user_ptr(manager) {
            return Ok(0);
        }
        let settings = u.read_object(manager, "SurvivalModeManagerComponent", "GameModeSettings")?;
        if !is_user_ptr(settings) {
            return Ok(0);
        }
        if settings != self.last_checked_settings {
            self.last_checked_settings = settings;
            self.last_settings_ok = u.is_a(settings, SETTINGS_CLASS);
        }
        Ok(if self.last_settings_ok { settings } else { 0 })
    }

    pub(crate) fn set_factor(
        &mut self,
        u: &dyn SettingsBackend,
        property: &'static str,
        owner: &'static str,
        factor: Option<f64>,
    ) -> Result<()> {
        set_owner(&mut self.floats.entry(property).or_default().factors, owner, factor);

        let settings = self.current(u)?;
        if settings == 0 {
            return Ok(());
        }
        let slot = self.floats.get_mut(property).expect("slot inserted above");

        let current = u.read_f32(settings, SETTINGS_CLASS, property)?;
        if !slot.captured {
            slot.original = current;
            slot.written = current;
            slot.captured = true;
        } else if current != slot.written {
            slot.original = current; // the game changed it since our last write
        }

        if slot.factors.is_empty() {
            if current != slot.original {
                u.write_f32(settings, SETTINGS_CLASS, property, slot.original)?;
            }
            slot.captured = false;
            return Ok(());
        }

        let product: f64 = slot.factors.iter().map(|(_, v)| *v).product();
        let desired = (slot.original as f64 * product) as f32;
        if current != desired {
            u.write_f32(settings, SETTINGS_CLASS, property, desired)?;
        }
        slot.written = desired;
        Ok(())
    }

    pub(crate) fn set_flag(
        &mut self,
        u: &dyn SettingsBackend,
        property: &'static str,
        owner: &'static str,
        value: Option<bool>,
    ) -> Result<()> {
        set_owner(&mut self.bools.entry(property).or_default().owners, owner, value);

        let settings = self.current(u)?;
        if settings == 0 {
            return Ok(());
        }
        let slot = self.bools.get_mut(property).expect("slot inserted above");

        let current = u.read_bool(settings, SETTINGS_CLASS, property)?;
        if !slot.captured {
            slot.original = current;
            slot.written = current;
            slot.captured = true;
        } else if current != slot.written {
            slot.original = current;
        }

        let Some(&(_, desired)) = slot.owners.first() else {
            if current != slot.original {
                u.write_bool(settings, SETTINGS_CLASS, property, slot.original)?;
            }
            slot.captured = false;
            return Ok(());
        };
        if current != desired {
            u.write_bool(settings, SETTINGS_CLASS, property, desired)?;
        }
        slot.written = desired;
        Ok(())
    }

    /// Resolves the settings object and forgets captured originals when it changed (new session / mode).
    /// A momentary 0 (loading, menus) changes nothing: originals are dropped only when a non-zero settings object
    /// differs from the last non-zero one, or the World changed (a new session's object may reuse the old address).
    fn current(&mut self, u: &dyn SettingsBackend) -> Result<u64> {
        let world = u.world()?;
        let settings = self.resolve(u, world)?;
        if settings == 0 {
            return Ok(0);
        }
        if settings != self.settings || world != self.settings_world {
            self.settings = settings;
            self.settings_world = world;
            for s in self.floats.values_mut() {
                s.captured = false;
            }
            for s in self.bools.values_mut() {
                s.captured = false;
            }
        }
        Ok(settings)
    }
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};
    use std::collections::HashMap;

    use super::*;

    const WORLD: u64 = 0x1_0000;
    const GAME_STATE: u64 = 0x2_0000;
    const MANAGER: u64 = 0x3_0000;
    const SETTINGS: u64 = 0x4_0000;
    const PDM: &str = "PlayerDamageMultiplier";
    const RECIPES: &str = "bRecipesRequireIngredients";

    /// A world -> game state -> manager -> settings chain with float and bool fields on the settings object.
    struct Fake {
        world: Cell<u64>,
        settings: Cell<u64>,
        floats: RefCell<HashMap<(u64, String), f32>>,
        bools: RefCell<HashMap<(u64, String), bool>>,
        writes: Cell<usize>,
        is_a_calls: Cell<usize>,
    }

    impl Fake {
        fn new() -> Self {
            let f = Fake {
                world: Cell::new(WORLD),
                settings: Cell::new(SETTINGS),
                floats: RefCell::default(),
                bools: RefCell::default(),
                writes: Cell::new(0),
                is_a_calls: Cell::new(0),
            };
            f.set_f(SETTINGS, PDM, 1.25);
            f.set_b(SETTINGS, RECIPES, true);
            f
        }
        fn f(&self, obj: u64, p: &str) -> f32 {
            self.floats.borrow().get(&(obj, p.to_string())).copied().unwrap_or(0.0)
        }
        fn set_f(&self, obj: u64, p: &str, v: f32) {
            self.floats.borrow_mut().insert((obj, p.to_string()), v);
        }
        fn b(&self, obj: u64, p: &str) -> bool {
            self.bools.borrow().get(&(obj, p.to_string())).copied().unwrap_or(false)
        }
        fn set_b(&self, obj: u64, p: &str, v: bool) {
            self.bools.borrow_mut().insert((obj, p.to_string()), v);
        }
    }

    impl SettingsBackend for Fake {
        fn world(&self) -> Result<u64> {
            Ok(self.world.get())
        }
        fn read_object(&self, obj: u64, _class: &str, property: &str) -> Result<u64> {
            Ok(match (obj, property) {
                (o, "GameState") if o == self.world.get() && o != 0 => GAME_STATE,
                (GAME_STATE, "SurvivalModeManagerComponent") => MANAGER,
                (MANAGER, "GameModeSettings") => self.settings.get(),
                _ => 0,
            })
        }
        fn is_a(&self, _obj: u64, _class: &str) -> bool {
            self.is_a_calls.set(self.is_a_calls.get() + 1);
            true
        }
        fn read_f32(&self, obj: u64, _class: &str, property: &str) -> Result<f32> {
            Ok(self.f(obj, property))
        }
        fn write_f32(&self, obj: u64, _class: &str, property: &str, value: f32) -> Result<()> {
            self.writes.set(self.writes.get() + 1);
            self.set_f(obj, property, value);
            Ok(())
        }
        fn read_bool(&self, obj: u64, _class: &str, property: &str) -> Result<bool> {
            Ok(self.b(obj, property))
        }
        fn write_bool(&self, obj: u64, _class: &str, property: &str, value: bool) -> Result<()> {
            self.writes.set(self.writes.get() + 1);
            self.set_b(obj, property, value);
            Ok(())
        }
    }

    #[test]
    fn factors_multiply_and_original_returns_when_last_owner_leaves() {
        let g = Fake::new();
        let mut s = State::new();
        s.set_factor(&g, PDM, "one_hit_kills", Some(100_000.0)).unwrap();
        assert_eq!(g.f(SETTINGS, PDM), (1.25f64 * 100_000.0) as f32);
        s.set_factor(&g, PDM, "damage_multiplier", Some(2.0)).unwrap();
        assert_eq!(g.f(SETTINGS, PDM), (1.25f64 * 100_000.0 * 2.0) as f32);
        // Repeated ticks with the same value do not rewrite.
        let writes = g.writes.get();
        s.set_factor(&g, PDM, "damage_multiplier", Some(2.0)).unwrap();
        assert_eq!(g.writes.get(), writes);

        s.set_factor(&g, PDM, "one_hit_kills", None).unwrap();
        assert_eq!(g.f(SETTINGS, PDM), 2.5);
        s.set_factor(&g, PDM, "damage_multiplier", None).unwrap();
        assert_eq!(g.f(SETTINGS, PDM), 1.25);
    }

    #[test]
    fn game_change_since_last_write_becomes_new_original() {
        let g = Fake::new();
        let mut s = State::new();
        s.set_factor(&g, PDM, "damage_multiplier", Some(2.0)).unwrap();
        assert_eq!(g.f(SETTINGS, PDM), 2.5);
        g.set_f(SETTINGS, PDM, 1.0); // e.g. the player changed difficulty settings
        s.set_factor(&g, PDM, "damage_multiplier", Some(2.0)).unwrap();
        assert_eq!(g.f(SETTINGS, PDM), 2.0);
        s.set_factor(&g, PDM, "damage_multiplier", None).unwrap();
        assert_eq!(g.f(SETTINGS, PDM), 1.0);
    }

    #[test]
    fn menus_change_nothing_and_registration_is_kept() {
        let g = Fake::new();
        let mut s = State::new();
        g.world.set(0);
        s.set_factor(&g, PDM, "damage_multiplier", Some(2.0)).unwrap();
        assert_eq!(g.f(SETTINGS, PDM), 1.25);
        g.world.set(WORLD);
        s.set_factor(&g, PDM, "damage_multiplier", Some(2.0)).unwrap();
        assert_eq!(g.f(SETTINGS, PDM), 2.5);
        // Momentary 0 settings (loading) keeps the captured original.
        g.settings.set(0);
        s.set_factor(&g, PDM, "damage_multiplier", Some(2.0)).unwrap();
        g.settings.set(SETTINGS);
        s.set_factor(&g, PDM, "damage_multiplier", None).unwrap();
        assert_eq!(g.f(SETTINGS, PDM), 1.25);
    }

    #[test]
    fn new_settings_object_or_world_drops_originals() {
        let g = Fake::new();
        let mut s = State::new();
        s.set_factor(&g, PDM, "damage_multiplier", Some(2.0)).unwrap();
        assert_eq!(g.f(SETTINGS, PDM), 2.5);

        // New session, new settings object: its value is captured fresh, the old object is left alone.
        let other = 0x5_0000;
        g.set_f(other, PDM, 1.0);
        g.settings.set(other);
        s.set_factor(&g, PDM, "damage_multiplier", Some(2.0)).unwrap();
        assert_eq!(g.f(other, PDM), 2.0);

        // New World reusing the same settings address with the game's fresh value equal to our last write:
        // without the world check this would be mistaken for our own write and multiplied again from 1.0.
        g.world.set(0x6_0000);
        g.set_f(other, PDM, 2.0);
        s.set_factor(&g, PDM, "damage_multiplier", Some(2.0)).unwrap();
        assert_eq!(g.f(other, PDM), 4.0);
        s.set_factor(&g, PDM, "damage_multiplier", None).unwrap();
        assert_eq!(g.f(other, PDM), 2.0);
    }

    #[test]
    fn class_verdicts_are_cached_per_world() {
        let g = Fake::new();
        let mut s = State::new();
        s.set_factor(&g, PDM, "a", Some(2.0)).unwrap();
        assert_eq!(g.is_a_calls.get(), 2);
        s.set_factor(&g, PDM, "a", Some(2.0)).unwrap();
        assert_eq!(g.is_a_calls.get(), 2);
        g.world.set(0x6_0000);
        s.set_factor(&g, PDM, "a", Some(2.0)).unwrap();
        assert_eq!(g.is_a_calls.get(), 4);
    }

    #[test]
    fn flags_force_and_restore() {
        let g = Fake::new();
        let mut s = State::new();
        s.set_flag(&g, RECIPES, "no_crafting_requirements", Some(false)).unwrap();
        assert!(!g.b(SETTINGS, RECIPES));
        s.set_flag(&g, RECIPES, "no_crafting_requirements", Some(false)).unwrap();
        assert!(!g.b(SETTINGS, RECIPES));
        s.set_flag(&g, RECIPES, "no_crafting_requirements", None).unwrap();
        assert!(g.b(SETTINGS, RECIPES));
    }

    #[test]
    fn first_registered_flag_owner_wins() {
        let g = Fake::new();
        let mut s = State::new();
        s.set_flag(&g, RECIPES, "a", Some(false)).unwrap();
        s.set_flag(&g, RECIPES, "b", Some(true)).unwrap();
        assert!(!g.b(SETTINGS, RECIPES));
        s.set_flag(&g, RECIPES, "a", Some(true)).unwrap(); // update keeps position
        s.set_flag(&g, RECIPES, "b", Some(false)).unwrap();
        assert!(g.b(SETTINGS, RECIPES));
    }

    #[test]
    fn reset_clears_everything_only_when_no_owner_is_left() {
        let g = Fake::new();
        let mut s = State::new();
        s.set_factor(&g, PDM, "one_hit_kills", Some(10.0)).unwrap();
        s.set_factor(&g, PDM, "damage_multiplier", Some(2.0)).unwrap();
        assert_eq!(g.f(SETTINGS, PDM), 25.0);

        // Host shutdown: one cheat is reset while another still has to restore the field.
        s.reset("one_hit_kills");
        assert!(s.floats[PDM].captured);
        s.set_factor(&g, PDM, "damage_multiplier", None).unwrap();
        assert_eq!(g.f(SETTINGS, PDM), 1.25);

        s.reset("damage_multiplier");
        assert!(s.floats.is_empty() && s.bools.is_empty());
        assert_eq!((s.settings, s.settings_world, s.verdict_world, s.last_game_state), (0, 0, 0, 0));
        s.reset("damage_multiplier"); // idempotent
        assert!(s.floats.is_empty());
    }

    #[test]
    fn reset_with_owner_left_keeps_cached_addresses() {
        let g = Fake::new();
        let mut s = State::new();
        s.set_flag(&g, RECIPES, "no_crafting_requirements", Some(false)).unwrap();
        s.reset("one_hit_kills");
        assert_eq!(s.settings, SETTINGS);
        assert!(s.bools[RECIPES].captured);
    }
}
