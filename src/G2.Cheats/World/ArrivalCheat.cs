namespace G2.Cheats.World;

/// <summary>
/// Base of the location actions that move the player through a <see cref="SafeArrival"/> (Teleport, Undo Teleport, Teleport to
/// Waypoint): busy with progress messages until it lands or gives up. Only one arrival runs at a time across all of them.
/// </summary>
public abstract class ArrivalCheat : Cheat
{
    private SafeArrival? _arrival;

    public override bool Busy => _arrival is { Done: false };

    public override void Initialize()
    {
        PlayerLocation.Resolve(Context);
        GameArrivalWorld.Validate(Unreal);
    }

    public override void Reset()
    {
        PlayerLocation.Reset();
        _arrival = null;
        SafeArrival.ClearActive();
        FallDamage.Forget(FallDamage.Arrival);
    }

    /// <summary>Follows an arrival that has begun until it is done.</summary>
    private protected void Follow(SafeArrival arrival)
    {
        _arrival = arrival;
        Report(arrival.Message);
    }

    /// <summary>Starts a guarded arrival at a capsule position read from the game earlier.</summary>
    private protected void GoToKnownSpot(Vec3 spot, string action, string place, string arrived)
    {
        var arrival = SafeArrival.ToKnownSpot(GameArrivalWorld.Create(Unreal), PlayerLocation.Get(Unreal), spot, action, place, arrived);
        arrival.Begin(); // throws with everything restored when the first teleport is refused
        Follow(arrival);
    }

    public override void Tick()
    {
        if (_arrival is not { } arrival) return;
        arrival.Tick();
        Report(arrival.Message);
        if (arrival.Failed)
        {
            _arrival = null;
            throw new InvalidOperationException(arrival.Message);
        }
    }

    /// <summary>Cancel hook (trainer closing, game exited, or an error): back to the start if possible and restore fall damage.</summary>
    public override void Disable()
    {
        var arrival = _arrival;
        _arrival = null;
        arrival?.Cancel();
    }
}
