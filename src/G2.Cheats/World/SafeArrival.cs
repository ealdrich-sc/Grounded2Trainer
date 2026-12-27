using System.Diagnostics;
using G2.Memory;
using G2.Unreal;

namespace G2.Cheats.World;

/// <summary>CharacterMovementComponent.CurrentFloor as the arrival needs it. FloorDist: capsule bottom to the floor.</summary>
internal readonly record struct FloorInfo(bool Blocking, bool Walkable, bool Penetrating, double ImpactZ, double FloorDist);

/// <summary>CharacterMovementComponent.MovementMode values the arrival distinguishes.</summary>
internal enum ArrivalMovement { None, Walking, Falling, Swimming, Other }

/// <summary>
/// What <see cref="SafeArrival"/> reads and writes. Bound to one pawn when created: every member acts on that pawn and its
/// components only. The game implementation is <see cref="GameArrivalWorld"/>; tests use a fake.
/// </summary>
internal interface IArrivalWorld
{
    /// <summary>Seconds on a monotonic clock.</summary>
    double Now { get; }
    /// <summary>The bound pawn is still the local player's pawn (no death, load or menu since).</summary>
    bool PawnIsCurrent { get; }
    /// <summary>The bound pawn object is still alive as the same kind of object (it may no longer be the local pawn).</summary>
    bool PawnIsAlive { get; }
    /// <summary>Capsule centre in world space.</summary>
    Vec3 GetPosition();
    /// <summary>Teleports the capsule centre to <paramref name="p"/> the way <see cref="PlayerLocation.Set"/> does:
    /// plus its own small arrival lift, with velocity cleared; refuses (throws) when mounted/seated or the pawn changed.
    /// Returns the position written, lift included; reading it back instead could already see the game's next move.</summary>
    Vec3 Teleport(Vec3 p);
    void ZeroVelocity();
    ArrivalMovement Movement { get; }
    FloorInfo Floor { get; }
    double CapsuleHalfHeight { get; }
    /// <summary>Holds SurvivalCharacter.bTakeFallDamage off on the bound pawn through the shared <see cref="FallDamage"/> owner.</summary>
    void HoldFallDamage();
    /// <summary>Lets go of that hold (the owner restores the original once no other option holds it); writes nothing to an object
    /// that is no longer the bound, live pawn.</summary>
    void ReleaseFallDamage();
    /// <summary>Called once on success with the position the arrival started from (Undo Teleport returns there).</summary>
    void SetUndoPoint(Vec3 start);
}

/// <summary>
/// Arrival at a far destination that World Partition has not streamed in yet (there is nothing to stand on at first), in two stages.
/// <para>Stage 1, top landing: HOLD in the air above the top surface while the area loads, DROP and watch the movement mode, go
/// back to HOLD when the player falls below all ground (not loaded yet), VERIFY the floor once walking. The top surface may have
/// no collision (foliage), so any verified floor between it and the ground reference counts.</para>
/// <para>Stage 2, when that floor is far above the ground reference (a canopy, a roof): the area is loaded now, so work down layer
/// by layer. Put the player a little below the current layer's floor, let go, and take the next verified floor as the new layer,
/// until one is near ground level. Always from above, because there can be walkable floors under the real ground. When there is no
/// way further down, go back to the last layer.</para>
/// <para><see cref="ToKnownSpot"/> instead goes to one capsule position read from the game earlier (a saved slot, the undo point):
/// hold there, drop, hold again when the ground is not there yet, finish on a verified landing.</para>
/// On a bad landing or timeout the player goes back to the start. The ways back are short guarded arrivals of their own (hold,
/// drop, wait for a landing). Fall damage is held off until it all ends. Driven by <see cref="Tick"/> about every 50 ms.
/// All comparisons use positions read back from the game, so the lift <see cref="IArrivalWorld.Teleport"/> adds is never counted twice.
/// </summary>
internal sealed class SafeArrival
{
    // ---- tunables (cm and seconds); first guesses, to be tuned against the live game ----

