using G2.Memory;

namespace G2.Cheats.Inventory;

/// <summary>
/// Tier 2: raises the max stack size. The item's max stack is looked up from its StackSizeTag in
/// GlobalItemData.StackSizes (TMap of GameplayTag to int) on every call, so while On every stackable entry
/// (original above 1) is set to max(original, Value). Single-item stacks stay 1. Originals are restored on Disable.
/// edit_item_amount reads these map values live as its upper limit, so while this is On it may fill stacks up to the
/// raised maximum; such stacks can remain above the normal maximum after Disable.
/// </summary>
public sealed class EditMaxCarryCapacity : Cheat
{
    public override string Id => "edit_max_carry_capacity";
    private ulong _map;
    private readonly Dictionary<ulong, int> _original = new(); // element address -> original value

    public override void Initialize()
    {
        ulong globals = Unreal.FindInstances("GlobalItemData").FirstOrDefault();
        if (globals == 0) throw new InvalidOperationException("GlobalItemData not found.");
        _map = globals + (ulong)InventoryShared.TagIntMapOffset(Unreal, "GlobalItemData", "StackSizes");
        if (InventoryShared.MapElements(Unreal.Memory, _map, 0x14, 256).Count == 0) throw new InvalidOperationException("GlobalItemData.StackSizes is empty.");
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
            _original[e] = Unreal.Memory.Read<int>(e + 8);
    }

    public override void Tick()
    {
        int want = (int)Math.Clamp(Value, 1, 9999);
        foreach (var (e, original) in _original)
        {
            if (original <= 1) continue;
            int target = Math.Max(original, want);
            if (Unreal.Memory.Read<int>(e + 8) != target) Unreal.Memory.Write(e + 8, target);
        }
    }

    public override void Disable()
    {
        foreach (var (e, original) in _original) Unreal.Memory.Write(e + 8, original);
        _original.Clear();
    }
}
