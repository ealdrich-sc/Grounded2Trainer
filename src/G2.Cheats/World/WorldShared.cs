using G2.Memory;
using G2.Unreal;
using Iced.Intel;

namespace G2.Cheats.World;

/// <summary>UE5 FVector (three doubles).</summary>
public readonly record struct Vec3(double X, double Y, double Z);

/// <summary>
/// Holds one float property at "original transformed by the option's value" and can put the original back.
/// The original is re-captured when the object changes (respawn, level load) or the game itself writes a new value.
/// </summary>
internal sealed class FloatOverride(string className, string property)
{
    private ulong _obj;
    private float _original, _written;

    public void Apply(UnrealEngine u, ulong obj, Func<float, float> compute)
    {
        if (!Mem.IsUserPtr(obj)) return;
        float current = u.Read<float>(obj, className, property);
        if (obj != _obj || current != _written) { _obj = obj; _original = current; }
        float want = compute(_original);
        if (current != want) u.Write(obj, className, property, want);
        _written = want;
    }

    /// <summary>Restores the original on <paramref name="currentObj"/> if it is still the object we changed.</summary>
    public void Restore(UnrealEngine u, ulong currentObj)
    {
        if (_obj != 0 && currentObj == _obj && u.Read<float>(_obj, className, property) == _written)
            u.Write(_obj, className, property, _original);
        _obj = 0;
    }

    /// <summary>Drops the captured object and original (game exited). Touches no game memory.</summary>
    public void Forget() { _obj = 0; _original = _written = 0; }
}

/// <summary>Shared lookups for the world/movement cheats.</summary>
internal static class WorldChain
{
    /// <summary>The pawn's CharacterMovementComponent, or 0 when the pawn is not a Character (spectator, vehicle, cutscene pawn).</summary>
    public static ulong Movement(UnrealEngine u, ulong pawn)
    {
        if (!Mem.IsUserPtr(pawn) || !u.IsA(pawn, "Character")) return 0;
        ulong cmc = u.ReadObject(pawn, "Character", "CharacterMovement");
        return Mem.IsUserPtr(cmc) && u.IsA(cmc, "CharacterMovementComponent") ? cmc : 0;
    }

    public static ulong WorldSettings(UnrealEngine u)
    {
        ulong level = u.ReadObject(u.World, "World", "PersistentLevel");
        return u.ReadObject(level, "Level", "WorldSettings");
    }
}

/// <summary>
/// Day/night clock shared by freeze_daytime and time_pass_speed: both drive CalendarComponent.TimeMultiplier
/// (CalendarComponent::TickComponent does CurrentTime += dt * GameToRealTimeRatio * TimeMultiplier * mode factor).
/// Freeze wins over speed; the game's own value comes back when both are off.
/// </summary>
internal static class DayClock
{
    public static bool Frozen;
    public static double? Speed;
    private static readonly FloatOverride Multiplier = new("CalendarComponent", "TimeMultiplier");
    private static ulong _stateChecked;
    private static bool _stateOk;

    /// <summary>
    /// Called from each clock cheat's Cheat.Reset (game exited / before attach): drops that cheat's request and, once
    /// neither is left, forgets the captured original and cached address. Clearing only when the last user leaves keeps
    /// the host's per-cheat "Disable, Reset" sequence on shutdown from losing the original the other cheat still restores.
    /// Idempotent; touches no game memory.
    /// </summary>
    public static void Reset(bool freeze)
    {
        if (freeze) Frozen = false; else Speed = null;
        if (Frozen || Speed is not null) return;
        Multiplier.Forget();
        _stateChecked = 0;
        _stateOk = false;
    }

    public static void Resolve(UnrealEngine u)
    {
        u.Offset("World", "GameState");
        u.Offset("SurvivalGameState", "CalendarComponent");
        u.Offset("CalendarComponent", "TimeMultiplier");
    }

    public static ulong Calendar(UnrealEngine u)
    {
        ulong gs = u.ReadObject(u.World, "World", "GameState");
        if (gs == 0) return 0;
        if (gs != _stateChecked) { _stateChecked = gs; _stateOk = u.IsA(gs, "SurvivalGameState"); }
        return _stateOk ? u.ReadObject(gs, "SurvivalGameState", "CalendarComponent") : 0;
    }

    public static void Sync(UnrealEngine u)
    {
        ulong calendar = Calendar(u);
        if (!Frozen && Speed is null) { Multiplier.Restore(u, calendar); return; }
        Multiplier.Apply(u, calendar, original => Frozen ? 0f : (float)(original * Speed!.Value));
    }
}