    /// <summary>Height of the hover point's capsule bottom above the top surface.</summary>
    public const double HoverMargin = 150;
    /// <summary>First hold, so the destination cells can start streaming in before the player is let go.</summary>
    public const double InitialHold = 1.5;
    /// <summary>Hold after falling through (ground was not loaded yet) or before the higher retry.</summary>
    public const double HoldRetry = 1.0;
    /// <summary>Walking must last this long without interruption before the floor is checked.</summary>
    public const double SettleTime = 0.3;
    /// <summary>Capsule bottom this far below the ground reference means the ground was not there (stage 1) or there is nothing
    /// under the current layer (stage 2).</summary>
    public const double FallThroughTolerance = 3000;
    /// <summary>Stage 1: horizontal distance from the target that counts as pushed away; handled like falling through. Generous, because
    /// sliding off something during a long fall is normal and a map pick is only roughly placed anyway.</summary>
    public const double DriftLimit = 5000;
    /// <summary>Largest gap between the capsule bottom (less FloorDist) and the floor's impact point for that floor to be under the
    /// player now (a capsule touching a slope meets it a little above its lowest point).</summary>
    public const double FloorMatchTolerance = 60;
    /// <summary>Walking for this long exactly where the last teleport put the player: the game is not moving the
    /// player (paused, map open), so the movement mode and floor are stale.</summary>
    public const double StaleLimit = 5;
    /// <summary>Extra hover height for the one retry after landing inside geometry or on a non-walkable floor.</summary>
    public const double RetryExtraHeight = 300;
    /// <summary>Whole arrival, from the first teleport to the end of stage 2 or the way back to the last layer; a failure's way
    /// back to the start comes on top.</summary>
    public const double Timeout = 75;
    /// <summary>Retries from a higher hover point after a bad floor before giving up.</summary>
    public const int MaxFloorRetries = 1;
    /// <summary>Hold before letting go on a way back (to the start or to the last layer).</summary>
    public const double ReturnHold = 0.5;
    /// <summary>A way back ends after this long even without a confirmed landing.</summary>
    public const double ReturnTimeout = 10;
    /// <summary>On a way back, capsule bottom this far below the known spot means its ground was not there.</summary>
    public const double ReturnFallTolerance = 500;
    /// <summary>At a known spot and on a way back: horizontal distance from the spot that counts as pushed away. Much smaller than
    /// <see cref="DriftLimit"/>, because here the exact spot is known.</summary>
    public const double ReturnDriftLimit = 1000;

    /// <summary>Grid nodes around the target searched for the lowest top-surface value (the ground reference). Measured live:
    /// under a tree, radius 2 gave 1750 for a real floor at -418; radius 3 gave -891.</summary>
    public const int GroundRadiusCells = 3;

    /// <summary>A floor at most this far above the ground reference counts as ground level; from a higher one stage 2 goes on down.</summary>
    public const double LowerSearchThreshold = 1500;
    /// <summary>How far below the current layer's floor the capsule bottom is put, tried in this order (the layer may be thick).</summary>
    public static readonly IReadOnlyList<double> PeelDepths = [400, 1200, 3500];
    /// <summary>A landing must be at least this far below the current layer's floor to be a new layer (else: pushed back up onto it).</summary>
    public const double LayerMinDrop = 200;
    /// <summary>Layers below the stage-1 landing after which stage 2 stops.</summary>
    public const int MaxLayers = 10;
    /// <summary>Hold at each depth.</summary>
    public const double PeelHold = 0.3;
    /// <summary>Stage 2: a player further than this from the target horizontally is no longer at the spot; the next depth is tried.
    /// Sliding off something on the way down (measured live: 5 m, over an unwalkable surface 45 m up) stays well within it.</summary>
    public const double PeelDriftLimit = 5000;
    /// <summary>The attempt at one depth ends this long after the drop without a landing, unless the player is still on the way.</summary>
    public const double PeelAttemptTimeout = 4;
    /// <summary>A falling player who gets <see cref="ProgressDistance"/> further, in any direction, within this time is still on the
    /// way: falling, or sliding along something at constant height before dropping off it.</summary>
    public const double ProgressTime = 0.5;
    /// <summary>Smaller movements are jitter in place (stuck).</summary>
    public const double ProgressDistance = 20;
    /// <summary>A landing further than this from the target horizontally is mentioned in the success message.</summary>
    public const double OffTargetNotice = 200;
    /// <summary>All of stage 2; less when <see cref="Timeout"/> would leave no time for the way back to the last layer.</summary>
    public const double PeelBudget = 35;

    /// <summary>Whole arrival at a known spot, before a failure's way back to the start.</summary>
    public const double KnownSpotTimeout = 18;

    private enum Phase { Idle, Hold, Drop, Done }

