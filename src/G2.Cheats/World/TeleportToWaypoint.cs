namespace G2.Cheats.World;

/// <summary>
/// Multi-step Action: teleports to the waypoint the player set on the game's map (<see cref="Waypoint"/>), arriving above the
/// top surface from the level's <see cref="ElevationGrid"/> and landing through <see cref="SafeArrival"/>, which then looks for
/// ground under cover. Refused where the grid has no data; the waypoint's own Z is never used, it comes from the same grid.
/// Busy until it lands or gives up; Undo Teleport returns to the start after a success.
/// </summary>
public sealed class TeleportToWaypoint : ArrivalCheat
{
    // ElevationGrid snapshot, cached per World and SurvivalWorldSettings object (a level load replaces both).
    private ulong _gridWorld, _gridSettings;
    private ElevationGrid? _grid;

    public override string Id => "teleport_waypoint";

    /// <summary>Test hook for G2.SelfTest --waypoint-trace --at x y: the next Apply arrives at this X,Y instead of the map waypoint
    /// (Z is unused). Internal, so the trainer cannot set it; used once, and dropped on Reset (attach, game exit).</summary>
    internal static Vec3? TargetOverride;

    public override void Initialize()
    {
        base.Initialize();
        Waypoint.Validate(Unreal);
        ElevationGrid.Validate(Unreal);
    }

    public override void Reset()
    {
        base.Reset();
        TargetOverride = null;
        _gridWorld = _gridSettings = 0;
        _grid = null;
    }

    public override void Apply()
    {
        var given = TargetOverride;
        TargetOverride = null;
        SafeArrival.RefuseWhileActive();
        var target = given ?? Waypoint.FindLocal(Unreal)
            ?? throw new InvalidOperationException("Set a waypoint on the map first (open the map and use Set Waypoint).");
        var world = GameArrivalWorld.Create(Unreal);
        var start = PlayerLocation.Get(Unreal);
        Follow(StartArrival(Grid(), world, start, target));
    }

    /// <summary>Looks the target up in the grid and begins the arrival. Throws before anything is written when the grid has no
    /// height there, and with everything restored when the first teleport is refused.</summary>
    internal static SafeArrival StartArrival(ElevationGrid? grid, IArrivalWorld world, Vec3 start, Vec3 target)
    {
        if (grid == null) throw new InvalidOperationException("This level has no readable elevation data, so there is no safe height to arrive at.");
        if (grid.TopAt(target.X, target.Y) is not { } top || grid.GroundReference(target.X, target.Y, SafeArrival.GroundRadiusCells) is not { } groundRef)
            throw new InvalidOperationException("That spot is outside the mapped area; pick a spot inside the yard.");
        var arrival = new SafeArrival(world, start, target.X, target.Y, top, groundRef);
        arrival.Begin();
        return arrival;
    }

    /// <summary>The current level's elevation grid, or null when it cannot be read.</summary>
    private ElevationGrid? Grid()
    {
        ulong world = Unreal.World;
        ulong settings = WorldChain.WorldSettings(Unreal);
        if (_grid == null || world != _gridWorld || settings != _gridSettings) // a failed read is retried next time
        {
            _grid = ElevationGrid.Read(Unreal, settings);
            _gridWorld = world;
            _gridSettings = settings;
        }
        return _grid;
    }
}
