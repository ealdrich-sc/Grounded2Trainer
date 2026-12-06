using G2.Memory;
using G2.Unreal;

namespace G2.Cheats.Vitals;

/// <summary>Object chains shared by the vitals cheats. Every call re-reads from the root, so respawns and reloads are picked up.</summary>
internal static class VitalsChain
{
    /// <summary>Class pointer -> "derives from SurvivalCharacter". Class objects live as long as the process; cleared by <see cref="Reset"/>.</summary>
    private static readonly Dictionary<ulong, bool> PawnClassVerdict = new();

    /// <summary>Forgets cached verdicts (game exited). Called by every vitals cheat; idempotent, touches no game memory.</summary>
    public static void Reset() => PawnClassVerdict.Clear();

    /// <summary>
    /// A component of the local player's SurvivalCharacter (e.g. "HealthComponent"), or 0 when there is no pawn or the
    /// controlled pawn is something else (spectator/death cam, mount, cutscene pawn) whose layout differs.
    /// </summary>
    public static ulong Component(UnrealEngine ue, string property)
    {
        ulong pawn = ue.LocalPawn;
        if (!Mem.IsUserPtr(pawn)) return 0;
        ulong cls = ue.Memory.ReadPtr(pawn + ObjectArray.OffClass); // read live every call: the verdict follows the object's real class
        if (!Mem.IsUserPtr(cls)) return 0;
        if (!PawnClassVerdict.TryGetValue(cls, out bool ok))
            PawnClassVerdict[cls] = ok = ue.ClassDerivesFrom(cls, "SurvivalCharacter");
        return ok ? ue.ReadObject(pawn, "SurvivalCharacter", property) : 0;
    }

    /// <summary>World.GameState.SurvivalModeManagerComponent.GameModeSettings (the live game-mode rules), or 0 in menus.</summary>
    public static ulong GameModeSettings(UnrealEngine ue)
    {
        ulong state = ue.ReadObject(ue.World, "World", "GameState");
        if (!Mem.IsUserPtr(state) || !ue.IsA(state, "InGameGameState")) return 0;
        ulong manager = ue.ReadObject(state, "InGameGameState", "SurvivalModeManagerComponent");
        ulong settings = ue.ReadObject(manager, "SurvivalModeManagerComponent", "GameModeSettings");
        return Mem.IsUserPtr(settings) && ue.IsA(settings, "SurvivalGameModeSettings") ? settings : 0;
    }

    /// <summary>Throws (unavailable) when any of the named properties is missing in this game version.</summary>
    public static void Require(UnrealEngine ue, string className, params string[] properties)
    {
        foreach (var p in properties) ue.Offset(className, p);
    }

    /// <summary>
    /// Offset (from the owning object) of <paramref name="field"/> inside the struct property <paramref name="structProperty"/>,
    /// taking the struct's name from the reflected property and checking that T matches the field.
    /// </summary>
    public static int NestedOffset<T>(UnrealEngine ue, string className, string structProperty, string field) where T : unmanaged
    {
        var p = ue.FindProperty(className, structProperty) ?? throw new KeyNotFoundException($"{className}.{structProperty} not found in this game version.");
        if (p.Type != "StructProperty" || p.Detail == null) throw new InvalidOperationException($"{className}.{structProperty} is {p.TypeText}, not a struct.");
        return p.Offset + ue.CheckedOffset<T>(p.Detail, field);
    }
}

/// <summary>
/// Overrides one float property on one object and remembers the game's value so it can be put back.
/// The capture belongs to (object, World): a new world (save load, new session) invalidates it even if an object
/// happens to be allocated at the same address.
/// </summary>
internal sealed class FloatHold(string className, string property)
{
    private ulong _object, _world;
    private float _original;

    public void Set(UnrealEngine ue, ulong obj, float value)
    {
        if (!Mem.IsUserPtr(obj)) return;
        ulong world = ue.World;
        if (obj != _object || world != _world) { _object = obj; _world = world; _original = ue.Read<float>(obj, className, property); }
        if (ue.Read<float>(obj, className, property) != value) ue.Write(obj, className, property, value);
    }

    /// <summary>Puts the original back if <paramref name="current"/> is still the object we changed (an old pawn may be freed).</summary>
    public void Restore(UnrealEngine ue, ulong current)
    {
        if (_object != 0 && _object == current && ue.World == _world) ue.Write(_object, className, property, _original);
        _object = 0;
    }

    /// <summary>Drops the capture (game exited). Touches no game memory.</summary>
    public void Forget() { _object = 0; _world = 0; _original = 0; }
}

/// <summary>Overrides one (bitfield-aware) bool property on one object and remembers the game's value (per object and World, see <see cref="FloatHold"/>).</summary>
internal sealed class BoolHold(string className, string property)
{
    private ulong _object, _world;
    private bool _original;

    public void Set(UnrealEngine ue, ulong obj, bool value)
    {
        if (!Mem.IsUserPtr(obj)) return;
        ulong world = ue.World;
        if (obj != _object || world != _world) { _object = obj; _world = world; _original = ue.ReadBool(obj, className, property); }
        // Write only on change: the byte is shared with other flags the game may be updating.
        if (ue.ReadBool(obj, className, property) != value) ue.WriteBool(obj, className, property, value);
    }

    public void Restore(UnrealEngine ue, ulong current)
    {
        if (_object != 0 && _object == current && ue.World == _world && ue.ReadBool(_object, className, property) != _original)
            ue.WriteBool(_object, className, property, _original);
        _object = 0;
    }

    /// <summary>Drops the capture (game exited). Touches no game memory.</summary>
    public void Forget() { _object = 0; _world = 0; _original = false; }
}
