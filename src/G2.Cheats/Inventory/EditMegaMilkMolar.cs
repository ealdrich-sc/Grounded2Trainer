using G2.Memory;

namespace G2.Cheats.Inventory;

/// <summary>
/// Tier 1: Mega Milk Molars = party upgrade points. The game shows PartyUpgradePoints minus the cost of the
/// bought stack-size tiers (tier n costs n, so a tier-t upgrade has cost t(t+1)/2), so we hold
/// PartyComponent.PartyUpgradePoints at Value + spent to make the remaining balance equal Value.
/// </summary>
public sealed class EditMegaMilkMolar : Cheat
{
    public override string Id => "edit_mega_milk_molar";
    private int _points, _upgrades, _tierField, _elementSize;

    public override void Initialize()
    {
        Unreal.Offset("InGameGameState", "PartyComponent");
        _points = Unreal.CheckedOffset<int>("PartyComponent", "PartyUpgradePoints");
        _upgrades = Unreal.Offset("PartyComponent", "ItemStackUpgrades");
        _tierField = Unreal.CheckedOffset<int>("ItemStackUpgrade", "Tier");
        _elementSize = InventoryShared.StructSize(Unreal, "ItemStackUpgrade");
    }

    public override void Tick()
    {
        var m = Unreal.Memory;
        ulong party = InventoryShared.PartyComponent(Unreal);
        if (party == 0) return;
        ulong data = m.ReadPtr(party + (ulong)_upgrades);
        int num = m.Read<int>(party + (ulong)_upgrades + 8);
        if (num < 0 || num > 64) return;
        long spent = 0;
        for (int i = 0; i < num; i++)
        {
            int tier = m.Read<int>(data + (ulong)(i * _elementSize + _tierField));
            if (tier is < 0 or > 100) return; // not the array we expect; write nothing
            spent += tier * (tier + 1) / 2;
        }
        int want = (int)Math.Clamp(Value + spent, 0, 999_999_999);
        if (m.Read<int>(party + (ulong)_points) != want) m.Write(party + (ulong)_points, want);
    }
}
