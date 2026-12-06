namespace G2.Cheats.World;

/// <summary>Tier 1: CalendarComponent.TimeMultiplier = original × Value (the day/night clock rate; shared through DayClock).</summary>
public sealed class TimePassSpeed : Cheat
{
    public override string Id => "time_pass_speed";

    public override void Initialize() => DayClock.Resolve(Unreal);

    public override void Reset() => DayClock.Reset(freeze: false);

    public override void Tick()
    {
        DayClock.Speed = Value;
        DayClock.Sync(Unreal);
    }

    public override void Disable()
    {
        DayClock.Speed = null;
        DayClock.Sync(Unreal);
    }
}
