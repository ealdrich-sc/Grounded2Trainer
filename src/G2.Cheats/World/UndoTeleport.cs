namespace G2.Cheats.World;

/// <summary>Action: teleports back to where the last teleport started (pressing again goes forward again).</summary>
public sealed class UndoTeleport : Cheat
{
    public override string Id => "undo_teleport";

    public override void Initialize() => PlayerLocation.Resolve(Context);

    public override void Reset() => PlayerLocation.Reset();

    public override void Apply()
    {
        if (PlayerLocation.UndoPoint is not { } back) throw new InvalidOperationException("Nothing to undo yet.");
        var here = PlayerLocation.Get(Unreal);
        PlayerLocation.Set(Unreal, back);
        PlayerLocation.UndoPoint = here;
    }
}