    /// <summary>Where the current hold/drop is heading.</summary>
    private enum Leg { Top, Peel, Layer, KnownSpot, Start }

    /// <summary>The arrival in progress, if any; other location actions refuse while it runs.</summary>
    private static SafeArrival? _active;

    private readonly IArrivalWorld _world;
    private readonly Vec3 _start;
    private readonly double _x, _y, _top, _groundRef;

    private Phase _phase = Phase.Idle;
    private Leg _leg = Leg.Top;
    private double _startedAt, _holdUntil, _dropStartedAt, _returnStartedAt;
    private double? _walkingSince;
    /// <summary>Where the current hold aims, and the position the last teleport wrote (with its lift).</summary>
    private Vec3 _hover, _placed;
    private int _fallThroughs, _floorRetries;
    private bool _holdingFallDamage;
    private string _returnReason = "";

    /// <summary>Option name for messages; the known spot's name and success message (<see cref="ToKnownSpot"/>).</summary>
    private string _action = "Teleport to Waypoint", _place = "", _arrived = "";

    // The exact capsule position aimed at: the known spot, or the current layer's verified landing (stage 2).
    private Vec3 _safePoint;

    // Stage 2: the current layer (0 = the stage-1 landing), its floor, the depth being tried and why it stopped there.
    private int _layer, _depth;
    private double _layerFloorZ, _peelDeadline, _progressAt;
    private Vec3 _progressFrom;
    private string _layerNote = "";

    /// <param name="start">Where the player is now; the failure path returns here.</param>
    /// <param name="top">Top surface around (x, y), seen from above (<see cref="ElevationGrid.TopAt"/>).</param>
    /// <param name="groundRef">Estimate of the real ground near (x, y) (<see cref="ElevationGrid.GroundReference"/>).</param>
    public SafeArrival(IArrivalWorld world, Vec3 start, double x, double y, double top, double groundRef)
    {
        _world = world;
        _start = start;
        _x = x;
        _y = y;
        _top = top;
        _groundRef = groundRef;
    }

    /// <summary>
    /// An arrival at <paramref name="spot"/>, a capsule centre read from the game while the player was there, so its floor is known
    /// to be just below. World Partition may have unloaded it since, and another floor may lie further down: only a verified
    /// landing within <see cref="ReturnFallTolerance"/> below the spot counts.
    /// </summary>
    /// <param name="action">Option name, for "... is in progress" and "... cancelled".</param>
    /// <param name="place">What the spot is called in progress messages, e.g. "slot 3".</param>
    /// <param name="arrived">Message on success.</param>
    public static SafeArrival ToKnownSpot(IArrivalWorld world, Vec3 start, Vec3 spot, string action, string place, string arrived) =>
        new(world, start, spot.X, spot.Y, spot.Z, spot.Z) { _leg = Leg.KnownSpot, _safePoint = spot, _action = action, _place = place, _arrived = arrived };

    /// <summary>True from <see cref="Begin"/> until an arrival ends in any way (success, failure, cancel).</summary>
    public static bool Active => _active != null;

    /// <summary>Throws the message every other location action shows while an arrival runs.</summary>
    public static void RefuseWhileActive()
    {
        if (_active is { } running) throw new InvalidOperationException(running._action + " is in progress.");
    }

    /// <summary>Forgets the running arrival (Cheat.Reset). Touches no game memory.</summary>
    public static void ClearActive() => _active = null;

    public bool Done => _phase == Phase.Done;
    public bool Succeeded { get; private set; }
    public bool Failed => Done && !Succeeded;
    /// <summary>Progress while running; the result (or the reason for failing) once done.</summary>
    public string Message { get; private set; } = "";
    /// <summary>Times the player fell through (or drifted away) and was put back on hold; attempts in stage 2 are not counted.</summary>
    public int FallThroughs => _fallThroughs;

    /// <summary>Holds fall damage off and teleports to the hover point. Throws (with everything restored) when that fails.</summary>
    public void Begin()
    {
        if (_phase != Phase.Idle) throw new InvalidOperationException("Arrival already started.");
        if (!_world.PawnIsCurrent) throw new InvalidOperationException("No player in the world.");
        _startedAt = _world.Now;
        _active = this;
        try
        {
            _holdingFallDamage = true;
            _world.HoldFallDamage();
            StartHold(_leg == Leg.KnownSpot ? _safePoint : HoverPoint(0), InitialHold);
        }
        catch
        {
            try { ReleaseFallDamage(); } catch { /* reporting the first error */ }
            End("");
            throw;
        }
        Message = _leg == Leg.KnownSpot ? $"Holding at {_place} while the area loads..." : "Holding above the waypoint while the area loads...";
    }

