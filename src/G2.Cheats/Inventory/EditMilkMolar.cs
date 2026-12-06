using G2.Memory;

namespace G2.Cheats.Inventory;

/// <summary>
/// Tier 1: Milk Molars = personal upgrade points. The game shows PartyComponent.PersonalUpgradePoints minus what the
/// local player spent (sum over PlayerUpgradeComponent.PlayerUpgrades of each bought tier's cost from
/// Table_PlayerUpgrades: CustomCost when set, else BaseCost + tier), so we hold the total at Value + spent.
/// </summary>
public sealed class EditMilkMolar : Cheat
{
    public override string Id => "edit_milk_molar";
    private int _points, _upgrades, _upgradeSize, _tierField, _baseCost, _tiers, _tierSize, _customCost;
    private ulong _table;
    private readonly Dictionary<ulong, ulong> _rows = new();

    public override void Initialize()
    {
        Unreal.Offset("InGameGameState", "PartyComponent");
        _points = Unreal.CheckedOffset<int>("PartyComponent", "PersonalUpgradePoints");
        _upgrades = Unreal.Offset("PlayerUpgradeComponent", "PlayerUpgrades");
        Unreal.Offset("SurvivalPlayerState", "PlayerUpgradeComponent");
        _upgradeSize = InventoryShared.StructSize(Unreal, "PlayerUpgrade");
        _tierField = Unreal.CheckedOffset<int>("PlayerUpgrade", "Tier");
        _baseCost = Unreal.CheckedOffset<int>("PlayerUpgradeData", "BaseCost");
        _tiers = InventoryShared.FieldOffset(Unreal, "PlayerUpgradeData", "Tiers");
        _tierSize = InventoryShared.StructSize(Unreal, "PlayerUpgradeTier");
        var customCost = Unreal.FindProperty("PlayerUpgradeTier", "CustomCost") ?? throw new KeyNotFoundException("PlayerUpgradeTier.CustomCost not found in this game version.");
        if (customCost.Type != "OptionalProperty" || customCost.Detail != "IntProperty" || customCost.ElementSize < 5) // TOptional<int>: int value, then bool IsSet
            throw new InvalidOperationException($"PlayerUpgradeTier.CustomCost is {customCost.TypeText} ({customCost.ElementSize} bytes), not an optional int.");
        _customCost = customCost.Offset;
        ulong globals = Unreal.FindInstances("GlobalTableData").FirstOrDefault();
        _table = Unreal.ReadObject(globals, "GlobalTableData", "PlayerUpgradesTable");
        if (_table == 0 || !Unreal.IsA(_table, "DataTable")) throw new InvalidOperationException("GlobalTableData.PlayerUpgradesTable not found.");
    }

    public override void Reset()
    {
        _rows.Clear();
        _table = 0;
    }

    public override void Tick()
    {
        var m = Unreal.Memory;
        ulong party = InventoryShared.PartyComponent(Unreal);
        ulong state = Unreal.ReadObject(Unreal.PlayerController, "Controller", "PlayerState");
        ulong upgrades = Unreal.ReadObject(state, "SurvivalPlayerState", "PlayerUpgradeComponent");
        if (party == 0 || upgrades == 0 || !Unreal.IsA(upgrades, "PlayerUpgradeComponent") || Unreal.IsA(upgrades, "PlayerBuggyUpgradeComponent")) return;

        ulong data = m.ReadPtr(upgrades + (ulong)_upgrades);
        int num = m.Read<int>(upgrades + (ulong)_upgrades + 8);
        if (num < 0 || num > 256) return;
        long spent = 0;
        for (int i = 0; i < num; i++)
        {
            ulong e = data + (ulong)(i * _upgradeSize);
            int tier = m.Read<int>(e + (ulong)_tierField);
            ulong name = m.Read<ulong>(e);
            if (!_rows.TryGetValue(name, out ulong row) && (row = InventoryShared.FindRow(Unreal, _table, name)) != 0) _rows[name] = row;
            if (tier is < 0 or > 100 || !Mem.IsUserPtr(row)) return; // unexpected data; write nothing
            int baseCost = m.Read<int>(row + (ulong)_baseCost);
            ulong tiers = m.ReadPtr(row + (ulong)_tiers);
            int tierCount = m.Read<int>(row + (ulong)_tiers + 8);
            for (int t = 1; t <= tier; t++)
            {
                if (tierCount < t - 1) continue; // the game charges nothing here
                ulong te = tiers + (ulong)((t - 1) * _tierSize);
                bool custom = t - 1 < tierCount && m.Read<byte>(te + (ulong)_customCost + 4) != 0; // TOptional<int>: value, then IsSet
                spent += custom ? m.Read<int>(te + (ulong)_customCost) : baseCost + t;
            }
        }
        int want = (int)Math.Clamp(Value + spent, 0, 999_999_999);
        if (m.Read<int>(party + (ulong)_points) != want) m.Write(party + (ulong)_points, want);
    }
}
