//! Port of tests/G2.Tests/HotkeyTests.cs.

use std::collections::HashMap;

use g2_cheats::{Hotkey, HotkeyModifier, CATALOG};

#[test]
fn parses_catalog_style_strings() {
    let cases = [
        ("Num 1", HotkeyModifier::None, 0x61),
        ("Num 0", HotkeyModifier::None, 0x60),
        ("Num .", HotkeyModifier::None, 0x6E),
        ("Num +", HotkeyModifier::None, 0x6B),
        ("Ctrl+Num 9", HotkeyModifier::Ctrl, 0x69),
        ("Ctrl+Num .", HotkeyModifier::Ctrl, 0x6E),
        ("Alt+Num /", HotkeyModifier::Alt, 0x6F),
        ("Alt+Num *", HotkeyModifier::Alt, 0x6A),
        ("Alt+Num -", HotkeyModifier::Alt, 0x6D),
        ("Alt+Num +", HotkeyModifier::Alt, 0x6B),
    ];
    for (text, modifier, vk) in cases {
        let hotkey = Hotkey::parse(text).unwrap();
        assert_eq!(modifier, hotkey.modifier, "{text}");
        assert_eq!(vk, hotkey.virtual_key, "{text}");
        assert_eq!(text, hotkey.to_string());
    }
}

#[test]
fn parsing_is_case_insensitive_and_trims() {
    assert_eq!(Hotkey::parse("ctrl+num 1").unwrap(), Hotkey::parse("Ctrl+Num 1").unwrap());
    assert_eq!(Hotkey::parse("  ALT+NUM  /  ").unwrap().to_string(), "Alt+Num /");
}

#[test]
fn rejects_unsupported_strings() {
    for text in ["", "1", "Num", "Num 12", "Num A", "Shift+Num 1", "Ctrl+Alt+Num 1", "F1"] {
        assert!(Hotkey::try_parse(text).is_none(), "{text:?}");
        let err = Hotkey::parse(text).unwrap_err();
        assert_eq!(format!("Unsupported hotkey '{text}'."), err.to_string());
    }
}

#[test]
fn every_catalog_hotkey_parses() {
    for def in CATALOG.iter() {
        assert!(Hotkey::try_parse(def.hotkey).is_some(), "{}: '{}' does not parse", def.id, def.hotkey);
    }
}

#[test]
fn no_two_catalog_entries_share_a_hotkey() {
    let mut groups: HashMap<Hotkey, Vec<&str>> = HashMap::new();
    for def in CATALOG.iter() {
        groups.entry(Hotkey::parse(def.hotkey).unwrap()).or_default().push(def.id);
    }
    let duplicates: Vec<String> = groups
        .iter()
        .filter(|(_, ids)| ids.len() > 1)
        .map(|(k, ids)| format!("{k}: {}", ids.join(", ")))
        .collect();
    assert!(duplicates.is_empty(), "{duplicates:?}");
}

#[test]
fn normalizes_num_lock_off_keys() {
    assert_eq!(0x61, Hotkey::normalize_numpad(0x23, false)); // End -> Num 1
    assert_eq!(0x60, Hotkey::normalize_numpad(0x2D, false)); // Insert -> Num 0
    assert_eq!(0x6E, Hotkey::normalize_numpad(0x2E, false)); // Delete -> Num .
    assert_eq!(0x23, Hotkey::normalize_numpad(0x23, true)); // real End key stays End
    assert_eq!(0x61, Hotkey::normalize_numpad(0x61, false));
}
