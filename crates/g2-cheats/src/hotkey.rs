//! Numpad hotkeys from the catalog, as pure data (no UI or Win32 types).

use std::fmt;

use anyhow::{anyhow, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum HotkeyModifier {
    #[default]
    None,
    Ctrl,
    Alt,
}

/// A numpad hotkey ("Num 1", "Ctrl+Num .", "Alt+Num /" ...) as a modifier plus a Win32 virtual-key code.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Hotkey {
    pub modifier: HotkeyModifier,
    pub virtual_key: i32,
}

impl Hotkey {
    pub const VK_NUMPAD0: i32 = 0x60;
    pub const VK_NUMPAD9: i32 = 0x69;
    pub const VK_MULTIPLY: i32 = 0x6A;
    pub const VK_ADD: i32 = 0x6B;
    pub const VK_SUBTRACT: i32 = 0x6D;
    pub const VK_DECIMAL: i32 = 0x6E;
    pub const VK_DIVIDE: i32 = 0x6F;

    /// Parses a catalog hotkey string; errs ("Unsupported hotkey '...'.") when it is not a supported numpad hotkey.
    pub fn parse(text: &str) -> Result<Hotkey> {
        Self::try_parse(text).ok_or_else(|| anyhow!("Unsupported hotkey '{text}'."))
    }

    pub fn try_parse(text: &str) -> Option<Hotkey> {
        let mut rest = text.trim();
        if rest.is_empty() {
            return None;
        }
        let mut modifier = HotkeyModifier::None;
        if let Some(r) = strip_prefix_ci(rest, "Ctrl+") {
            modifier = HotkeyModifier::Ctrl;
            rest = r;
        } else if let Some(r) = strip_prefix_ci(rest, "Alt+") {
            modifier = HotkeyModifier::Alt;
            rest = r;
        }
        let key = strip_prefix_ci(rest, "Num ")?.trim();
        let mut chars = key.chars();
        let (Some(c), None) = (chars.next(), chars.next()) else { return None };
        let vk = match c {
            '0'..='9' => Self::VK_NUMPAD0 + (c as i32 - '0' as i32),
            '.' => Self::VK_DECIMAL,
            '+' => Self::VK_ADD,
            '-' => Self::VK_SUBTRACT,
            '*' => Self::VK_MULTIPLY,
            '/' => Self::VK_DIVIDE,
            _ => return None,
        };
        Some(Hotkey { modifier, virtual_key: vk })
    }

    /// With NumLock off the numpad digit keys report navigation virtual keys (End, Down, ...) without the
    /// extended-key flag. Maps those back to the numpad codes; everything else is returned unchanged.
    pub fn normalize_numpad(virtual_key: i32, is_extended: bool) -> i32 {
        if is_extended {
            return virtual_key;
        }
        match virtual_key {
            0x2D => Self::VK_NUMPAD0,     // Insert
            0x23 => Self::VK_NUMPAD0 + 1, // End
            0x28 => Self::VK_NUMPAD0 + 2, // Down
            0x22 => Self::VK_NUMPAD0 + 3, // Page Down
            0x25 => Self::VK_NUMPAD0 + 4, // Left
            0x0C => Self::VK_NUMPAD0 + 5, // Clear
            0x27 => Self::VK_NUMPAD0 + 6, // Right
            0x24 => Self::VK_NUMPAD0 + 7, // Home
            0x26 => Self::VK_NUMPAD0 + 8, // Up
            0x21 => Self::VK_NUMPAD0 + 9, // Page Up
            0x2E => Self::VK_DECIMAL,     // Delete
            other => other,
        }
    }
}

fn strip_prefix_ci<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
    let head = s.get(..prefix.len())?;
    head.eq_ignore_ascii_case(prefix).then(|| &s[prefix.len()..])
}

impl fmt::Display for Hotkey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let prefix = match self.modifier {
            HotkeyModifier::Ctrl => "Ctrl+",
            HotkeyModifier::Alt => "Alt+",
            HotkeyModifier::None => "",
        };
        let vk = self.virtual_key;
        match vk {
            Self::VK_NUMPAD0..=Self::VK_NUMPAD9 => write!(f, "{prefix}Num {}", vk - Self::VK_NUMPAD0),
            Self::VK_DECIMAL => write!(f, "{prefix}Num ."),
            Self::VK_ADD => write!(f, "{prefix}Num +"),
            Self::VK_SUBTRACT => write!(f, "{prefix}Num -"),
            Self::VK_MULTIPLY => write!(f, "{prefix}Num *"),
            Self::VK_DIVIDE => write!(f, "{prefix}Num /"),
            _ => write!(f, "{prefix}Num 0x{vk:02X}"),
        }
    }
}

impl std::str::FromStr for Hotkey {
    type Err = anyhow::Error;
    fn from_str(s: &str) -> Result<Self> {
        Hotkey::parse(s)
    }
}
