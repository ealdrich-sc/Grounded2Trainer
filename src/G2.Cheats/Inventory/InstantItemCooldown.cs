using G2.Memory;

namespace G2.Cheats.Inventory;

/// <summary>
/// Tier 1: clamps SurvivalPlayerController.ItemUseCooldownRemaining (the shared consumable/item-use cooldown) to a
/// tiny positive value, so the game's own tick ends it on the next frame and still fires OnItemUseCooldownEnd.
/// </summary>
public sealed class InstantItemCooldown : Cheat
{
    public override string Id => "instant_item_cooldown";
    private int _remaining;
    private const float Tiny = 0.001f;

    public override void Initialize() => _remaining = Unreal.CheckedOffset<float>("SurvivalPlayerController", "ItemUseCooldownRemaining");

    public override void Tick()
    {
        ulong pc = Unreal.PlayerController;
        if (pc == 0 || !Unreal.IsA(pc, "SurvivalPlayerController")) return;
        float left = Unreal.Memory.Read<float>(pc + (ulong)_remaining);
        if (left > Tiny && left < 3600f) Unreal.Memory.Write(pc + (ulong)_remaining, Tiny);
    }
}
