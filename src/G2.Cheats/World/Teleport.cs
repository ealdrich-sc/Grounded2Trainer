namespace G2.Cheats.World;

/// <summary>Action: writes slot Value into the root component's RelativeLocation and ComponentToWorld translation.</summary>
public sealed class Teleport : Cheat
{
    public override string Id => "teleport";

    public override void Initialize() => PlayerLocation.Resolve(Context);

    public override void Reset() => PlayerLocation.Reset();

    public override void Apply()
    {
        int slot = PlayerLocation.Slot(Value);
        if (!PlayerLocation.Slots.TryGetValue(slot, out var target))
            throw new InvalidOperationException($"Location slot {slot} is empty; use Save Location first.");
        var start = PlayerLocation.Get(Unreal);
        PlayerLocation.Set(Unreal, target);
        PlayerLocation.UndoPoint = start;
    }
}
