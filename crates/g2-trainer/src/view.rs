//! UI state that does not depend on egui or Win32 (port of `RowViewModel.cs` and the layout / text logic of
//! `MainWindow.xaml.cs`), so it can be unit tested.

use std::collections::hash_map::Entry;
use std::collections::HashMap;

use g2_cheats::{CheatDefinition, CheatEntry, CheatKind, CheatStatus, Hotkey, HotkeyModifier};

/// Opacity of the cells of a row that is waiting / unavailable (the row tooltip stays fully visible).
pub const DIMMED_OPACITY: f32 = 0.45;

/// One option row. Mirrors a [`CheatEntry`]; refreshed on the UI thread from [`RowView::refresh`].
#[derive(Debug, Clone)]
pub struct RowView {
    pub definition: &'static CheatDefinition,
    /// Extra space above the row (start of a new hotkey-modifier group or of the trailing action run).
    pub gap_before: bool,
    status: CheatStatus,
    message: Option<String>,
    value: f64,
    /// Text box contents. Not overwritten by [`RowView::refresh`] while [`RowView::editing`].
    pub value_text: String,
    pub editing: bool,
}

impl RowView {
    pub fn new(entry: &CheatEntry, gap_before: bool) -> Self {
        let mut row = RowView {
            definition: entry.definition,
            gap_before,
            status: CheatStatus::Waiting,
            message: None,
            value: entry.value,
            value_text: format_value(entry.value),
            editing: false,
        };
        row.refresh(entry);
        row
    }

    pub fn name(&self) -> &'static str {
        self.definition.name
    }

    pub fn is_action(&self) -> bool {
        self.definition.kind == CheatKind::Action
    }

    pub fn has_value(&self) -> bool {
        self.definition.default_value.is_some()
    }

    pub fn has_step(&self) -> bool {
        self.definition.step.is_some()
    }

    pub fn is_on(&self) -> bool {
        self.status == CheatStatus::On
    }

    pub fn is_error(&self) -> bool {
        self.status == CheatStatus::Error
    }

    pub fn opacity(&self) -> f32 {
        if matches!(self.status, CheatStatus::Waiting | CheatStatus::Unavailable) {
            DIMMED_OPACITY
        } else {
            1.0
        }
    }

    /// Toggle / APPLY clickable: only once attached and the option is usable.
    pub fn can_activate(&self) -> bool {
        matches!(self.status, CheatStatus::Off | CheatStatus::On | CheatStatus::Error)
    }

    /// Values can be edited before the game is attached (the host keeps them), but not for unavailable options.
    pub fn can_edit_value(&self) -> bool {
        self.status != CheatStatus::Unavailable
    }

    /// Reason shown when hovering an unavailable or failed row.
    pub fn tooltip(&self) -> Option<String> {
        match self.status {
            CheatStatus::Unavailable | CheatStatus::Error => {
                Some(self.message.clone().unwrap_or_else(|| format!("{:?}", self.status)))
            }
            _ => None,
        }
    }

    /// Value as last reported by the host (clamped).
    pub fn value(&self) -> f64 {
        self.value
    }

    pub fn refresh(&mut self, entry: &CheatEntry) {
        self.status = entry.status;
        self.message = entry.message.clone();
        self.value = entry.value;
        if !self.editing {
            self.value_text = format_value(entry.value);
        }
    }

    /// Restores the text box to the host's value (after rejected input).
    pub fn reset_text(&mut self) {
        self.value_text = format_value(self.value);
    }
}

/// Formats like C# `value.ToString("0.######", InvariantCulture)`: up to six decimals, no trailing zeros.
pub fn format_value(value: f64) -> String {
    let mut s = format!("{value:.6}");
    if s.contains('.') {
        let trimmed = s.trim_end_matches('0').trim_end_matches('.').len();
        s.truncate(trimmed);
    }
    if s == "-0" {
        s = "0".into();
    }
    s
}

/// Parses a number box: trims, accepts ',' as the decimal separator, rejects empty and non-finite input.
pub fn try_parse(text: &str) -> Option<f64> {
    let t = text.trim();
    if t.is_empty() {
        return None;
    }
    let t = t.replace(',', ".");
    // Rust also accepts "inf" / "nan" spellings; like the C# IsFinite check they are rejected.
    t.parse::<f64>().ok().filter(|v| v.is_finite())
}

