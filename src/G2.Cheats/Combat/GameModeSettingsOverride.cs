using G2.Unreal;
using static G2.Memory.Mem;

namespace G2.Cheats.Combat;

/// <summary>
/// Shared, reversible overrides on the live game-mode settings object:
/// World.GameState (InGameGameState) .SurvivalModeManagerComponent .GameModeSettings (SurvivalGameModeSettings).
///
/// That object (e.g. BP_RelaxedModeSettings_C, instanced per session from the chosen difficulty) is what the
/// game's native getters read every time they are asked, e.g.
///   SurvivalModeManagerComponent::DoRecipesRequireIngredients -> GameModeSettings.bRecipesRequireIngredients
///   SurvivalModeManagerComponent::ShouldAutoCompleteBuildings -> GameModeSettings.bAutoCompleteBuildings
///   HealthComponent damage pipeline: damage *= instigator is a SurvivalPlayerController
///        ? GameModeSettings.PlayerDamageMultiplier : GameModeSettings.EnemyDamageMultiplier (x NG+ scale)
/// The shipped Creative preset sets exactly these flags (bAutoCompleteBuildings=1, bRecipesRequireIngredients=0).
///
/// Several cheats may touch the same field (one_hit_kills and damage_multiplier both scale PlayerDamageMultiplier),
/// so each cheat registers a factor/flag under its own id and this class writes the combined result, remembering the
/// game's own value so it can be put back once no cheat uses the field. All calls happen on the host worker thread.
/// </summary>
internal static class GameModeSettingsOverride
{
    private const string SettingsClass = "SurvivalGameModeSettings";

    private sealed class FloatSlot
    {
        public readonly Dictionary<string, double> Factors = new();
        public bool Captured;
        public float Original, Written;
    }

    private sealed class BoolSlot
    {
        public readonly Dictionary<string, bool> Owners = new();
        public bool Captured;
        public bool Original, Written;
    }

    private static readonly Dictionary<string, FloatSlot> Floats = new();
    private static readonly Dictionary<string, BoolSlot> Bools = new();

    /// <summary>Settings object and World the captured originals belong to (last non-zero values seen).</summary>
    private static ulong _settings, _settingsWorld;
    /// <summary>World the cached class verdicts below were taken in.</summary>
    private static ulong _verdictWorld;
    private static ulong _lastGameState;
    private static bool _lastGameStateOk;
    private static ulong _lastCheckedSettings;
    private static bool _lastSettingsOk;

    /// <summary>
    /// Called from each user's Cheat.Reset (game exited / before attach). Drops the owner's factors and flags; once no
    /// owner is left, forgets every captured original and cached address. Doing the full clear only when the last owner
    /// leaves keeps the host's "Disable, Reset" sequence on shutdown from losing originals another cheat still needs to
    /// restore. Idempotent; touches no game memory.
    /// </summary>
    public static void Reset(string owner)
    {
        foreach (var s in Floats.Values) s.Factors.Remove(owner);
        foreach (var s in Bools.Values) s.Owners.Remove(owner);
        if (Floats.Values.Any(s => s.Factors.Count > 0) || Bools.Values.Any(s => s.Owners.Count > 0)) return;
        Floats.Clear();
        Bools.Clear();
        _settings = _settingsWorld = _verdictWorld = 0;
        _lastGameState = _lastCheckedSettings = 0;
        _lastGameStateOk = _lastSettingsOk = false;
    }

    /// <summary>Throws when the reflected chain or the property is missing in this game version.</summary>
    public static void Validate(UnrealEngine u, string property)
    {
        u.Offset("World", "GameState");
        u.Offset("InGameGameState", "SurvivalModeManagerComponent");
        u.Offset("SurvivalModeManagerComponent", "GameModeSettings");
        u.Offset(SettingsClass, property);
    }

    /// <summary>The live settings object, or 0 in menus / loading.</summary>
    public static ulong Resolve(UnrealEngine u) => Resolve(u, u.World);

