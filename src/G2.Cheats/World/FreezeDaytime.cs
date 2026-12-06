namespace G2.Cheats.World;

/// <summary>Tier 1: CalendarComponent.TimeMultiplier = 0 (shared with time_pass_speed through DayClock).</summary>
public sealed class FreezeDaytime : Cheat
{
    public override string Id => "freeze_daytime";

    public override void Initialize() => DayClock.Resolve(Unreal);

    public override void Reset() => DayClock.Reset(freeze: true);

    public override void Enable() => DayClock.Frozen = true;

    public override void Tick() => DayClock.Sync(Unreal);

    public override void Disable()
    {
        DayClock.Frozen = false;
        DayClock.Sync(Unreal);
    }
}
