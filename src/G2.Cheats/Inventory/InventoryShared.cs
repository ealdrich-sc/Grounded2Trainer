using G2.Memory;
using G2.Unreal;

namespace G2.Cheats.Inventory;

/// <summary>Chain walks and container readers shared by the inventory &amp; progress cheats. Read-only.</summary>
internal static class InventoryShared
{
    /// <summary>The live game state's PartyComponent (science, molars, research), or 0 in menus.</summary>
    public static ulong PartyComponent(UnrealEngine ue)
    {
        ulong gameState = ue.ReadObject(ue.World, "World", "GameState");
        if (gameState == 0 || !ue.IsA(gameState, "InGameGameState")) return 0;
        ulong party = ue.ReadObject(gameState, "InGameGameState", "PartyComponent");
        return party != 0 && ue.IsA(party, "PartyComponent") ? party : 0;
    }

    /// <summary>Reads an 8-byte FName and returns it as (index, number) packed into a ulong.</summary>
    public static ulong ReadName(IMemory m, ulong address) => m.Read<ulong>(address);

    /// <summary>
    /// Elements of a TMap/TSet: yields the address of each allocated element's payload (the key/value pair).
    /// <paramref name="elementSize"/> is sizeof(TSetElement) = pair size rounded up + 8 (HashNextId, HashIndex).
    /// </summary>
    public static List<ulong> MapElements(IMemory m, ulong mapAddress, int elementSize, int maxCount = 8192)
    {
        var result = new List<ulong>();
        ulong data = m.ReadPtr(mapAddress);
        int num = m.Read<int>(mapAddress + 0x08);
        if (num <= 0 || num > maxCount || !Mem.IsUserPtr(data)) return result;
        // TBitArray AllocationFlags at +0x10: 4 inline dwords, SecondaryData ptr at +0x20, NumBits +0x28, MaxBits +0x2C.
        int maxBits = m.Read<int>(mapAddress + 0x2C);
        ulong bitsAt = maxBits > 128 ? m.ReadPtr(mapAddress + 0x20) : mapAddress + 0x10;
        var bits = m.ReadBytes(bitsAt, (num + 7) / 8);
        if (bits == null) return result;
        for (int i = 0; i < num; i++)
            if ((bits[i >> 3] & (1 << (i & 7))) != 0) result.Add(data + (ulong)(i * elementSize));
        return result;
    }

    /// <summary>Offset of a TMap&lt;GameplayTag, int32&gt; property (element layout {tag 8, int 4} + hash 8 = 0x14); throws when the type differs.</summary>
    public static int TagIntMapOffset(UnrealEngine ue, string className, string property)
    {
        var p = ue.FindProperty(className, property) ?? throw new KeyNotFoundException($"{className}.{property} not found in this game version.");
        if (p.Type != "MapProperty" || p.Detail != "StructProperty<GameplayTag>, IntProperty")
            throw new InvalidOperationException($"{className}.{property} is {p.TypeText}, not a map of GameplayTag to int.");
        return p.Offset;
    }

    /// <summary>Row memory of a UDataTable row by FName (packed index/number), or 0. RowMap is TMap&lt;FName, uint8*&gt; right after RowStruct.</summary>
    public static ulong FindRow(UnrealEngine ue, ulong dataTable, ulong rowName)
    {
        if (!Mem.IsUserPtr(dataTable)) return 0;
        ulong rowMap = dataTable + (ulong)ue.Offset("DataTable", "RowStruct") + 8;
        foreach (ulong e in MapElements(ue.Memory, rowMap, 0x18, 65536))
            if (ue.Memory.Read<ulong>(e) == rowName) return ue.Memory.ReadPtr(e + 8);
        return 0;
    }

    /// <summary>
    /// Array stride of a reflected struct: UStruct.PropertiesSize rounded up to UStruct.MinAlignment (throws when missing).
    /// MinAlignment follows PropertiesSize; in this build it is a 16-bit field (the next 16 bits hold other data),
    /// so only the low half is used and it must be a power of two up to 16.
    /// </summary>
    public static int StructSize(UnrealEngine ue, string name)
    {
        var s = ue.GetStruct(name) ?? throw new KeyNotFoundException($"Struct {name} not found in this game version.");
        int align = ue.Memory.Read<short>(s.Address + (ulong)ue.Layout.PropertiesSize + 4);
        if (align is < 1 or > 16 || (align & (align - 1)) != 0)
            throw new InvalidOperationException($"Struct {name} alignment reads as {align}; layout not recognised.");
        if (s.Size <= 0) throw new InvalidOperationException($"Struct {name} size reads as {s.Size}.");
        return (s.Size + align - 1) & ~(align - 1);
    }

    /// <summary>Offset of a field inside a reflected struct (throws when missing).</summary>
    public static int FieldOffset(UnrealEngine ue, string structName, string field)
        => ue.GetStruct(structName)?.Properties.FirstOrDefault(p => p.Name == field)?.Offset
           ?? throw new KeyNotFoundException($"{structName}.{field} not found in this game version.");

    /// <summary>The player's equipped items (main/off hand, armor, glider); empty without a pawn.</summary>
    public static List<ulong> EquippedItems(UnrealEngine ue)
    {
        var list = new List<ulong>();
        ulong pawn = ue.LocalPawn;
        ulong equipment = ue.ReadObject(pawn, "SurvivalCharacter", "EquipmentComponent");
        if (equipment == 0 || !ue.IsA(equipment, "EquipmentComponent")) return list;
        foreach (string slot in EquipmentSlots)
        {
            ulong item = ue.ReadObject(equipment, "EquipmentComponent", slot);
            if (item != 0 && ue.IsA(item, "Item")) list.Add(item);
        }
        return list;
    }

    public static readonly string[] EquipmentSlots = { "MainHand", "OffHand", "Head", "Chest", "Arms", "Legs", "Glider" };
}