/// <summary>
/// The one owner of a bool "takes fall damage" flag that several options hold off at the same time (each holder is a bit).
/// The first hold on a pawn records the original; the flag comes back only when the last holder releases, only if the
/// original was true and the flag still reads false (nobody else, e.g. the game, wrote it back meanwhile).
/// Pure logic over read/write delegates so it can be tested; the game binding is <see cref="FallDamage"/>.
/// </summary>
internal sealed class FallDamageOwner
{
    private ulong _pawn;
    private bool _original;
    private int _holders;

    /// <summary>Holders currently registered (for tests and diagnostics).</summary>
    public int Holders => _holders;

    /// <summary>Adds <paramref name="who"/> as a holder on <paramref name="pawn"/> and clears the flag when it reads true.
    /// A different pawn than the one held (respawn, level load) starts over: its original is recorded, old holders dropped.</summary>
    public void Hold(ulong pawn, int who, Func<bool> read, Action<bool> write)
    {
        if (pawn != _pawn)
        {
            _pawn = pawn;
            _original = read();
            _holders = 0;
        }
        _holders |= who;
        if (read()) write(false);
    }

    /// <summary>Removes <paramref name="who"/>; the last holder to leave puts the original back (see the class summary).
    /// Ignored for another pawn or when <paramref name="who"/> is not holding.</summary>
    public void Release(ulong pawn, int who, Func<bool> read, Action<bool> write)
    {
        if (pawn == 0 || pawn != _pawn || (_holders & who) == 0) return;
        _holders &= ~who;
        if (_holders != 0) return;
        bool restore = _original && !read();
        _pawn = 0; // the next hold re-captures, as the No Fall Damage option always did when switched on again
        if (restore) write(true);
    }

    /// <summary>Drops <paramref name="who"/> without touching the game; once no holder is left, forgets the pawn and original.</summary>
    public void Forget(int who)
    {
        _holders &= ~who;
        if (_holders != 0) return;
        _pawn = 0;
        _original = false;
    }
}

/// <summary>
/// SurvivalCharacter.bTakeFallDamage, shared by no_fall_damage and the waypoint arrival through one <see cref="FallDamageOwner"/>,
/// so switching No Fall Damage on or off during an arrival neither captures the arrival's false as the original nor turns
/// fall damage back on mid-drop.
/// </summary>
internal static class FallDamage
{
    public const int NoFallDamage = 1, Arrival = 2;
    private static readonly FallDamageOwner Owner = new();

    public static void Hold(UnrealEngine u, ulong pawn, int who) => Owner.Hold(pawn, who, () => Read(u, pawn), v => Write(u, pawn, v));

    public static void Release(UnrealEngine u, ulong pawn, int who) => Owner.Release(pawn, who, () => Read(u, pawn), v => Write(u, pawn, v));

    /// <summary>Called from each holder's Cheat.Reset (game exited / before attach), like <see cref="DayClock.Reset"/>:
    /// drops that holder and forgets the pawn and original once none is left. Idempotent; touches no game memory.</summary>
    public static void Forget(int who) => Owner.Forget(who);

    private static bool Read(UnrealEngine u, ulong pawn) => u.ReadBool(pawn, "SurvivalCharacter", "bTakeFallDamage");

    private static void Write(UnrealEngine u, ulong pawn, bool value) => u.WriteBool(pawn, "SurvivalCharacter", "bTakeFallDamage", value);
}

/// <summary>
/// Player position for save_location / teleport / undo_teleport. Slots live in trainer memory only.
/// Position = the root (capsule) component: RelativeLocation (the root has no parent, so it is the world
/// location) plus the unreflected ComponentToWorld translation, whose offset is read from the code of
/// SceneComponent.K2_GetComponentLocation at runtime. Both must be written or the next movement update
/// (which starts from ComponentToWorld) puts the player back.
/// </summary>
internal static class PlayerLocation
{
    public static readonly Dictionary<int, Vec3> Slots = new();
    public static Vec3? UndoPoint;
    /// <summary>Lift added on arrival so the movement component sees no floor, starts falling and refreshes
    /// the mesh/camera/physics transforms instead of leaving them at the old spot until the player moves.</summary>
    private const double ArrivalLift = 20;
    /// <summary>Largest distance (cm) accepted between RelativeLocation and the ComponentToWorld translation of the unattached root.</summary>
    private const double MatchTolerance = 1.0;
    private static int _worldTranslation = -1;

    /// <summary>Forgets the derived ComponentToWorld offset (game exited); slots are positions, not addresses, and are kept.
    /// Called by every location cheat; idempotent, touches no game memory.</summary>
    public static void Reset() => _worldTranslation = -1;

