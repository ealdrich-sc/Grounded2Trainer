using G2.Memory;

namespace G2.Cheats.Inventory;

/// <summary>
/// Tier 1: torches burn by adding to Item.PowerUsed until it reaches the row's PowerData.TotalPowerTimeInHours;
/// we hold PowerUsed at 0 for equipped items whose item row has bIsLightSource.
/// </summary>
public sealed class InfiniteTorchDuration : Cheat
{
    public override string Id => "infinite_torch_duration";
    private int _powerUsed, _handle, _lightOffset;
    private byte _lightMask;
    private readonly Dictionary<(ulong Table, ulong Row), bool> _isLight = new();

    public override void Initialize()
    {
        _powerUsed = Unreal.CheckedOffset<float>("Item", "PowerUsed");
        _handle = Unreal.Offset("Item", "ItemDataRowHandle");
        var light = Unreal.GetStruct("BaseItemData")?.Properties.FirstOrDefault(p => p.Name == "bIsLightSource")
                    ?? throw new KeyNotFoundException("BaseItemData.bIsLightSource not found in this game version.");
        (_lightOffset, _lightMask) = (light.Offset, light.BoolMask);
        Unreal.Offset("SurvivalCharacter", "EquipmentComponent");
    }

    public override void Reset() => _isLight.Clear();

    public override void Tick()
    {
        var m = Unreal.Memory;
        foreach (ulong item in InventoryShared.EquippedItems(Unreal))
        {
            if (m.Read<float>(item + (ulong)_powerUsed) <= 0) continue;
            var key = (m.ReadPtr(item + (ulong)_handle), m.Read<ulong>(item + (ulong)_handle + 8)); // DataTable, RowName
            if (!_isLight.TryGetValue(key, out bool light))
            {
                ulong row = InventoryShared.FindRow(Unreal, key.Item1, key.Item2);
                if (row == 0) continue;
                _isLight[key] = light = (m.Read<byte>(row + (ulong)_lightOffset) & _lightMask) != 0;
            }
            if (light) m.Write(item + (ulong)_powerUsed, 0f);
        }
    }
}
