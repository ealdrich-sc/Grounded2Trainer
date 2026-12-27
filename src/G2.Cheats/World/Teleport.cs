namespace G2.Cheats.World;

/// <summary>Multi-step Action: goes to the position saved in slot Value through a guarded arrival (<see cref="SafeArrival.ToKnownSpot"/>).</summary>
public sealed class Teleport : ArrivalCheat
{
    public override string Id => "teleport";

    public override void Apply()
    {
        SafeArrival.RefuseWhileActive();
        int slot = PlayerLocation.Slot(Value);
        if (!PlayerLocation.Slots.TryGetValue(slot, out var target))
            throw new InvalidOperationException($"Location slot {slot} is empty; use Save Location first.");
        GoToKnownSpot(target, "Teleport", $"slot {slot}", $"Teleported to slot {slot}.");
    }
}
