using G2.Memory;

namespace G2.Cheats.Inventory;

/// <summary>Tier 1: holds PartyComponent.ScienceFound (the party's Raw Science balance) at Value.</summary>
public sealed class EditRawScience : Cheat
{
    public override string Id => "edit_raw_science";
    private int _science;

    public override void Initialize()
    {
        _science = Unreal.CheckedOffset<int>("PartyComponent", "ScienceFound");
        Unreal.Offset("InGameGameState", "PartyComponent");
    }

    public override void Tick()
    {
        ulong party = InventoryShared.PartyComponent(Unreal);
        if (party == 0) return;
        int want = (int)Math.Clamp(Value, 0, 999_999_999);
        if (Unreal.Memory.Read<int>(party + (ulong)_science) != want) Unreal.Memory.Write(party + (ulong)_science, want);
    }
}