/// Characters a value box accepts while typing (pasted text is checked with [`try_parse`] instead).
pub fn is_allowed_input(text: &str) -> bool {
    text.chars().all(|c| c.is_ascii_digit() || matches!(c, '.' | ',' | '-'))
}

/// `<` / `>` button: steps from the typed number (or the host's value when the text is not a number),
/// rounded to 6 decimals and clamped to the definition's range.
pub fn step_value(definition: &CheatDefinition, text: &str, current: f64, direction: i32) -> f64 {
    let step = definition.step.unwrap_or(1.0);
    let base = try_parse(text).unwrap_or(current);
    round6(base + f64::from(direction) * step).clamp(definition.min, definition.max)
}

/// C# `Math.Round(x, 6)` (banker's rounding).
fn round6(x: f64) -> f64 {
    (x * 1e6).round_ties_even() / 1e6
}

/// Footer text after the host clamped a value, or `None` when it was taken as is.
pub fn out_of_range_message(definition: &CheatDefinition, requested: f64, actual: f64) -> Option<String> {
    (actual != requested).then(|| {
        format!(
            "{}: {} is out of range, set to {} (allowed {} to {}).",
            definition.name,
            format_value(requested),
            format_value(actual),
            format_value(definition.min),
            format_value(definition.max)
        )
    })
}

/// The option rows split into the window's two columns, plus the hotkey table.
pub struct Layout {
    /// Row indices (into `rows`) per column, in catalog order.
    pub columns: [Vec<usize>; 2],
    pub rows: Vec<RowView>,
    /// Hotkey -> row index.
    pub hotkeys: HashMap<Hotkey, usize>,
    /// Problems to show in the footer (duplicate / unparsable hotkeys).
    pub messages: Vec<String>,
}

/// Builds the rows from the host's entries: column 0 then column 1, a gap before each change of hotkey
/// modifier and before the trailing run of Action rows (e.g. Save Location / Teleport / Undo Teleport).
pub fn build_layout(entries: &[CheatEntry]) -> Layout {
    let mut layout = Layout { columns: [Vec::new(), Vec::new()], rows: Vec::new(), hotkeys: HashMap::new(), messages: Vec::new() };
    for column in 0..2u8 {
        let col: Vec<&CheatEntry> = entries.iter().filter(|e| e.definition.column == column).collect();
        // Start of the trailing run of Action rows.
        let mut action_run_start = col.len();
        while action_run_start > 0 && col[action_run_start - 1].definition.kind == CheatKind::Action {
            action_run_start -= 1;
        }

        let mut previous: Option<HotkeyModifier> = None;
        for (i, entry) in col.iter().enumerate() {
            let hotkey = Hotkey::try_parse(entry.definition.hotkey);
            let modifier = hotkey.map(|h| h.modifier);
            let gap = i > 0 && (modifier != previous || i == action_run_start);
            previous = modifier;

            let index = layout.rows.len();
            layout.rows.push(RowView::new(entry, gap));
            layout.columns[column as usize].push(index);

            match hotkey {
                Some(h) => match layout.hotkeys.entry(h) {
                    Entry::Vacant(e) => {
                        e.insert(index);
                    }
                    Entry::Occupied(_) => layout
                        .messages
                        .push(format!("Hotkey {h} is assigned twice; '{}' has no hotkey.", entry.definition.name)),
                },
                None => layout.messages.push(format!(
                    "Unrecognised hotkey '{}' for '{}'.",
                    entry.definition.hotkey, entry.definition.name
                )),
            }
        }
    }
    layout
}

/// Left panel "OPTIONS" text.
pub fn summary_text(attached: bool, rows: &[RowView]) -> String {
    if !attached {
        return format!("{} options\nStart the game to use them", rows.len());
    }
    let on = rows.iter().filter(|r| r.status == CheatStatus::On).count();
    let available = rows.iter().filter(|r| r.status != CheatStatus::Unavailable).count();
    let errors = rows.iter().filter(|r| r.status == CheatStatus::Error).count();
    let mut s = format!("{on} on\n{available} of {} available", rows.len());
    if errors > 0 {
        s.push_str(&format!("\n{errors} with errors"));
    }
    s
}

/// Colour of the status dot in the left panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatusTone {
    Attached,
    Failed,
    Waiting,
}

