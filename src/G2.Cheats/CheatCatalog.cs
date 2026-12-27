namespace G2.Cheats;

public enum CheatKind
{
    /// <summary>On/off switch.</summary>
    Toggle,
    /// <summary>One-shot action with an APPLY button.</summary>
    Action,
}

/// <param name="Hotkey">"Num 1", "Ctrl+Num .", "Alt+Num /" ... (numpad keys; modifiers Ctrl or Alt).</param>
/// <param name="Column">0 = left column, 1 = right column of the window.</param>
/// <param name="DefaultValue">Initial number-box value; null when the option has no value.</param>
/// <param name="Step">Step for the &lt; &gt; spinner buttons; null for a plain text box.</param>
public sealed record CheatDefinition(string Id, string Name, string Hotkey, int Column, CheatKind Kind = CheatKind.Toggle,
    double? DefaultValue = null, double? Step = null, double Min = 0, double Max = 999_999_999, string? Note = null);

/// <summary>The trainer's 39 options, in display order.</summary>
public static class CheatCatalog
{
    public static readonly IReadOnlyList<CheatDefinition> All = new CheatDefinition[]
    {
        new("god_mode", "God Mode/Ignore Hits", "Num 1", 0),
        new("infinite_health", "Infinite Health", "Num 2", 0, Note: "Health is refilled constantly; a single hit larger than max health can still kill."),
        new("infinite_stamina", "Infinite Stamina", "Num 3", 0),
        new("perfect_block", "Perfect Block", "Num 4", 0),
        new("infinite_food", "Infinite Food", "Num 5", 0),
        new("infinite_water", "Infinite Water", "Num 6", 0),
        new("infinite_oxygen", "Infinite Oxygen", "Num 7", 0),
        new("stable_body_temperature", "Stable Body Temperature", "Num 8", 0),
        new("stealth_mode", "Stealth Mode", "Num 9", 0, Note: "Creatures do not notice you unless attacked."),
        new("one_hit_kills", "Super Damage/One Hit Kills", "Num 0", 0),
        new("damage_multiplier", "Damage Multiplier", "Num .", 0, DefaultValue: 2.0, Step: 0.5, Min: 1, Max: 100),
        new("defense_multiplier", "Defense Multiplier", "Num +", 0, DefaultValue: 2.0, Step: 0.5, Min: 1, Max: 100),

        new("edit_raw_science", "Edit Raw Science", "Ctrl+Num 1", 0, DefaultValue: 500000),
        new("edit_milk_molar", "Edit Milk Molar", "Ctrl+Num 2", 0, DefaultValue: 999),
        new("edit_mega_milk_molar", "Edit Mega Milk Molar", "Ctrl+Num 3", 0, DefaultValue: 999),
        new("edit_item_amount", "Edit Item Amount", "Ctrl+Num 4", 0, CheatKind.Action, DefaultValue: 99, Note: "Sets the stack size of the item in the first inventory slot."),
        new("edit_max_carry_capacity", "Edit Max Carry Capacity", "Ctrl+Num 5", 0, DefaultValue: 99),
        new("instant_item_cooldown", "Instant Item Cooldown", "Ctrl+Num 6", 0),
        new("infinite_equipment_durability", "Infinite Equipment Durability", "Ctrl+Num 7", 0, Note: "Applies to equipped items."),
        new("infinite_torch_duration", "Infinite Torch Duration", "Ctrl+Num 8", 0),
        new("infinite_analyzer_charges", "Infinite Analyzer Charges", "Ctrl+Num 9", 0),
        new("no_crafting_requirements", "No Crafting & Upgrade Requirements", "Ctrl+Num 0", 0),
        new("no_building_requirements", "No Building Requirements", "Ctrl+Num .", 0, Note: "Blueprints complete without materials."),

        new("fast_brain_power", "Fast Brain Power Level Up", "Alt+Num 1", 1, Note: "Takes effect the next time brain power is gained."),
        new("edit_max_health", "Edit Max Health", "Alt+Num 2", 1, DefaultValue: 200, Min: 1),
        new("edit_max_stamina", "Edit Max Stamina", "Alt+Num 3", 1, DefaultValue: 200, Min: 1),
        new("movement_speed", "Set Movement Speed", "Alt+Num 4", 1, DefaultValue: 2.0, Step: 0.5, Min: 0.5, Max: 20),
        new("player_speed", "Set Player Speed", "Alt+Num 5", 1, DefaultValue: 2.0, Step: 0.5, Min: 0.1, Max: 20),
        new("ai_speed", "Set AI Speed", "Alt+Num 6", 1, DefaultValue: 0.5, Step: 0.1, Min: 0, Max: 10),
        new("game_speed", "Set Game Speed", "Alt+Num 7", 1, DefaultValue: 2.5, Step: 0.5, Min: 0.1, Max: 20),
        new("infinite_jumps", "Infinite Jumps", "Alt+Num 8", 1),
        new("no_fall_damage", "No Fall Damage", "Alt+Num 9", 1),
        new("gravity", "Set Gravity", "Alt+Num 0", 1, DefaultValue: 0.5, Step: 0.1, Min: 0, Max: 5),
        new("freeze_daytime", "Freeze Daytime", "Alt+Num .", 1),
        new("time_pass_speed", "Time Pass Speed", "Alt+Num +", 1, DefaultValue: 0.5, Step: 0.1, Min: 0, Max: 50),

        new("save_location", "Save Location", "Alt+Num /", 1, CheatKind.Action, DefaultValue: 1, Step: 1, Min: 1, Max: 9, Note: "Value is the slot number."),
        new("teleport", "Teleport", "Alt+Num *", 1, CheatKind.Action, DefaultValue: 1, Step: 1, Min: 1, Max: 9, Note: "Goes to the saved slot. Holds you there until the area has loaded; a few seconds over long distances."),
        new("undo_teleport", "Undo Teleport", "Alt+Num -", 1, CheatKind.Action,
            Note: "Goes back to where the last teleport started. Holds you there until the area has loaded."),
        new("teleport_waypoint", "Teleport to Waypoint", "Ctrl+Num *", 1, CheatKind.Action,
            Note: "Set a waypoint on the in-game map first. The spot must be inside the yard. Waits above it for the area to load, lands on top, then looks for ground under cover; goes back if the landing is bad. Undo Teleport returns."),
    };
}
