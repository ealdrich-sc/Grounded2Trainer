using G2.Memory;

namespace G2.Cheats.Inventory;

/// <summary>
/// Tier 1 (action): writes Item.StackSize of the item in inventory slot 0 (lowest Item.InventorySlot) of the pawn's InventoryComponent.
/// The value is clamped to the item's maximum stack, computed the way the game's Item::GetMaxStackSize does it:
/// 1 when the item row cannot stack (uses power, has durability, can spoil), otherwise
/// GlobalItemData.StackSizes[row.StackSizeTag] + party stack-upgrade tier for that tag × GlobalItemData.ItemStackBonusPerTier.
/// Items whose maximum is 1 (tools, armour, ...) are refused. StackSizes is read live, so while edit_max_carry_capacity
/// is On (it raises those map values in place) its raised maximum is the limit.
/// Not replicated: one hard-coded "never stacks" tag in the game's CanStack check; such items normally map to 1 anyway.
/// </summary>
public sealed class EditItemAmount : Cheat
{
    public override string Id => "edit_item_amount";
    private int _items, _slot, _stack, _handle, _handleTable, _handleRow;
    private int _stackTag, _usesPowerOffset, _durability, _spoilState, _bonusPerTier, _upgrades, _upgradeSize, _upgradeTag, _upgradeTier;
    private byte _usesPowerMask;
    private ulong _stackSizes, _globals;

    public override void Initialize()
    {
        var u = Unreal;
        u.Offset("SurvivalCharacter", "InventoryComponent");
        _items = u.Offset("InventoryComponent", "Items");
        _slot = u.CheckedOffset<int>("Item", "InventorySlot");
        _stack = u.CheckedOffset<int>("Item", "StackSize");
        _handle = u.Offset("Item", "ItemDataRowHandle");
        _handleTable = u.CheckedOffset<ulong>("DataTableRowHandle", "DataTable");
        _handleRow = u.CheckedOffset<ulong>("DataTableRowHandle", "RowName");

        _stackTag = u.CheckedOffset<ulong>("BaseItemData", "StackSizeTag");
        var power = u.FindProperty("BaseItemData", "PowerData") ?? throw new KeyNotFoundException("BaseItemData.PowerData not found in this game version.");
        var usesPower = u.FindProperty(power.Detail ?? "ItemPowerData", "UsesPower") ?? throw new KeyNotFoundException("ItemPowerData.UsesPower not found in this game version.");
        (_usesPowerOffset, _usesPowerMask) = (power.Offset + usesPower.Offset, usesPower.BoolMask);
        _durability = NestedOffset<float>("BaseItemData", "EquippableData", "Durability");
        _spoilState = NestedOffset<byte>("BaseItemData", "SpoilData", "SpoilState");

        _globals = u.FindInstances("GlobalItemData").FirstOrDefault();
        if (_globals == 0) throw new InvalidOperationException("GlobalItemData not found.");
        _stackSizes = _globals + (ulong)InventoryShared.TagIntMapOffset(u, "GlobalItemData", "StackSizes");
        _bonusPerTier = u.CheckedOffset<int>("GlobalItemData", "ItemStackBonusPerTier");
        u.Offset("InGameGameState", "PartyComponent");
        _upgrades = u.Offset("PartyComponent", "ItemStackUpgrades");
        _upgradeSize = InventoryShared.StructSize(u, "ItemStackUpgrade");
        _upgradeTag = u.CheckedOffset<ulong>("ItemStackUpgrade", "ItemStackTag");
        _upgradeTier = u.CheckedOffset<int>("ItemStackUpgrade", "Tier");
    }

    public override void Reset() => _stackSizes = _globals = 0;

