//! Global hotkey matching (port of `MainWindow.OnGlobalKey`), free of Win32 so it can be unit tested.

use std::collections::{HashMap, HashSet};

use g2_cheats::{Hotkey, HotkeyModifier};

const VK_HOME: i32 = 0x24;

/// One key event from the low-level hook, with the modifier state sampled when it arrived.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyEvent {
    pub vk: i32,
    pub extended: bool,
    pub down: bool,
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
}

/// What a key event asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HotkeyAction {
    None,
    /// Ctrl+Shift+Home: hotkeys switched on (`true`) or off.
    SetEnabled(bool),
    /// Activate this row (index into the layout's rows).
    Activate(usize),
}

pub struct HotkeyMatcher {
    hotkeys: HashMap<Hotkey, usize>,
    hotkey_vks: HashSet<i32>,
    held: HashSet<i32>,
    enabled: bool,
}

impl HotkeyMatcher {
    pub fn new(hotkeys: HashMap<Hotkey, usize>) -> Self {
        let hotkey_vks = hotkeys.keys().map(|h| h.virtual_key).collect();
        HotkeyMatcher { hotkeys, hotkey_vks, held: HashSet::new(), enabled: true }
    }

    #[cfg(test)]
    fn enabled(&self) -> bool {
        self.enabled
    }