    /// <summary>Advances the arrival. Never throws: failures end it with <see cref="Failed"/> and a message.</summary>
    public void Tick()
    {
        if (_phase is Phase.Idle or Phase.Done) return;
        try { Step(); }
        catch (Exception ex)
        {
            if (_leg == Leg.Start) FinishReturn(" Going back to the start also failed: " + ex.Message);
            else Fail("Arrival failed: " + ex.Message);
        }
    }

    /// <summary>Stops the arrival (trainer closing, game exit, option reset): straight back to the start when the pawn is still ours
    /// (no waiting for a landing), then restore. Must not assume the game is readable.</summary>
    public void Cancel()
    {
        if (_phase is Phase.Idle or Phase.Done) { _phase = Phase.Done; return; }
        _phase = Phase.Done;
        string message = _action + " cancelled";
        try
        {
            if (_world.PawnIsCurrent)
            {
                _world.Teleport(_start);
                message += "; returned to the start";
            }
        }
        catch (Exception ex) { message += "; going back to the start failed: " + ex.Message; }
        try { ReleaseFallDamage(); } catch { /* game may be gone */ }
        End(message + ".");
    }

    private void Step()
    {
        if (!_world.PawnIsCurrent)
        {
            // Death, load or menu: never write to a new pawn. Restore on the original only if it is still that live object.
            try { ReleaseFallDamage(); } catch { /* best effort */ }
            End(_leg == Leg.Start
                ? _returnReason + " Going back to the start was interrupted: the player changed or disappeared."
                : _action + " cancelled: the player changed or disappeared (death, loading or menu).");
            return;
        }
        double now = _world.Now;
        if (OutOfTime(now)) return;

        if (_phase == Phase.Hold)
        {
            _placed = _world.Teleport(_hover);
            _world.ZeroVelocity();
            if (now >= _holdUntil) StartDrop(now);
        }
        else if (_leg == Leg.Peel) WatchPeel(now);
        else WatchDrop(now);
    }

    /// <summary>Ends the current leg when its time is up; true when it did.</summary>
    private bool OutOfTime(double now)
    {
        switch (_leg)
        {
            case Leg.Top when now - _startedAt > Timeout:
                Fail($"Timed out after {Timeout:0} s waiting to land (the area did not load or there is no ground at the waypoint).");
                return true;
            case Leg.Peel when now >= _peelDeadline:
                ReturnToLayer(now, LimitReached);
                return true;
            case Leg.Layer when now - _returnStartedAt > ReturnTimeout:
                Fail("No ground was found under the cover, and landing back on the last floor was not confirmed.");
                return true;
            case Leg.KnownSpot when now - _startedAt > KnownSpotTimeout:
                Fail($"Timed out after {KnownSpotTimeout:0} s waiting to land at {_place} (the area did not load, or its floor is no longer there).");
                return true;
            case Leg.Start when now - _returnStartedAt > ReturnTimeout:
                FinishReturn(" Returned to the start, but landing there was not confirmed.");
                return true;
            default:
                return false;
        }
    }

    private void StartDrop(double now)
    {
        _phase = Phase.Drop;
        _walkingSince = null;
        _dropStartedAt = _progressAt = now;
        _progressFrom = _placed;
        if (_leg == Leg.Top) Message = "Dropping onto the waypoint...";
        else if (_leg == Leg.KnownSpot) Message = $"Letting go at {_place}...";
        else if (_leg == Leg.Start) Message = _returnReason + " Returning to the start...";
    }