    private static ulong Resolve(UnrealEngine u, ulong world)
    {
        if (!IsUserPtr(world)) return 0;
        if (world != _verdictWorld)
        {
            // New world: an address checked in the old one may now hold a different object.
            _verdictWorld = world;
            _lastGameState = _lastCheckedSettings = 0;
            _lastGameStateOk = _lastSettingsOk = false;
        }
        ulong gameState = u.ReadObject(world, "World", "GameState");
        if (!IsUserPtr(gameState)) return 0;
        if (gameState != _lastGameState)
        {
            _lastGameState = gameState;
            _lastGameStateOk = u.IsA(gameState, "InGameGameState");
        }
        if (!_lastGameStateOk) return 0;
        ulong manager = u.ReadObject(gameState, "InGameGameState", "SurvivalModeManagerComponent");
        if (!IsUserPtr(manager)) return 0;
        ulong settings = u.ReadObject(manager, "SurvivalModeManagerComponent", "GameModeSettings");
        if (!IsUserPtr(settings)) return 0;
        if (settings != _lastCheckedSettings)
        {
            _lastCheckedSettings = settings;
            _lastSettingsOk = u.IsA(settings, SettingsClass);
        }
        return _lastSettingsOk ? settings : 0;
    }

    /// <summary>Registers (factor != null) or removes (null) a multiplier on a float field, then writes the result.</summary>
    public static void SetFactor(UnrealEngine u, string property, string owner, double? factor)
    {
        if (!Floats.TryGetValue(property, out var slot)) Floats[property] = slot = new FloatSlot();
        if (factor is { } f) slot.Factors[owner] = f; else slot.Factors.Remove(owner);

        ulong settings = Current(u);
        if (settings == 0) return;

        float current = u.Read<float>(settings, SettingsClass, property);
        if (!slot.Captured) { slot.Original = current; slot.Written = current; slot.Captured = true; }
        else if (current != slot.Written) slot.Original = current; // the game changed it since our last write

        if (slot.Factors.Count == 0)
        {
            if (current != slot.Original) u.Write(settings, SettingsClass, property, slot.Original);
            slot.Captured = false;
            return;
        }

        double product = 1;
        foreach (var v in slot.Factors.Values) product *= v;
        float desired = (float)(slot.Original * product);
        if (current != desired) u.Write(settings, SettingsClass, property, desired);
        slot.Written = desired;
    }

    /// <summary>Registers (value != null) or removes (null) a forced value on a bool field, then writes the result.</summary>
    public static void SetFlag(UnrealEngine u, string property, string owner, bool? value)
    {
        if (!Bools.TryGetValue(property, out var slot)) Bools[property] = slot = new BoolSlot();
        if (value is { } v) slot.Owners[owner] = v; else slot.Owners.Remove(owner);

        ulong settings = Current(u);
        if (settings == 0) return;

        bool current = u.ReadBool(settings, SettingsClass, property);
        if (!slot.Captured) { slot.Original = current; slot.Written = current; slot.Captured = true; }
        else if (current != slot.Written) slot.Original = current;

        if (slot.Owners.Count == 0)
        {
            if (current != slot.Original) u.WriteBool(settings, SettingsClass, property, slot.Original);
            slot.Captured = false;
            return;
        }

        bool desired = slot.Owners.Values.First();
        if (current != desired) u.WriteBool(settings, SettingsClass, property, desired);
        slot.Written = desired;
    }

    /// <summary>
    /// Resolves the settings object and forgets captured originals when it changed (new session / mode).
    /// A momentary 0 (loading, menus) changes nothing: originals are dropped only when a non-zero settings object
    /// differs from the last non-zero one, or the World changed (a new session's object may reuse the old address).
    /// </summary>
    private static ulong Current(UnrealEngine u)
    {
        ulong world = u.World;
        ulong settings = Resolve(u, world);
        if (settings == 0) return 0;
        if (settings != _settings || world != _settingsWorld)
        {
            _settings = settings;
            _settingsWorld = world;
            foreach (var s in Floats.Values) s.Captured = false;
            foreach (var s in Bools.Values) s.Captured = false;
        }
        return settings;
    }
}