    /// `typing_in_value_box`: our window is active and one of its number boxes has keyboard focus
    /// (typing a number there must not fire hotkeys).
    pub fn handle(&mut self, ev: KeyEvent, typing_in_value_box: bool) -> HotkeyAction {
        let key = Hotkey::normalize_numpad(ev.vk, ev.extended);
        if !ev.down {
            self.held.remove(&key);
            return HotkeyAction::None;
        }
        let repeat = !self.held.insert(key);

        if ev.vk == VK_HOME && ev.ctrl && ev.shift && !ev.alt {
            if repeat {
                return HotkeyAction::None;
            }
            self.enabled = !self.enabled;
            return HotkeyAction::SetEnabled(self.enabled);
        }

        if !self.enabled || repeat || !self.hotkey_vks.contains(&key) {
            return HotkeyAction::None;
        }
        if typing_in_value_box {
            return HotkeyAction::None;
        }

        let modifier = match (ev.ctrl, ev.alt) {
            (true, true) => return HotkeyAction::None,
            (true, false) => HotkeyModifier::Ctrl,
            (false, true) => HotkeyModifier::Alt,
            (false, false) => HotkeyModifier::None,
        };
        match self.hotkeys.get(&Hotkey { modifier, virtual_key: key }) {
            Some(&row) => HotkeyAction::Activate(row),
            None => HotkeyAction::None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NUM1: i32 = Hotkey::VK_NUMPAD0 + 1;
    const END: i32 = 0x23;

    fn matcher() -> HotkeyMatcher {
        let mut map = HashMap::new();
        map.insert(Hotkey::parse("Num 1").unwrap(), 0);
        map.insert(Hotkey::parse("Ctrl+Num 1").unwrap(), 1);
        map.insert(Hotkey::parse("Alt+Num 1").unwrap(), 2);
        map.insert(Hotkey::parse("Num 7").unwrap(), 3);
        HotkeyMatcher::new(map)
    }

    fn key(vk: i32, down: bool) -> KeyEvent {
        KeyEvent { vk, extended: false, down, ctrl: false, alt: false, shift: false }
    }

    #[test]
    fn plain_and_modified_hotkeys() {
        let mut m = matcher();
        assert_eq!(m.handle(key(NUM1, true), false), HotkeyAction::Activate(0));
        m.handle(key(NUM1, false), false);
        assert_eq!(m.handle(KeyEvent { ctrl: true, ..key(NUM1, true) }, false), HotkeyAction::Activate(1));
        m.handle(key(NUM1, false), false);
        assert_eq!(m.handle(KeyEvent { alt: true, ..key(NUM1, true) }, false), HotkeyAction::Activate(2));
        m.handle(key(NUM1, false), false);
        // Ctrl+Alt matches nothing; Shift is ignored.
        assert_eq!(m.handle(KeyEvent { ctrl: true, alt: true, ..key(NUM1, true) }, false), HotkeyAction::None);
        m.handle(key(NUM1, false), false);
        assert_eq!(m.handle(KeyEvent { shift: true, ..key(NUM1, true) }, false), HotkeyAction::Activate(0));
    }

    #[test]
    fn repeat_is_ignored_until_release() {
        let mut m = matcher();
        assert_eq!(m.handle(key(NUM1, true), false), HotkeyAction::Activate(0));
        assert_eq!(m.handle(key(NUM1, true), false), HotkeyAction::None);
        assert_eq!(m.handle(key(NUM1, true), false), HotkeyAction::None);
        m.handle(key(NUM1, false), false);
        assert_eq!(m.handle(key(NUM1, true), false), HotkeyAction::Activate(0));
    }

    #[test]
    fn numlock_off_navigation_keys_map_to_numpad() {
        let mut m = matcher();
        // NumLock off: numpad 1 arrives as End without the extended flag.
        assert_eq!(m.handle(key(END, true), false), HotkeyAction::Activate(0));
        // Down then up of the same physical key releases it.
        m.handle(key(END, false), false);
        // The real End key (extended) is not a hotkey.
        assert_eq!(m.handle(KeyEvent { extended: true, ..key(END, true) }, false), HotkeyAction::None);
    }

    #[test]
    fn ctrl_shift_home_toggles_hotkeys() {
        let mut m = matcher();
        let toggle = KeyEvent { vk: VK_HOME, extended: true, down: true, ctrl: true, alt: false, shift: true };
        assert_eq!(m.handle(toggle, false), HotkeyAction::SetEnabled(false));
        assert!(!m.enabled());
        assert_eq!(m.handle(toggle, false), HotkeyAction::None); // repeat
        m.handle(KeyEvent { down: false, ..toggle }, false);
        assert_eq!(m.handle(key(NUM1, true), false), HotkeyAction::None);
        m.handle(key(NUM1, false), false);
        assert_eq!(m.handle(toggle, false), HotkeyAction::SetEnabled(true));
        m.handle(KeyEvent { down: false, ..toggle }, false);
        // Ctrl+Alt+Shift+Home does not toggle.
        assert_eq!(m.handle(KeyEvent { alt: true, ..toggle }, false), HotkeyAction::None);
        assert!(m.enabled());
        assert_eq!(m.handle(key(NUM1, true), false), HotkeyAction::Activate(0));
    }

    #[test]
    fn ctrl_shift_numpad7_with_numlock_off_also_toggles() {
        // The C# compares the raw virtual key with VK_HOME, so numpad 7 with NumLock off (Home, not extended)
        // toggles too; and it never reaches the Num 7 hotkey.
        let mut m = matcher();
        let ev = KeyEvent { vk: VK_HOME, extended: false, down: true, ctrl: true, alt: false, shift: true };
        assert_eq!(m.handle(ev, false), HotkeyAction::SetEnabled(false));
    }

    #[test]
    fn typing_in_value_box_suppresses_hotkeys_but_not_toggle() {
        let mut m = matcher();
        assert_eq!(m.handle(key(NUM1, true), true), HotkeyAction::None);
        m.handle(key(NUM1, false), true);
        let toggle = KeyEvent { vk: VK_HOME, extended: true, down: true, ctrl: true, alt: false, shift: true };
        assert_eq!(m.handle(toggle, true), HotkeyAction::SetEnabled(false));
    }

    #[test]
    fn non_hotkeys_are_ignored() {
        let mut m = matcher();
        assert_eq!(m.handle(key(0x41, true), false), HotkeyAction::None); // 'A'
        assert_eq!(m.handle(key(Hotkey::VK_NUMPAD0 + 2, true), false), HotkeyAction::None);
    }
}
