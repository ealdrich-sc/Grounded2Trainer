using G2.Memory;
using G2.Unreal;

namespace G2.Cheats.World;

/// <summary>
/// Tier 1: Actor.CustomTimeDilation = Value on every non-player Character (creatures, NPCs).
/// The list comes from PersistentLevel's actor array (located at runtime as the TArray whose first element
/// is the WorldSettings actor, an engine invariant) and is rebuilt every few seconds, which is far cheaper
/// than re-reading the whole object table. Every tick re-reads the level (a save load or level change drops the
/// list at once) and every write first checks that the address still holds an object of the class seen at scan time.
/// </summary>
public sealed class AiSpeed : Cheat
{
    private static readonly TimeSpan RescanEvery = TimeSpan.FromSeconds(3);
    /// <summary>Actor -> (class at capture time, game's own value).</summary>
    private readonly Dictionary<ulong, (ulong Class, float Value)> _originals = new();
    private readonly Dictionary<ulong, bool> _classVerdict = new();
    private List<(ulong Actor, ulong Class)> _targets = new();
    private DateTime _lastScan = DateTime.MinValue;
    private int _actorsOffset = -1;
    private int _dilation;
    private ulong _level;

    public override string Id => "ai_speed";

    public override void Initialize()
    {
        Unreal.Offset("World", "PersistentLevel");
        Unreal.Offset("Level", "WorldSettings");
        _dilation = Unreal.CheckedOffset<float>("Actor", "CustomTimeDilation");
    }

    public override void Reset()
    {
        _originals.Clear();
        _classVerdict.Clear();
        _targets = new();
        _lastScan = DateTime.MinValue;
        _actorsOffset = -1;
        _level = 0;
    }

    public override void Enable() => _lastScan = DateTime.MinValue;

    public override void Tick()
    {
        ulong level = CurrentLevel();
        if (level != _level)
        {
            // Save load / level change: every cached address belongs to the old level.
            _targets.Clear();
            _originals.Clear();
            _lastScan = DateTime.MinValue;
        }
        if (DateTime.UtcNow - _lastScan > RescanEvery) { _targets = Scan(level); _lastScan = DateTime.UtcNow; }
        float want = (float)Value;
        foreach (var (a, cls) in _targets)
        {
            if (!StillIs(a, cls)) continue;
            if (!Process.TryRead<float>(a + (ulong)_dilation, out float cur)) continue;
            _originals.TryAdd(a, (cls, cur));
            if (cur != want) Process.Write(a + (ulong)_dilation, want);
        }
    }

    public override void Disable()
    {
        foreach (var (a, cls) in Scan(CurrentLevel()))
            if (_originals.TryGetValue(a, out var original) && original.Class == cls && StillIs(a, cls))
                Process.Write(a + (ulong)_dilation, original.Value);
        _originals.Clear();
        _targets.Clear();
    }

    private ulong CurrentLevel() => Unreal.ReadObject(Unreal.World, "World", "PersistentLevel");

    /// <summary>True when the object at <paramref name="actor"/> still has the class pointer recorded at scan time.</summary>
    private bool StillIs(ulong actor, ulong cls) => Process.ReadPtr(actor + ObjectArray.OffClass) == cls;

    /// <summary>Non-player Characters currently in the persistent level; also drops originals of actors that are gone.</summary>
    private List<(ulong Actor, ulong Class)> Scan(ulong level)
    {
        var result = new List<(ulong Actor, ulong Class)>();
        if (level != _level) { _level = level; _actorsOffset = -1; _originals.Clear(); }
        if (level == 0) return result;
        if (_actorsOffset < 0) _actorsOffset = FindActorsArray(level); // retried while the level is still loading
        if (_actorsOffset < 0) return result;

        ulong localPawn = Unreal.LocalPawn;
        foreach (ulong actor in Unreal.ReadObjectArray(level + (ulong)_actorsOffset, 1_000_000))
        {
            if (actor == 0 || actor == localPawn || !Mem.IsUserPtr(actor)) continue;
            ulong cls = Process.ReadPtr(actor + ObjectArray.OffClass);
            if (cls == 0) continue;
            if (!_classVerdict.TryGetValue(cls, out bool match))
                _classVerdict[cls] = match = Unreal.ClassDerivesFrom(cls, "Character") && !Unreal.ClassDerivesFrom(cls, "SurvivalPlayerCharacter");
            if (match) result.Add((actor, cls));
        }
        var alive = new Dictionary<ulong, ulong>();
        foreach (var (a, c) in result) alive[a] = c;
        foreach (ulong gone in _originals.Where(kv => !alive.TryGetValue(kv.Key, out var c) || c != kv.Value.Class).Select(kv => kv.Key).ToList())
            _originals.Remove(gone);
        return result;
    }

    /// <summary>Offset of ULevel::Actors: a TArray of actors whose element 0 is the level's WorldSettings.</summary>
    private int FindActorsArray(ulong level)
    {
        ulong settings = Unreal.ReadObject(level, "Level", "WorldSettings");
        if (settings == 0) return -1;
        int limit = Unreal.Offset("Level", "WorldSettings");
        for (int off = 0x28; off < limit; off += 8)
        {
            ulong data = Process.ReadPtr(level + (ulong)off);
            int num = Process.Read<int>(level + (ulong)off + 8), max = Process.Read<int>(level + (ulong)off + 12);
            if (num > 0 && num <= max && Mem.IsUserPtr(data) && Process.ReadPtr(data) == settings) return off;
        }
        return -1;
    }
}