    /// <summary>Everything but stage 2: the game moves the player; watch where it goes.</summary>
    private void WatchDrop(double now)
    {
        var movement = _world.Movement;
        if (movement == ArrivalMovement.None) { _walkingSince = null; return; } // the game itself may hold the player while cells load

        var p = _world.GetPosition();
        double half = _world.CapsuleHalfHeight, bottom = p.Z - half;
        var (tx, ty, lowest) = _leg switch
        {
            Leg.Start => (_start.X, _start.Y, _start.Z - half - ReturnFallTolerance),
            Leg.Layer or Leg.KnownSpot => (_safePoint.X, _safePoint.Y, _safePoint.Z - half - ReturnFallTolerance),
            _ => (_x, _y, _groundRef - FallThroughTolerance),
        };
        double drift = Distance(p, tx, ty);
        bool fellThrough = !double.IsFinite(bottom) || bottom < lowest;
        bool drifted = !double.IsFinite(drift) || drift > (_leg == Leg.Top ? DriftLimit : ReturnDriftLimit);
        const string notLoaded = "Ground not loaded yet";
        string pushedAway = $"Pushed away from {Destination}";

        if (movement is ArrivalMovement.Falling or ArrivalMovement.Swimming)
        {
            _walkingSince = null;
            if (fellThrough || drifted) HoldAgain(drifted ? pushedAway : notLoaded);
            else if (movement == ArrivalMovement.Swimming)
            {
                if (_leg == Leg.Start) FinishReturn(" Returned to the start.");
                else if (_leg == Leg.Layer) SucceedOnLayer(_layerNote);
                else if (_leg == Leg.KnownSpot) Succeed(_arrived);
                else Succeed($"Arrived at waypoint (in water){OffTarget(p)}.");
            }
            return;
        }
        if (movement != ArrivalMovement.Walking) { _walkingSince = null; return; }

        if (!HasMoved(p))
        {
            // Walking exactly where the last teleport put the player: the movement mode and floor are still the ones from before
            // (the game is not ticking movement). Never a landing; give up once it clearly is not going to change.
            if (now - _dropStartedAt >= StaleLimit)
            {
                if (_leg == Leg.Start) FinishReturn(" Returned to the start.");
                else Fail("The game does not seem to be moving the player (paused or the map is open); close the map / unpause and try again.");
            }
            return;
        }
        if (_leg == Leg.Start)
        {
            FinishReturn(" Returned to the start.");
            return;
        }

        _walkingSince ??= now;
        if (now - _walkingSince.Value < SettleTime) return;
        if (fellThrough || drifted)
        {
            HoldAgain(drifted ? pushedAway : notLoaded);
            return;
        }

        string? problem = FloorProblem(bottom, out var floor);
        if (_leg is Leg.Layer or Leg.KnownSpot)
        {
            if (problem == null && _leg == Leg.KnownSpot) Succeed(_arrived);
            else if (problem == null) SucceedOnLayer(_layerNote);
            else HoldAgain($"Landed {problem}");
            return;
        }
        if (problem == null)
        {
            _peelDeadline = Math.Min(now + PeelBudget, _startedAt + Timeout - ReturnTimeout);
            OnLayer(now, p, floor.ImpactZ);
            return;
        }
        if (_floorRetries < MaxFloorRetries)
        {
            _floorRetries++;
            StartHold(HoverPoint(RetryExtraHeight * _floorRetries), HoldRetry);
            Message = $"Landed {problem}; retrying from higher up...";
            return;
        }
        Fail($"Landed {problem} again; the waypoint has no safe place to stand.");
    }

    /// <summary>
    /// The player stands on a verified floor: stage 1's landing (layer 0) or the next one down. Done when it is near ground level or
    /// a limit is reached; otherwise look below it.
    /// </summary>
    private void OnLayer(double now, Vec3 landed, double floorZ)
    {
        _safePoint = landed;
        _layerFloorZ = floorZ;
        if (floorZ <= _groundRef + LowerSearchThreshold) SucceedOnLayer("");
        else if (_layer >= MaxLayers || now >= _peelDeadline) SucceedOnLayer(LimitReached);
        else
        {
            _leg = Leg.Peel;
            _depth = 0;
            StartPeel();
        }
    }

    private void StartPeel()
    {
        StartHold(new Vec3(_x, _y, _layerFloorZ - PeelDepths[_depth] + _world.CapsuleHalfHeight), PeelHold);
        Message = $"Looking for ground under cover (layer {_layer + 1})...";
    }

    private void NextDepth(double now)
    {
        if (++_depth < PeelDepths.Count) StartPeel();
        else ReturnToLayer(now, " (on top of something; no way down through it found)");
    }

