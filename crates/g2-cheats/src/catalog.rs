//! The trainer's 38 options, in display order.

/// How an option is operated.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CheatKind {
    /// On/off switch.
    Toggle,
    /// One-shot action with an APPLY button.
    Action,
}

/// One catalog entry.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CheatDefinition {
    pub id: &'static str,
    pub name: &'static str,
    /// "Num 1", "Ctrl+Num .", "Alt+Num /" ... (numpad keys; modifiers Ctrl or Alt). Parse with `Hotkey::parse`.
    pub hotkey: &'static str,
    /// 0 = left column, 1 = right column of the window.
    pub column: u8,
    pub kind: CheatKind,
    /// Initial number-box value; `None` when the option has no value.
    pub default_value: Option<f64>,
    /// Step for the < > spinner buttons; `None` for a plain text box.
    pub step: Option<f64>,
    pub min: f64,
    pub max: f64,
    pub note: Option<&'static str>,
}

impl CheatDefinition {
    /// A toggle with no value (C# defaults: Min 0, Max 999 999 999).
    pub const fn new(id: &'static str, name: &'static str, hotkey: &'static str, column: u8) -> Self {
        CheatDefinition {
            id,
            name,
            hotkey,
            column,
            kind: CheatKind::Toggle,
            default_value: None,
            step: None,
            min: 0.0,
            max: 999_999_999.0,
            note: None,
        }
    }
    const fn action(mut self) -> Self {
        self.kind = CheatKind::Action;
        self
    }
    const fn value(mut self, v: f64) -> Self {
        self.default_value = Some(v);
        self
    }
    const fn step(mut self, s: f64) -> Self {
        self.step = Some(s);
        self
    }
    const fn min(mut self, m: f64) -> Self {
        self.min = m;
        self
    }
    const fn range(mut self, min: f64, max: f64) -> Self {
        self.min = min;
        self.max = max;
        self
    }
    const fn note(mut self, n: &'static str) -> Self {
        self.note = Some(n);
        self
    }
}

const fn d(id: &'static str, name: &'static str, hotkey: &'static str, column: u8) -> CheatDefinition {
    CheatDefinition::new(id, name, hotkey, column)
}

/// The trainer's 38 options, in display order.
pub static CATALOG: [CheatDefinition; 38] = [
    d("god_mode", "God Mode/Ignore Hits", "Num 1", 0),
    d("infinite_health", "Infinite Health", "Num 2", 0)
        .note("Health is refilled constantly; a single hit larger than max health can still kill."),
    d("infinite_stamina", "Infinite Stamina", "Num 3", 0),
    d("perfect_block", "Perfect Block", "Num 4", 0),
    d("infinite_food", "Infinite Food", "Num 5", 0),
    d("infinite_water", "Infinite Water", "Num 6", 0),
    d("infinite_oxygen", "Infinite Oxygen", "Num 7", 0),
    d("stable_body_temperature", "Stable Body Temperature", "Num 8", 0),
    d("stealth_mode", "Stealth Mode", "Num 9", 0).note("Creatures do not notice you unless attacked."),
    d("one_hit_kills", "Super Damage/One Hit Kills", "Num 0", 0),
    d("damage_multiplier", "Damage Multiplier", "Num .", 0).value(2.0).step(0.5).range(1.0, 100.0),
    d("defense_multiplier", "Defense Multiplier", "Num +", 0).value(2.0).step(0.5).range(1.0, 100.0),
    //
    d("edit_raw_science", "Edit Raw Science", "Ctrl+Num 1", 0).value(500000.0),
    d("edit_milk_molar", "Edit Milk Molar", "Ctrl+Num 2", 0).value(999.0),
    d("edit_mega_milk_molar", "Edit Mega Milk Molar", "Ctrl+Num 3", 0).value(999.0),
    d("edit_item_amount", "Edit Item Amount", "Ctrl+Num 4", 0)
        .action()
        .value(99.0)
        .note("Sets the stack size of the item in the first inventory slot."),
    d("edit_max_carry_capacity", "Edit Max Carry Capacity", "Ctrl+Num 5", 0).value(99.0),
    d("instant_item_cooldown", "Instant Item Cooldown", "Ctrl+Num 6", 0),
    d("infinite_equipment_durability", "Infinite Equipment Durability", "Ctrl+Num 7", 0)
        .note("Applies to equipped items."),
    d("infinite_torch_duration", "Infinite Torch Duration", "Ctrl+Num 8", 0),
    d("infinite_analyzer_charges", "Infinite Analyzer Charges", "Ctrl+Num 9", 0),
    d("no_crafting_requirements", "No Crafting & Upgrade Requirements", "Ctrl+Num 0", 0),
    d("no_building_requirements", "No Building Requirements", "Ctrl+Num .", 0)
        .note("Blueprints complete without materials."),
    //
    d("fast_brain_power", "Fast Brain Power Level Up", "Alt+Num 1", 1)
        .note("Takes effect the next time brain power is gained."),
    d("edit_max_health", "Edit Max Health", "Alt+Num 2", 1).value(200.0).min(1.0),
    d("edit_max_stamina", "Edit Max Stamina", "Alt+Num 3", 1).value(200.0).min(1.0),
    d("movement_speed", "Set Movement Speed", "Alt+Num 4", 1).value(2.0).step(0.5).range(0.5, 20.0),
    d("player_speed", "Set Player Speed", "Alt+Num 5", 1).value(2.0).step(0.5).range(0.1, 20.0),
    d("ai_speed", "Set AI Speed", "Alt+Num 6", 1).value(0.5).step(0.1).range(0.0, 10.0),
    d("game_speed", "Set Game Speed", "Alt+Num 7", 1).value(2.5).step(0.5).range(0.1, 20.0),
    d("infinite_jumps", "Infinite Jumps", "Alt+Num 8", 1),
    d("no_fall_damage", "No Fall Damage", "Alt+Num 9", 1),
    d("gravity", "Set Gravity", "Alt+Num 0", 1).value(0.5).step(0.1).range(0.0, 5.0),
    d("freeze_daytime", "Freeze Daytime", "Alt+Num .", 1),
    d("time_pass_speed", "Time Pass Speed", "Alt+Num +", 1).value(0.5).step(0.1).range(0.0, 50.0),
    //
    d("save_location", "Save Location", "Alt+Num /", 1)
        .action()
        .value(1.0)
        .step(1.0)
        .range(1.0, 9.0)
        .note("Value is the slot number."),
    d("teleport", "Teleport", "Alt+Num *", 1)
        .action()
        .value(1.0)
        .step(1.0)
        .range(1.0, 9.0)
        .note("Teleports to the saved slot."),
    d("undo_teleport", "Undo Teleport", "Alt+Num -", 1).action(),
];

/// The catalog as a slice.
pub fn catalog() -> &'static [CheatDefinition] {
    &CATALOG
}

/// Catalog entry by id.
pub fn find_definition(id: &str) -> Option<&'static CheatDefinition> {
    CATALOG.iter().find(|d| d.id == id)
}
