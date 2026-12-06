using G2.Memory;

namespace G2.Cheats.Inventory;

/// <summary>
/// Tier 1: holds Item.DurabilityRemaining of each equipped item at the highest value seen while On
/// (the true max depends on tier/enhancements and is not a stored property). Items without durability (0) are skipped.
/// </summary>
public sealed class InfiniteEquipmentDurability : Cheat
{
    public override string Id => "infinite_equipment_durability";
    private int _durability, _rowName;
    private readonly Dictionary<ulong, (ulong Row, float Max)> _seen = new();

    public override void Initialize()
    {
        _durability = Unreal.CheckedOffset<float>("Item", "DurabilityRemaining");
        _rowName = Unreal.Offset("Item", "ItemDataRowHandle") + 8; // DataTableRowHandle.RowName
        foreach (string slot in InventoryShared.EquipmentSlots) Unreal.Offset("EquipmentComponent", slot);
        Unreal.Offset("SurvivalCharacter", "EquipmentComponent");
    }

    public override void Reset() => _seen.Clear();

    public override void Enable() => _seen.Clear();

    public override void Tick()
    {
        var m = Unreal.Memory;
        foreach (ulong item in InventoryShared.EquippedItems(Unreal))
        {
            float now = m.Read<float>(item + (ulong)_durability);
            ulong row = m.Read<ulong>(item + (ulong)_rowName);
            if (!_seen.TryGetValue(item, out var s) || s.Row != row) s = (row, 0);
            if (now > s.Max && now < 1_000_000) s.Max = now;
            _seen[item] = s;
            if (s.Max > 0 && now < s.Max) m.Write(item + (ulong)_durability, s.Max);
        }
    }
}