    /// <summary>Stage 2, after letting go below the current layer: a verified landing further down is the next layer, water ends the
    /// arrival, falling below all ground means nothing is underneath, and anything else moves on to the next depth.</summary>
    private void WatchPeel(double now)
    {
        var movement = _world.Movement;
        var p = _world.GetPosition();
        if (Distance(p, _progressFrom.X, _progressFrom.Y) >= ProgressDistance || Math.Abs(p.Z - _progressFrom.Z) >= ProgressDistance)
        {
            _progressAt = now;
            _progressFrom = p;
        }

        if (movement != ArrivalMovement.None) // None: the game itself may hold the player; only the attempt's time limit applies
        {
            double bottom = p.Z - _world.CapsuleHalfHeight, drift = Distance(p, _x, _y);
            if (!double.IsFinite(bottom) || !double.IsFinite(drift) || drift > PeelDriftLimit)
            {
                NextDepth(now);
                return;
            }
            if (bottom < _groundRef - FallThroughTolerance)
            {
                ReturnToLayer(now, " (nothing solid found underneath)");
                return;
            }
            if (movement == ArrivalMovement.Swimming)
            {
                Succeed($"Arrived at waypoint (in water under cover){OffTarget(p)}.");
                return;
            }
            if (movement == ArrivalMovement.Walking && HasMoved(p))
            {
                _walkingSince ??= now;
                if (now - _walkingSince.Value < SettleTime) return;
                if (FloorProblem(bottom, out var floor) == null && floor.ImpactZ <= _layerFloorZ - LayerMinDrop)
                {
                    _layer++;
                    OnLayer(now, p, floor.ImpactZ);
                }
                else NextDepth(now);
                return;
            }
        }
        _walkingSince = null;
        bool onTheWay = movement == ArrivalMovement.Falling && now - _progressAt < ProgressTime;
        if (now - _dropStartedAt >= PeelAttemptTimeout && !onTheWay) NextDepth(now);
    }

    /// <summary>No way further down: back to the current layer (Teleport adds the small lift that makes the player land again).</summary>
    private void ReturnToLayer(double now, string note)
    {
        _leg = Leg.Layer;
        _layerNote = note;
        _returnStartedAt = now;
        StartHold(_safePoint, ReturnHold);
        Message = "Going back to the last floor...";
    }

    private const string LimitReached = " (on something above ground level; budget/depth limit reached)";

    private void SucceedOnLayer(string note)
    {
        double above = _layerFloorZ - _groundRef;
        string layers = _layer == 0 ? "" : $", {_layer} layer{(_layer == 1 ? "" : "s")} below the top";
        Succeed($"Arrived at waypoint (floor {Math.Abs(above):F0} cm {(above < 0 ? "below" : "above")} the lowest mapped height nearby{layers}){note}{OffTarget(_safePoint)}.");
    }

    /// <summary>Message part saying how far from the target the player ended up; empty when close.</summary>
    private string OffTarget(Vec3 p) =>
        Distance(p, _x, _y) is var d && d > OffTargetNotice ? $", {d / 100:F0} m from the spot (slid off something)" : "";

    /// <summary>The game has moved the player since the last teleport. A fall need not be seen: a floor a few cm below is reached
    /// within one tick (measured live), with the movement mode at Walking throughout.</summary>
    private bool HasMoved(Vec3 p) =>
        Math.Abs(p.X - _placed.X) >= 1 || Math.Abs(p.Y - _placed.Y) >= 1 || Math.Abs(p.Z - _placed.Z) >= 1;

    /// <summary>Why the current floor is not a safe landing, or null when it is. CurrentFloor is refreshed while walking; it must
    /// also be the floor under the player now, not an old one.</summary>
    private string? FloorProblem(double bottom, out FloorInfo floor)
    {
        floor = _world.Floor;
        double gap = bottom - floor.FloorDist - floor.ImpactZ;
        bool underPlayer = double.IsFinite(gap) && Math.Abs(gap) <= FloorMatchTolerance;
        return floor.Penetrating ? "inside geometry"
            : !floor.Blocking ? "with no floor under the player"
            : !underPlayer ? "with the floor reading not under the player"
            : !floor.Walkable ? "on a floor too steep to stand on"
            : null;
    }

    private static double Distance(Vec3 p, double x, double y) => Math.Sqrt((p.X - x) * (p.X - x) + (p.Y - y) * (p.Y - y));

    /// <summary>Capsule centre for hovering: bottom HoverMargin (+ extra) above the top surface.</summary>
    private Vec3 HoverPoint(double extra) => new(_x, _y, _top + _world.CapsuleHalfHeight + HoverMargin + extra);

