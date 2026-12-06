using G2.Memory;

namespace G2.Cheats.Inventory;

/// <summary>
/// Tier 2: research ("brain power") progress is granted per analyzed resource from GlobalItemData.ResearchPoints
/// (TMap of rarity GameplayTag to int, read at grant time). While On every entry is multiplied by 10; restored on Disable.
/// </summary>
public sealed class FastBrainPower : Cheat
{
    public override string Id => "fast_brain_power";
    private const int Multiplier = 10;
    private ulong _map;
    private readonly Dictionary<ulong, int> _original = new();

    public override void Initialize()
    {
        ulong globals = Unreal.FindInstances("GlobalItemData").FirstOrDefault();
        if (globals == 0) throw new InvalidOperationException("GlobalItemData not found.");
        _map = globals + (ulong)InventoryShared.TagIntMapOffset(Unreal, "GlobalItemData", "ResearchPoints");
        if (InventoryShared.MapElements(Unreal.Memory, _map, 0x14, 256).Count == 0) throw new InvalidOperationException("GlobalItemData.ResearchPoints is empty.");
    }

    public override void Reset()
    {
        _map = 0;
        _original.Clear();
    }

    public override void Enable()
    {
        _original.Clear();
        foreach (ulong e in InventoryShared.MapElements(Unreal.Memory, _map, 0x14, 256)) // pair {GameplayTag 8, int 4} + hash 8
        {
            int v = Unreal.Memory.Read<int>(e + 8);
            if (v is > 0 and < 100_000) _original[e] = v;
        }
    }

    public override void Tick()
    {
        foreach (var (e, original) in _original)
            if (Unreal.Memory.Read<int>(e + 8) != original * Multiplier) Unreal.Memory.Write(e + 8, original * Multiplier);
    }

    public override void Disable()
    {
        foreach (var (e, original) in _original) Unreal.Memory.Write(e + 8, original);
        _original.Clear();
    }
}
