namespace G2.Cheats.World;

/// <summary>Action: stores the player's root-component world location in slot Value (trainer memory only).</summary>
public sealed class SaveLocation : Cheat
{
    public override string Id => "save_location";

    public override void Initialize() => PlayerLocation.Resolve(Context);

    public override void Reset() => PlayerLocation.Reset();

    public override void Apply()
    {
        SafeArrival.RefuseWhileActive();
        PlayerLocation.Slots[PlayerLocation.Slot(Value)] = PlayerLocation.Get(Unreal);
    }
}
