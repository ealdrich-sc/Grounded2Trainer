using G2.Memory;

namespace G2.Cheats.Inventory;

/// <summary>
/// Tier 1: holds ResourceAnalyzerBuilding.PowerReservoir.ChargesStored (float) at MaxPowerCapacity (int; what GetChargeCapacity returns)
/// for every analyzer in the world. The analyzer list comes from a fresh read of the object table, taken when the
/// World changes (save load) and every 30 s; each analyzer is re-checked live before every write.
/// </summary>
public sealed class InfiniteAnalyzerCharges : Cheat
{
    public override string Id => "infinite_analyzer_charges";
    private int _charges, _capacity;
    private List<ulong> _analyzers = new();
    private DateTime _nextScan;
    private ulong _world;

    public override void Initialize()
    {
        var reservoir = Unreal.FindProperty("ResourceAnalyzerBuilding", "PowerReservoir")
                        ?? throw new KeyNotFoundException("ResourceAnalyzerBuilding.PowerReservoir not found in this game version.");
        if (reservoir.Detail == null) throw new InvalidOperationException("ResourceAnalyzerBuilding.PowerReservoir is not a struct.");
        _charges = reservoir.Offset + Unreal.CheckedOffset<float>(reservoir.Detail, "ChargesStored");
        _capacity = Unreal.CheckedOffset<int>("ResourceAnalyzerBuilding", "MaxPowerCapacity");
    }

    public override void Reset()
    {
        _analyzers = new();
        _nextScan = DateTime.MinValue;
        _world = 0;
    }

    public override void Enable() => _nextScan = DateTime.MinValue;

    public override void Tick()
    {
        ulong world = Unreal.World;
        if (world != _world) { _world = world; _analyzers.Clear(); _nextScan = DateTime.MinValue; }
        if (world == 0) return;
        if (DateTime.UtcNow >= _nextScan)
        {
            Unreal.Refresh(); // re-read the object table so destroyed analyzers drop out and new ones appear
            _analyzers = Unreal.FindInstances("ResourceAnalyzerBuilding");
            _nextScan = DateTime.UtcNow.AddSeconds(30);
        }
        var m = Unreal.Memory;
        foreach (ulong a in _analyzers)
        {
            if (!Unreal.IsA(a, "ResourceAnalyzerBuilding")) continue; // live class check: destroyed or reused since the scan
            int capacity = m.Read<int>(a + (ulong)_capacity);
            if (capacity is <= 0 or > 1000) continue;
            if (m.Read<float>(a + (ulong)_charges) < capacity) m.Write(a + (ulong)_charges, (float)capacity);
        }
    }
}