    public static void Resolve(CheatContext c)
    {
        var u = c.Unreal;
        u.Offset("Actor", "RootComponent");
        u.Offset("SceneComponent", "AttachParent");
        int relative = u.Offset("SceneComponent", "RelativeLocation");
        u.Offset("Character", "CharacterMovement");
        u.Offset("MovementComponent", "Velocity");
        if (_worldTranslation > 0) return;

        ulong scene = u.FindStruct("SceneComponent");
        var fn = u.GetFunctions(scene).FirstOrDefault(f => f.Name == "K2_GetComponentLocation");
        if (fn == null || fn.Native == 0) throw new InvalidOperationException("SceneComponent.K2_GetComponentLocation code not found.");
        byte[] code = c.Process.ReadBytes(fn.Native, 96) ?? throw new InvalidOperationException("Cannot read K2_GetComponentLocation code.");
        var decoder = Iced.Intel.Decoder.Create(64, new ByteArrayCodeReader(code));
        decoder.IP = fn.Native;
        for (int i = 0; i < 24; i++)
        {
            var ins = decoder.Decode();
            if (ins.Mnemonic == Mnemonic.Ret || ins.IsInvalid) break;
            // First 16-byte load from the component (this = rcx) is ComponentToWorld.Translation.X/Y.
            if (ins.Op1Kind == OpKind.Memory && ins.MemoryBase == Register.RCX && ins.Op0Register.IsXMM()
                && (int)ins.MemoryDisplacement64 > relative)
            {
                _worldTranslation = (int)ins.MemoryDisplacement64;
                return;
            }
        }
        throw new InvalidOperationException("ComponentToWorld offset not recognised in K2_GetComponentLocation.");
    }

    /// <summary>The local player's root component, or throws a readable message.</summary>
    private static ulong Root(UnrealEngine u, out ulong pawn)
    {
        pawn = u.LocalPawn;
        if (pawn == 0) throw new InvalidOperationException("No player in the world.");
        ulong root = u.ReadObject(pawn, "Actor", "RootComponent");
        if (root == 0) throw new InvalidOperationException("Player has no root component.");
        if (u.ReadObject(root, "SceneComponent", "AttachParent") != 0)
            throw new InvalidOperationException("Player is attached to something (mounted/seated); detach first.");
        return root;
    }

    /// <summary>
    /// Reads the ComponentToWorld translation and checks it against RelativeLocation: the root has no attach parent,
    /// so both must hold the same point. A mismatch means the derived offset is wrong (rotation, scale, another field).
    /// </summary>
    private static Vec3 VerifiedWorldTranslation(UnrealEngine u, ulong root)
    {
        if (_worldTranslation <= 0) throw new InvalidOperationException("ComponentToWorld offset not resolved.");
        if (!u.Memory.TryRead<Vec3>(root + (ulong)_worldTranslation, out var world))
            throw new InvalidOperationException("Cannot read the player's world location.");
        var relative = u.Read<Vec3>(root, "SceneComponent", "RelativeLocation");
        double dx = world.X - relative.X, dy = world.Y - relative.Y, dz = world.Z - relative.Z;
        double distance = Math.Sqrt(dx * dx + dy * dy + dz * dz);
        if (!double.IsFinite(distance) || distance > MatchTolerance)
            throw new InvalidOperationException("Player world location does not match RelativeLocation (ComponentToWorld offset not recognised); nothing was written.");
        return world;
    }

    public static Vec3 Get(UnrealEngine u)
    {
        ulong root = Root(u, out _);
        return VerifiedWorldTranslation(u, root);
    }

    /// <summary>Moves the capsule centre to <paramref name="target"/> plus <see cref="ArrivalLift"/> and clears the velocity, only
    /// when the local pawn is still <paramref name="expectedPawn"/>; checked on the same read the root is resolved from, so nothing
    /// is written to a pawn that replaced it. Returns the position written.</summary>
    public static Vec3 Set(UnrealEngine u, ulong expectedPawn, Vec3 target)
    {
        ulong root = Root(u, out ulong pawn);
        if (pawn != expectedPawn) throw new InvalidOperationException("The player changed or disappeared.");
        VerifiedWorldTranslation(u, root);
        var v = target with { Z = target.Z + ArrivalLift };
        u.Write(root, "SceneComponent", "RelativeLocation", v);
        u.Memory.Write(root + (ulong)_worldTranslation, v);
        ulong cmc = WorldChain.Movement(u, pawn);
        if (cmc != 0) u.Write(cmc, "MovementComponent", "Velocity", default(Vec3)); // no carried fall speed
        return v;
    }

    public static int Slot(double value) => (int)Math.Clamp(Math.Round(value), 1, 9);
}