    public override void Apply()
    {
        var m = Unreal.Memory;
        ulong inventory = Unreal.ReadObject(Unreal.LocalPawn, "SurvivalCharacter", "InventoryComponent");
        if (inventory == 0 || !Unreal.IsA(Unreal.LocalPawn, "SurvivalCharacter") || !Unreal.IsA(inventory, "InventoryComponent"))
            throw new InvalidOperationException("No player inventory (not in game?).");
        ulong first = 0;
        int best = int.MaxValue;
        foreach (ulong item in Unreal.ReadObjectArray(inventory + (ulong)_items, 512))
        {
            if (item == 0 || !Unreal.IsA(item, "Item")) continue;
            int slot = m.Read<int>(item + (ulong)_slot);
            if (slot >= 0 && slot < best) (best, first) = (slot, item);
        }
        if (first == 0) throw new InvalidOperationException("The inventory is empty.");
        if (m.Read<int>(first + (ulong)_stack) < 1) throw new InvalidOperationException("The first item has no stack count.");
        int max = MaxStack(first);
        if (max <= 1) throw new InvalidOperationException("The first item does not stack (its maximum is 1).");
        m.Write(first + (ulong)_stack, (int)Math.Clamp(Value, 1, Math.Min(max, 9999)));
    }

    /// <summary>The item's maximum stack size as the game computes it (see class comment).</summary>
    private int MaxStack(ulong item)
    {
        var m = Unreal.Memory;
        ulong table = m.ReadPtr(item + (ulong)(_handle + _handleTable));
        ulong rowName = m.Read<ulong>(item + (ulong)(_handle + _handleRow));
        if (!Mem.IsUserPtr(table) || !Unreal.IsA(table, "DataTable")) throw new InvalidOperationException("The first item has no item data table.");
        ulong rowStruct = Unreal.ReadObject(table, "DataTable", "RowStruct");
        if (!Unreal.ClassDerivesFrom(rowStruct, "BaseItemData")) throw new InvalidOperationException("The first item's data table is not an item table.");
        ulong row = InventoryShared.FindRow(Unreal, table, rowName);
        if (!Mem.IsUserPtr(row)) throw new InvalidOperationException("The first item's data row was not found.");

        // CanStack: power users, items with durability and spoilable items never stack.
        if ((m.Read<byte>(row + (ulong)_usesPowerOffset) & _usesPowerMask) != 0) return 1;
        if (m.Read<float>(row + (ulong)_durability) > 0) return 1;
        if (m.Read<byte>(row + (ulong)_spoilState) != 0) return 1;

        ulong tag = m.Read<ulong>(row + (ulong)_stackTag);
        int max = 0;
        foreach (ulong e in InventoryShared.MapElements(m, _stackSizes, 0x14, 256)) // pair {GameplayTag 8, int 4} + hash 8
            if (m.Read<ulong>(e) == tag) { max = m.Read<int>(e + 8); break; }

        ulong party = InventoryShared.PartyComponent(Unreal);
        if (party != 0)
        {
            ulong data = m.ReadPtr(party + (ulong)_upgrades);
            int num = m.Read<int>(party + (ulong)_upgrades + 8);
            for (int i = 0; num is > 0 and <= 64 && i < num; i++)
            {
                ulong e = data + (ulong)(i * _upgradeSize);
                if (m.Read<ulong>(e + (ulong)_upgradeTag) != tag) continue;
                int tier = m.Read<int>(e + (ulong)_upgradeTier);
                if (tier is > 0 and <= 100) max += tier * m.Read<int>(_globals + (ulong)_bonusPerTier);
                break;
            }
        }
        return max;
    }

    private int NestedOffset<T>(string className, string structProperty, string field) where T : unmanaged
    {
        var p = Unreal.FindProperty(className, structProperty) ?? throw new KeyNotFoundException($"{className}.{structProperty} not found in this game version.");
        if (p.Detail == null) throw new InvalidOperationException($"{className}.{structProperty} is not a struct.");
        return p.Offset + Unreal.CheckedOffset<T>(p.Detail, field);
    }
}