    private void StartHold(Vec3 hover, double duration)
    {
        _hover = hover;
        _placed = _world.Teleport(hover);
        _world.ZeroVelocity();
        _phase = Phase.Hold;
        _holdUntil = _world.Now + duration;
        _walkingSince = null;
    }

    private string Destination => _leg switch { Leg.Start => "the start", Leg.Layer => "the last floor", Leg.KnownSpot => _place, _ => "the waypoint" };

    /// <summary>Fell through or was pushed away: back to the current hover point (the known spot on a way back) and hold again.</summary>
    private void HoldAgain(string problem)
    {
        _fallThroughs++;
        StartHold(_hover, HoldRetry);
        string status = $"{problem}; holding again (retry {_fallThroughs})...";
        Message = _leg switch
        {
            Leg.Start => _returnReason + " Returning to the start: " + status,
            Leg.Layer => "Going back to the last floor: " + status,
            _ => status,
        };
    }

    private void Succeed(string message)
    {
        Succeeded = true;
        _world.SetUndoPoint(_start);
        try { ReleaseFallDamage(); } catch { /* landed; a failed restore is not worth undoing the arrival */ }
        End(message);
    }

    /// <summary>Starts the way back to the start (a short guarded arrival with fall damage still held off); the arrival ends
    /// with <paramref name="reason"/> once the player has landed there, or right away when going back is not possible.</summary>
    private void Fail(string reason)
    {
        _returnReason = reason;
        _leg = Leg.Start;
        _returnStartedAt = _world.Now;
        try
        {
            if (!_world.PawnIsCurrent) throw new InvalidOperationException("the player changed or disappeared");
            StartHold(_start, ReturnHold);
            Message = reason + " Returning to the start...";
        }
        catch (Exception ex) { FinishReturn(" Going back to the start also failed: " + ex.Message); }
    }

    /// <summary>Ends a failed arrival: restore fall damage, then the reason plus how the way back went.</summary>
    private void FinishReturn(string outcome)
    {
        try { ReleaseFallDamage(); } catch { /* reporting the first error */ }
        End(_returnReason + outcome);
    }

    private void End(string message)
    {
        _phase = Phase.Done;
        if (_active == this) _active = null;
        Message = message;
    }

    /// <summary>Lets go of the fall-damage hold once (the shared owner decides whether to write the original back).</summary>
    private void ReleaseFallDamage()
    {
        if (!_holdingFallDamage) return;
        _holdingFallDamage = false;
        _world.ReleaseFallDamage();
    }
}

/// <summary>
/// <see cref="IArrivalWorld"/> on the live game, bound to the local pawn at creation. Position goes through
/// <see cref="PlayerLocation"/> (same guards and both transforms); the rest is CharacterMovementComponent / CapsuleComponent /
/// SurvivalCharacter by name. Nothing is written once the pawn is no longer the local pawn.
/// </summary>
internal sealed class GameArrivalWorld : IArrivalWorld
{
    private readonly UnrealEngine _u;
    private readonly ulong _pawn, _movement, _capsule;
    private readonly int _walking, _swimming, _falling, _none;
    private static readonly Stopwatch Clock = Stopwatch.StartNew();

    /// <summary>Throws (readable message) when a reflected name used here is missing in this game version.</summary>
    public static void Validate(UnrealEngine u)
    {
        u.Offset("Character", "CharacterMovement");
        u.Offset("Character", "CapsuleComponent");
        u.CheckedOffset<float>("CapsuleComponent", "CapsuleHalfHeight");
        u.CheckedOffset<Vec3>("MovementComponent", "Velocity");
        u.CheckedOffset<byte>("CharacterMovementComponent", "MovementMode");
        u.Offset("CharacterMovementComponent", "CurrentFloor");
        u.Offset("FindFloorResult", "bBlockingHit");
        u.Offset("FindFloorResult", "bWalkableFloor");
        u.CheckedOffset<float>("FindFloorResult", "FloorDist");
        u.Offset("FindFloorResult", "HitResult");
        u.Offset("HitResult", "bStartPenetrating");
        u.CheckedOffset<Vec3>("HitResult", "ImpactPoint");
        u.Offset("SurvivalCharacter", "bTakeFallDamage");
        MovementValues(u);
    }

