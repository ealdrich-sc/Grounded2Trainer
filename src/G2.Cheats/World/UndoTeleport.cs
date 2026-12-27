namespace G2.Cheats.World;

/// <summary>Multi-step Action: goes back to where the last teleport started (pressing again goes forward again) through a guarded
/// arrival (<see cref="SafeArrival.ToKnownSpot"/>). The undo point changes only on success, so a failed undo can be tried again.</summary>
public sealed class UndoTeleport : ArrivalCheat
{
    public override string Id => "undo_teleport";

    public override void Apply()
    {
        SafeArrival.RefuseWhileActive();
        if (PlayerLocation.UndoPoint is not { } back) throw new InvalidOperationException("Nothing to undo yet.");
        GoToKnownSpot(back, "Undo Teleport", "the previous location", "Returned to the previous location.");
    }
}