pub fn status_tone(attached: bool, status_text: &str) -> StatusTone {
    if attached {
        StatusTone::Attached
    } else if status_text.get(..13).is_some_and(|s| s.eq_ignore_ascii_case("Attach failed")) {
        StatusTone::Failed
    } else {
        StatusTone::Waiting
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use g2_cheats::{find_definition, CATALOG};

    fn entry(id: &str, status: CheatStatus, message: Option<&str>, value: f64) -> CheatEntry {
        CheatEntry { definition: find_definition(id).unwrap(), status, message: message.map(String::from), value }
    }

    fn catalog_entries() -> Vec<CheatEntry> {
        CATALOG
            .iter()
            .map(|d| CheatEntry { definition: d, status: CheatStatus::Waiting, message: None, value: d.default_value.unwrap_or(0.0) })
            .collect()
    }

    #[test]
    fn format_matches_csharp_custom_format() {
        assert_eq!(format_value(2.0), "2");
        assert_eq!(format_value(0.5), "0.5");
        assert_eq!(format_value(500000.0), "500000");
        assert_eq!(format_value(999_999_999.0), "999999999");
        assert_eq!(format_value(1.23456789), "1.234568");
        assert_eq!(format_value(0.1 + 0.2), "0.3");
        assert_eq!(format_value(0.0), "0");
        assert_eq!(format_value(-1.5), "-1.5");
    }

    #[test]
    fn parse_accepts_numbers_and_comma() {
        assert_eq!(try_parse(" 2.5 "), Some(2.5));
        assert_eq!(try_parse("2,5"), Some(2.5));
        assert_eq!(try_parse("-3"), Some(-3.0));
        assert_eq!(try_parse("1e3"), Some(1000.0));
        assert_eq!(try_parse(""), None);
        assert_eq!(try_parse("   "), None);
        assert_eq!(try_parse("abc"), None);
        assert_eq!(try_parse("1.2.3"), None);
        assert_eq!(try_parse("inf"), None);
        assert_eq!(try_parse("NaN"), None);
        assert_eq!(try_parse("1e999"), None);
    }

    #[test]
    fn typed_input_filter() {
        assert!(is_allowed_input("12.5"));
        assert!(is_allowed_input("-0,5"));
        assert!(!is_allowed_input("1e5"));
        assert!(!is_allowed_input(" "));
        assert!(!is_allowed_input("a"));
    }

    #[test]
    fn step_rounds_and_clamps() {
        let ai = find_definition("ai_speed").unwrap(); // step 0.1, 0..10
        assert_eq!(step_value(ai, "0.5", 0.5, 1), 0.6);
        assert_eq!(step_value(ai, "0.1", 0.1, -1), 0.0);
        assert_eq!(step_value(ai, "0", 0.0, -1), 0.0);
        assert_eq!(step_value(ai, "9.95", 9.95, 1), 10.0);
        // Not a number: steps from the host's value.
        assert_eq!(step_value(ai, "x", 2.0, 1), 2.1);
        let slot = find_definition("save_location").unwrap(); // step 1, 1..9
        assert_eq!(step_value(slot, "9", 9.0, 1), 9.0);
        assert_eq!(step_value(slot, "3", 3.0, -1), 2.0);
        // No step defined: 1.
        let health = find_definition("edit_max_health").unwrap();
        assert_eq!(step_value(health, "200", 200.0, 1), 201.0);
    }

    #[test]
    fn out_of_range_text() {
        let d = find_definition("damage_multiplier").unwrap();
        assert_eq!(out_of_range_message(d, 2.0, 2.0), None);
        assert_eq!(
            out_of_range_message(d, 500.0, 100.0).unwrap(),
            "Damage Multiplier: 500 is out of range, set to 100 (allowed 1 to 100)."
        );
    }

    #[test]
    fn row_state_mapping() {
        let mut row = RowView::new(&entry("god_mode", CheatStatus::Waiting, None, 0.0), false);
        assert_eq!(row.opacity(), DIMMED_OPACITY);
        assert!(!row.can_activate());
        assert!(row.can_edit_value());
        assert_eq!(row.tooltip(), None);

        row.refresh(&entry("god_mode", CheatStatus::Off, None, 0.0));
        assert_eq!(row.opacity(), 1.0);
        assert!(row.can_activate());
        assert!(!row.is_on());

        row.refresh(&entry("god_mode", CheatStatus::On, None, 0.0));
        assert!(row.is_on() && row.can_activate());

        row.refresh(&entry("god_mode", CheatStatus::Error, Some("boom"), 0.0));
        assert!(row.is_error() && row.can_activate());
        assert_eq!(row.opacity(), 1.0);
        assert_eq!(row.tooltip().as_deref(), Some("boom"));

        row.refresh(&entry("god_mode", CheatStatus::Unavailable, Some("Not implemented yet."), 0.0));
        assert_eq!(row.opacity(), DIMMED_OPACITY);
        assert!(!row.can_activate() && !row.can_edit_value());
        assert_eq!(row.tooltip().as_deref(), Some("Not implemented yet."));

        row.refresh(&entry("god_mode", CheatStatus::Unavailable, None, 0.0));
        assert_eq!(row.tooltip().as_deref(), Some("Unavailable"));
    }

    #[test]
    fn refresh_keeps_text_while_editing() {
        let mut row = RowView::new(&entry("gravity", CheatStatus::Off, None, 0.5), false);
        assert_eq!(row.value_text, "0.5");
        row.editing = true;
        row.value_text = "1.2".into();
        row.refresh(&entry("gravity", CheatStatus::Off, None, 0.7));
        assert_eq!(row.value_text, "1.2");
        assert_eq!(row.value(), 0.7);
        row.reset_text();
        assert_eq!(row.value_text, "0.7");
        row.editing = false;
        row.refresh(&entry("gravity", CheatStatus::Off, None, 0.9));
        assert_eq!(row.value_text, "0.9");
    }

    #[test]
    fn layout_columns_gaps_and_hotkeys() {
        let layout = build_layout(&catalog_entries());
        assert!(layout.messages.is_empty(), "{:?}", layout.messages);
        assert_eq!(layout.rows.len(), 38);
        assert_eq!(layout.columns[0].len(), 23);
        assert_eq!(layout.columns[1].len(), 15);
        assert_eq!(layout.hotkeys.len(), 38);

        let gaps = |col: usize| -> Vec<&str> {
            layout.columns[col].iter().map(|&i| &layout.rows[i]).filter(|r| r.gap_before).map(|r| r.name()).collect()
        };
        // Left: Num group, then Ctrl+Num group (Edit Item Amount is an action but not trailing).
        assert_eq!(gaps(0), vec!["Edit Raw Science"]);
        // Right: Alt+Num throughout; the trailing action run starts a group.
        assert_eq!(gaps(1), vec!["Save Location"]);

        let num1 = Hotkey::parse("Num 1").unwrap();
        assert_eq!(layout.rows[layout.hotkeys[&num1]].name(), "God Mode/Ignore Hits");
        let alt_div = Hotkey::parse("Alt+Num /").unwrap();
        assert_eq!(layout.rows[layout.hotkeys[&alt_div]].name(), "Save Location");
    }

    #[test]
    fn layout_reports_duplicate_hotkeys() {
        let mut entries = catalog_entries();
        entries.truncate(2);
        let mut dup = entries[1].clone();
        dup.definition = Box::leak(Box::new(CheatDefinition { id: "dup", name: "Dup", ..*entries[0].definition }));
        entries.push(dup);
        let layout = build_layout(&entries);
        assert_eq!(layout.messages, vec!["Hotkey Num 1 is assigned twice; 'Dup' has no hotkey.".to_string()]);
        assert_eq!(layout.hotkeys.len(), 2);
    }

    #[test]
    fn summary_and_status() {
        let entries = [
            entry("god_mode", CheatStatus::On, None, 0.0),
            entry("infinite_health", CheatStatus::Off, None, 0.0),
            entry("infinite_stamina", CheatStatus::Unavailable, Some("x"), 0.0),
            entry("perfect_block", CheatStatus::Error, Some("y"), 0.0),
        ];
        let rows: Vec<RowView> = entries.iter().map(|e| RowView::new(e, false)).collect();
        assert_eq!(summary_text(true, &rows), "1 on\n3 of 4 available\n1 with errors");
        assert_eq!(summary_text(false, &rows), "4 options\nStart the game to use them");
        assert_eq!(status_tone(true, "Attached"), StatusTone::Attached);
        assert_eq!(status_tone(false, "attach failed: access denied"), StatusTone::Failed);
        assert_eq!(status_tone(false, "Waiting for game"), StatusTone::Waiting);
    }
}