    /// <summary>EMovementMode values by name (engine defaults when the enum cannot be read).</summary>
    private static (int None, int Walking, int Falling, int Swimming) MovementValues(UnrealEngine u) =>
        ((int)UnrealEnums.Value(u, "EMovementMode", "None", 0), (int)UnrealEnums.Value(u, "EMovementMode", "Walking", 1),
         (int)UnrealEnums.Value(u, "EMovementMode", "Falling", 3), (int)UnrealEnums.Value(u, "EMovementMode", "Swimming", 4));

    private GameArrivalWorld(UnrealEngine u, ulong pawn, ulong movement, ulong capsule)
    {
        _u = u;
        _pawn = pawn;
        _movement = movement;
        _capsule = capsule;
        (_none, _walking, _falling, _swimming) = MovementValues(u);
    }

    /// <summary>Binds to the current local pawn; throws a readable message when it is not a usable player character.</summary>
    public static GameArrivalWorld Create(UnrealEngine u)
    {
        ulong pawn = u.LocalPawn;
        if (pawn == 0) throw new InvalidOperationException("No player in the world.");
        if (!u.IsA(pawn, "SurvivalCharacter")) throw new InvalidOperationException("The player is not a survival character right now.");
        ulong movement = WorldChain.Movement(u, pawn);
        if (movement == 0) throw new InvalidOperationException("Player has no character movement component.");
        ulong capsule = u.ReadObject(pawn, "Character", "CapsuleComponent");
        if (!Mem.IsUserPtr(capsule) || !u.IsA(capsule, "CapsuleComponent")) throw new InvalidOperationException("Player has no capsule component.");
        return new GameArrivalWorld(u, pawn, movement, capsule);
    }

    public double Now => Clock.Elapsed.TotalSeconds;

    public bool PawnIsAlive => _u.IsA(_pawn, "SurvivalCharacter") && _u.ReadObject(_pawn, "Character", "CharacterMovement") == _movement;

    public bool PawnIsCurrent => _u.LocalPawn == _pawn && PawnIsAlive;

    private void RequireCurrent()
    {
        if (!PawnIsCurrent) throw new InvalidOperationException("The player changed or disappeared.");
    }

    public Vec3 GetPosition()
    {
        RequireCurrent();
        return PlayerLocation.Get(_u);
    }

    public Vec3 Teleport(Vec3 p)
    {
        RequireCurrent();
        return PlayerLocation.Set(_u, _pawn, p);
    }

    public void ZeroVelocity()
    {
        RequireCurrent();
        _u.Write(_movement, "MovementComponent", "Velocity", default(Vec3));
    }

    public ArrivalMovement Movement
    {
        get
        {
            int mode = _u.Read<byte>(_movement, "CharacterMovementComponent", "MovementMode");
            return mode == _walking ? ArrivalMovement.Walking
                : mode == _swimming ? ArrivalMovement.Swimming
                : mode == _falling ? ArrivalMovement.Falling
                : mode == _none ? ArrivalMovement.None
                : ArrivalMovement.Other;
        }
    }

    public FloorInfo Floor
    {
        get
        {
            ulong floor = _movement + (ulong)_u.Offset("CharacterMovementComponent", "CurrentFloor");
            ulong hit = floor + (ulong)_u.Offset("FindFloorResult", "HitResult");
            var impact = _u.Memory.Read<Vec3>(hit + (ulong)_u.CheckedOffset<Vec3>("HitResult", "ImpactPoint"));
            return new FloorInfo(_u.ReadBool(floor, "FindFloorResult", "bBlockingHit"), _u.ReadBool(floor, "FindFloorResult", "bWalkableFloor"),
                _u.ReadBool(hit, "HitResult", "bStartPenetrating"), impact.Z, _u.Read<float>(floor, "FindFloorResult", "FloorDist"));
        }
    }

    public double CapsuleHalfHeight
    {
        get
        {
            float half = _u.Read<float>(_capsule, "CapsuleComponent", "CapsuleHalfHeight");
            if (!float.IsFinite(half) || half <= 0 || half > 10_000) throw new InvalidOperationException("Player capsule height is not readable.");
            return half;
        }
    }

    public void HoldFallDamage()
    {
        RequireCurrent();
        FallDamage.Hold(_u, _pawn, FallDamage.Arrival);
    }

    public void ReleaseFallDamage()
    {
        if (PawnIsAlive) FallDamage.Release(_u, _pawn, FallDamage.Arrival);
        else FallDamage.Forget(FallDamage.Arrival); // object gone: drop the hold without writing
    }

    public void SetUndoPoint(Vec3 start) => PlayerLocation.UndoPoint = start;
}
