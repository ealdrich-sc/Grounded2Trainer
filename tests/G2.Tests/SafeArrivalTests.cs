using G2.Cheats.World;
using Holders = G2.Cheats.World.FallDamage;

namespace G2.Tests;

public class SafeArrivalTests
{
    private const double Dt = 0.05;
    private static readonly Vec3 Start = new(0, 0, 500);
    private const double TargetX = 5000, TargetY = 7000, Ground = 200;

    /// <summary>Ground under the start point (the start is a capsule centre standing on it).</summary>
    private const double StartGround = 410;

    /// <summary>
    /// A player under simple gravity. Teleport behaves like PlayerLocation.Set (adds a lift, clears velocity, starts falling).
    /// The ground at <see cref="GroundZ"/> exists only from <see cref="GroundLoadsAt"/>; a player already below it keeps falling.
    /// Above it there may be a cover (<see cref="CoverZ"/>; leave it null for foliage the player falls through), a solid the
    /// player never falls in (<see cref="Solid"/>), an object that pushes the player out sideways (<see cref="Ejects"/>) or up
    /// (<see cref="PopsUp"/>), and further floors at any height (<see cref="Floors"/>).
    /// Near the start the ground is <see cref="StartGround"/>, there from <see cref="StartGroundLoadsAt"/>.
    /// <see cref="Paused"/> models a game that does not tick movement: teleports move the player but the movement mode and
    /// floor keep their old values. Fall damage goes through a <see cref="FallDamageOwner"/> like the game binding.
    /// </summary>
    private sealed class FakeWorld : IArrivalWorld
    {
        public const double Lift = 20, Gravity = 980;
        public const ulong Pawn = 0x1234;

        public double Now { get; set; }
        public bool PawnIsCurrent { get; set; } = true;
        public bool PawnIsAlive { get; set; } = true;
        public Vec3 Position = Start;
        public double FallSpeed;
        public readonly List<Vec3> Teleports = new();
        public ArrivalMovement Movement { get; set; } = ArrivalMovement.Walking;
        public FloorInfo Floor { get; set; } = new(true, true, false, StartGround, 0);
        public double CapsuleHalfHeight { get; set; } = 90;
        public bool FallDamage = true;
        public int FallDamageWrites;
        public Vec3? UndoPoint;
        public readonly FallDamageOwner Owner = new();
        public bool Paused;

        public double GroundZ = Ground;
        public double GroundLoadsAt;
        public double StartGroundLoadsAt;
        /// <summary>Top surface with collision above the target, there between the two times.</summary>
        public double? CoverZ;
        public double CoverLoadsAt, CoverGoneAt = double.PositiveInfinity;
        /// <summary>Capsule bottoms at which a teleported player is stuck: movement mode and position never change.</summary>
        public (double From, double To)? Solid;
        /// <summary>A player stuck in <see cref="Solid"/> is Falling and shakes this far (cm) instead of Walking and still.</summary>
        public double StuckJitter;
        /// <summary>Capsule bottoms at which a falling player is pushed <see cref="EjectBy"/> cm sideways.</summary>
        public (double From, double To)? Ejects;
        public double EjectBy = 400;
        /// <summary>An unwalkable surface at this height: a falling player slides along it at Speed, still Falling and at constant
        /// height, until Length from the target, then drops off.</summary>
        public (double Z, double Speed, double Length)? Slide;
        /// <summary>Fall damage was seen on while the player was away from the start's floor (sampled every step).</summary>
        public bool FallDamageSeenOn;
        /// <summary>More floors above the target, always loaded.</summary>
        public List<double> Floors = [];
        /// <summary>A player put at a capsule bottom in this range comes out on its top edge at the next update, Walking throughout.</summary>
        public (double From, double To)? PopsUp;
        /// <summary>A floor at most this far below a teleported player is reached at the next update, Walking throughout (seen live).</summary>
        public double SnapWithin;
        /// <summary>CurrentFloor.FloorDist, and how far the impact point is above the capsule's lowest point (slopes).</summary>
        public double FloorDist, SlopeRise;
        /// <summary>Floors landed on, in order; landing on the same one again right after is not repeated.</summary>
        public readonly List<double> LandedOn = [];
        private bool _stuck;
        private double? _snapTo;
        public double? WaterZ;
        public Func<int, bool> PenetratingOnLanding = _ => false;
        /// <summary>On landing at the target, CurrentFloor keeps the start's floor (not refreshed under the player).</summary>
        public bool StaleFloorOnLanding;
        public int Landings;

        public bool TakeFallDamage
        {
            get => FallDamage;
            set { FallDamageWrites++; FallDamage = value; }
        }

        public void HoldFallDamage()
        {
            if (!PawnIsCurrent) throw new InvalidOperationException("The player changed or disappeared.");
            Owner.Hold(Pawn, Holders.Arrival, () => TakeFallDamage, v => TakeFallDamage = v);
        }

        public void ReleaseFallDamage()
        {
            if (PawnIsAlive) Owner.Release(Pawn, Holders.Arrival, () => TakeFallDamage, v => TakeFallDamage = v);
            else Owner.Forget(Holders.Arrival);
        }

        /// <summary>The No Fall Damage option's tick / switch-off, on the same owner.</summary>
        public void NoFallDamageTick() => Owner.Hold(Pawn, Holders.NoFallDamage, () => TakeFallDamage, v => TakeFallDamage = v);
        public void NoFallDamageOff() => Owner.Release(Pawn, Holders.NoFallDamage, () => TakeFallDamage, v => TakeFallDamage = v);

        public Vec3 GetPosition() => Position;

        public Vec3 Teleport(Vec3 p)
        {
            if (!PawnIsCurrent) throw new InvalidOperationException("No player in the world.");
            Teleports.Add(p);
            Position = p with { Z = p.Z + Lift };
            FallSpeed = 0;
            double bottom = Position.Z - CapsuleHalfHeight;
            _stuck = !AtStart && Solid is { } s && bottom >= s.From && bottom <= s.To;
            _snapTo = !AtStart && PopsUp is { } up && bottom >= up.From && bottom < up.To ? up.To
                : LoadedFloors().Where(z => z <= bottom && z >= bottom - SnapWithin).Select(z => (double?)z).Max();
            if (!Paused) Movement = _stuck && StuckJitter == 0 || _snapTo != null ? ArrivalMovement.Walking : ArrivalMovement.Falling;
            return Position;
        }

        private IEnumerable<double> LoadedFloors()
        {
            if (AtStart) return Now >= StartGroundLoadsAt ? [StartGround] : [];
            var floors = new List<double>(Floors);
            if (Now >= GroundLoadsAt) floors.Add(GroundZ);
            if (CoverZ is { } cover && Now >= CoverLoadsAt && Now < CoverGoneAt) floors.Add(cover);
            return floors;
        }

        private void Land(double floorZ)
        {
            Landings++;
            if (!AtStart && (LandedOn.Count == 0 || LandedOn[^1] != floorZ)) LandedOn.Add(floorZ);
            Position = Position with { Z = floorZ + CapsuleHalfHeight };
            FallSpeed = 0;
            Movement = ArrivalMovement.Walking;
            if (AtStart || !StaleFloorOnLanding)
                Floor = new FloorInfo(true, true, !AtStart && PenetratingOnLanding(Landings), floorZ + SlopeRise, FloorDist);
        }

        private bool AtStart => Math.Abs(Position.X - Start.X) < 500 && Math.Abs(Position.Y - Start.Y) < 500;

        public void ZeroVelocity() => FallSpeed = 0;
        public void SetUndoPoint(Vec3 start) => UndoPoint = start;

        /// <summary>The game's movement update between two trainer ticks.</summary>
        public void Step(double dt)
        {
            Now += dt;
            FallDamageSeenOn |= FallDamage;
            if (Paused) return;
            if (_snapTo is { } snap) { _snapTo = null; Land(snap); return; }
            if (_stuck) Position = Position with { X = Position.X + (Math.Round(Now / dt) % 2 == 0 ? StuckJitter : -StuckJitter) };
            if (_stuck || Movement != ArrivalMovement.Falling) return;
            double bottomBefore = Position.Z - CapsuleHalfHeight;
            FallSpeed += Gravity * dt;
            Position = Position with { Z = Position.Z - FallSpeed * dt };
            double bottom = Position.Z - CapsuleHalfHeight;
            if (WaterZ is { } water && bottom <= water) { Movement = ArrivalMovement.Swimming; return; }
            if (!AtStart && Ejects is { } e && bottom >= e.From && bottom <= e.To)
            {
                Position = Position with { X = Position.X + EjectBy };
                return;
            }
            if (Slide is { } slide && bottomBefore >= slide.Z && bottom <= slide.Z && Position.X - TargetX < slide.Length)
            {
                Position = Position with { X = Position.X + slide.Speed * dt, Z = slide.Z + CapsuleHalfHeight };
                FallSpeed = 0;
                return;
            }
            if (LoadedFloors().Where(z => bottomBefore >= z - 1 && bottom <= z).Select(z => (double?)z).Max() is { } reached) Land(reached);
        }
    }

    /// <summary>Open ground unless <paramref name="top"/> says the grid has something higher there.</summary>
    private static SafeArrival Begin(FakeWorld w, double top = Ground)
    {
        var a = new SafeArrival(w, Start, TargetX, TargetY, top, Ground);
        a.Begin();
        return a;
    }

    private static void Run(SafeArrival a, FakeWorld w, double seconds = 120)
    {
        for (int i = 0; !a.Done && i < seconds / Dt; i++)
        {
            w.Step(Dt);
            a.Tick();
        }
    }

    private static void RunUntil(SafeArrival a, FakeWorld w, double time)
    {
        while (!a.Done && w.Now < time)
        {
            w.Step(Dt);
            a.Tick();
        }
    }

    private static double HoverZ(double extra = 0) => Ground + 90 + SafeArrival.HoverMargin + extra;

    [Fact]
    public void StraightSuccess()
    {
        var w = new FakeWorld();
        var a = Begin(w);
        Assert.False(w.FallDamage);
        Assert.Equal(new Vec3(TargetX, TargetY, HoverZ()), w.Teleports[0]);

        Run(a, w);

        Assert.True(a.Succeeded);
        Assert.Contains("Arrived at waypoint", a.Message);
        Assert.Contains("floor 0 cm above", a.Message);
        Assert.Equal(0, a.FallThroughs);
        Assert.Equal(Start, w.UndoPoint);
        Assert.True(w.FallDamage);
        Assert.Equal(Ground + 90, w.Position.Z, 3);
        Assert.Equal(TargetX, w.Position.X);
    }

    [Fact]
    public void HoldsForTheInitialHoldBeforeDropping()
    {
        var w = new FakeWorld();
        var a = Begin(w);
        RunUntil(a, w, SafeArrival.InitialHold - 0.2);
        Assert.False(a.Done);
        Assert.Equal(HoverZ() + FakeWorld.Lift, w.Position.Z, 0); // re-written every tick: at most one tick of fall
        Assert.Contains("Holding", a.Message);
    }

    [Fact]
    public void GroundNotLoadedAtFirst_FallsThroughTwiceThenLands()
    {
        // Loads one second into the second drop, when the player is already past it but not yet far enough down to be held again.
        double fall = Math.Sqrt(2 * (SafeArrival.HoverMargin + FakeWorld.Lift + SafeArrival.FallThroughTolerance) / FakeWorld.Gravity);
        var w = new FakeWorld { GroundLoadsAt = SafeArrival.InitialHold + fall + SafeArrival.HoldRetry + 1 };
        var a = Begin(w);
        Run(a, w);

        Assert.True(a.Succeeded, a.Message);
        Assert.Equal(2, a.FallThroughs);
        Assert.Equal(Start, w.UndoPoint);
        Assert.True(w.FallDamage);
        Assert.Equal(Ground + 90, w.Position.Z, 3);
    }

    [Fact]
    public void LandsInWater()
    {
        var w = new FakeWorld { WaterZ = Ground + 50, GroundLoadsAt = double.PositiveInfinity };
        var a = Begin(w);
        Run(a, w);

        Assert.True(a.Succeeded);
        Assert.Contains("water", a.Message);
        Assert.StartsWith("Arrived at waypoint", a.Message);
        Assert.Equal(Start, w.UndoPoint);
        Assert.True(w.FallDamage);
    }

    [Fact]
    public void PenetratingThenSuccessOnTheHigherRetry()
    {
        var w = new FakeWorld { PenetratingOnLanding = n => n == 1 };
        var a = Begin(w);
        Run(a, w);

        Assert.True(a.Succeeded, a.Message);
        Assert.Equal(2, w.Landings);
        Assert.Contains(new Vec3(TargetX, TargetY, HoverZ(SafeArrival.RetryExtraHeight)), w.Teleports);
        Assert.Equal(Start, w.UndoPoint);
        Assert.True(w.FallDamage);
    }

    [Fact]
    public void PenetratingTwice_GoesBackToStart()
    {
        var w = new FakeWorld { PenetratingOnLanding = _ => true };
        var a = Begin(w);
        Run(a, w);

        Assert.True(a.Failed);
        Assert.Contains("inside geometry", a.Message);
        Assert.Contains("Returned to the start", a.Message);
        Assert.Equal(Start, w.Teleports[^1]);
        Assert.Null(w.UndoPoint);
        Assert.True(w.FallDamage);
    }

    [Fact]
    public void Timeout_GoesBackToStart()
    {
        var w = new FakeWorld { GroundLoadsAt = double.PositiveInfinity };
        var a = Begin(w);
        Run(a, w);

        Assert.True(a.Failed);
        Assert.Contains("Timed out", a.Message);
        Assert.Contains("Returned to the start.", a.Message);
        Assert.InRange(w.Now, SafeArrival.Timeout, SafeArrival.Timeout + SafeArrival.ReturnHold + 1);
        Assert.True(a.FallThroughs > 2);
        Assert.Equal(Start, w.Teleports[^1]);
        Assert.Equal(StartGround + 90, w.Position.Z, 3); // landed back on the start's floor
        Assert.Null(w.UndoPoint);
        Assert.True(w.FallDamage);
    }

    [Fact]
    public void ReturnToStartHoldsUntilTheStartGroundIsBackWithFallDamageStillOff()
    {
        // The start area unloaded while away: the way back falls through first, holds at the start again, then lands.
        var w = new FakeWorld { GroundLoadsAt = double.PositiveInfinity, StartGroundLoadsAt = SafeArrival.Timeout + 3 };
        var a = Begin(w);
        RunUntil(a, w, SafeArrival.Timeout + 0.5);
        Assert.False(a.Done);
        Assert.Contains("Returning to the start", a.Message);
        int fallThroughs = a.FallThroughs;

        bool fallDamageOffWhileReturning = true;
        while (!a.Done && w.Now < SafeArrival.Timeout + SafeArrival.ReturnTimeout + 2)
        {
            w.Step(Dt);
            a.Tick();
            if (!a.Done) fallDamageOffWhileReturning &= !w.FallDamage;
        }

        Assert.True(a.Failed);
        Assert.True(fallDamageOffWhileReturning);
        Assert.True(a.FallThroughs > fallThroughs);
        Assert.Contains("Timed out", a.Message);
        Assert.EndsWith("Returned to the start.", a.Message);
        Assert.Equal(StartGround + 90, w.Position.Z, 3);
        Assert.True(w.FallDamage);
    }

    [Fact]
    public void ReturnToStartGivesUpAfterItsOwnTimeout()
    {
        var w = new FakeWorld { GroundLoadsAt = double.PositiveInfinity, StartGroundLoadsAt = double.PositiveInfinity };
        var a = Begin(w);
        Run(a, w);

        Assert.True(a.Failed);
        Assert.Contains("landing there was not confirmed", a.Message);
        Assert.InRange(w.Now, SafeArrival.Timeout + SafeArrival.ReturnTimeout, SafeArrival.Timeout + SafeArrival.ReturnTimeout + 0.2);
        Assert.True(w.FallDamage);
    }

    [Fact]
    public void FailureReportsBothErrorsWhenGoingBackFails()
    {
        var w = new FakeWorld();
        var throwing = new ThrowingTeleportWorld(w);
        var b = new SafeArrival(throwing, Start, TargetX, TargetY, Ground, Ground);
        b.Begin();
        throwing.Throw = true; // e.g. the player got seated: every teleport is now refused
        Run(b, w);
        Assert.True(b.Failed);
        Assert.Contains("Arrival failed: seated", b.Message);
        Assert.Contains("Going back to the start also failed: seated", b.Message);
        Assert.True(w.FallDamage);
    }

    private sealed class ThrowingTeleportWorld(FakeWorld inner) : IArrivalWorld
    {
        public bool Throw;
        public double Now => inner.Now;
        public bool PawnIsCurrent => inner.PawnIsCurrent;
        public bool PawnIsAlive => inner.PawnIsAlive;
        public Vec3 GetPosition() => inner.GetPosition();
        public Vec3 Teleport(Vec3 p)
        {
            if (Throw) throw new InvalidOperationException("seated");
            return inner.Teleport(p);
        }
        public void ZeroVelocity() => inner.ZeroVelocity();
        public ArrivalMovement Movement => inner.Movement;
        public FloorInfo Floor => inner.Floor;
        public double CapsuleHalfHeight => inner.CapsuleHalfHeight;
        public void HoldFallDamage() => inner.HoldFallDamage();
        public void ReleaseFallDamage() => inner.ReleaseFallDamage();
        public void SetUndoPoint(Vec3 start) => inner.SetUndoPoint(start);
    }

    [Fact]
    public void PawnLostMidArrival_CancelsWithoutWritingToAnyPawn()
    {
        var w = new FakeWorld();
        var a = Begin(w);
        RunUntil(a, w, 1.0);
        w.PawnIsCurrent = false;
        w.PawnIsAlive = false; // died: the original object is gone
        int teleports = w.Teleports.Count, writes = w.FallDamageWrites;

        w.Step(Dt);
        a.Tick();

        Assert.True(a.Failed);
        Assert.Contains("changed or disappeared", a.Message);
        Assert.Equal(teleports, w.Teleports.Count);
        Assert.Equal(writes, w.FallDamageWrites);
        Assert.Null(w.UndoPoint);
    }

    [Fact]
    public void PawnReplacedButOriginalAlive_RestoresFallDamageOnTheOriginalOnly()
    {
        var w = new FakeWorld();
        var a = Begin(w);
        RunUntil(a, w, 1.0);
        w.PawnIsCurrent = false; // e.g. possessing something else; the original object still lives
        int teleports = w.Teleports.Count;

        w.Step(Dt);
        a.Tick();

        Assert.True(a.Failed);
        Assert.Equal(teleports, w.Teleports.Count);
        Assert.True(w.FallDamage);
    }

    [Fact]
    public void FallDamageLeftAloneWhenSomeoneElseChangedIt()
    {
        var w = new FakeWorld();
        var a = Begin(w);
        Assert.Equal(1, w.FallDamageWrites);
        RunUntil(a, w, 1.0);
        w.FallDamage = true; // another writer (not through the arrival)
        Run(a, w);

        Assert.True(a.Succeeded);
        Assert.Equal(1, w.FallDamageWrites); // only our initial clear
        Assert.True(w.FallDamage);
    }

    [Fact]
    public void FallDamageAlreadyOff_IsNeverWritten()
    {
        var w = new FakeWorld { FallDamage = false };
        var a = Begin(w);
        RunUntil(a, w, 1.0);
        Run(a, w);

        Assert.True(a.Succeeded);
        Assert.Equal(0, w.FallDamageWrites);
        Assert.False(w.FallDamage);
    }

    [Fact]
    public void CancelGoesBackToStartAndRestores()
    {
        var w = new FakeWorld();
        var a = Begin(w);
        RunUntil(a, w, 2.0);
        a.Cancel();

        Assert.True(a.Done);
        Assert.False(a.Succeeded);
        Assert.Equal(Start, w.Teleports[^1]);
        Assert.True(w.FallDamage);
        Assert.Null(w.UndoPoint);
        a.Tick(); // no effect once done
        Assert.Equal(Start, w.Teleports[^1]);
    }

    [Fact]
    public void BeginRefused_RestoresFallDamageAndThrows()
    {
        var w = new FakeWorld();
        var throwing = new ThrowingTeleportWorld(w) { Throw = true };
        var a = new SafeArrival(throwing, Start, TargetX, TargetY, Ground, Ground);
        Assert.Throws<InvalidOperationException>(a.Begin);
        Assert.True(a.Done);
        Assert.True(w.FallDamage);
        Assert.Null(w.UndoPoint);
    }

    [Fact]
    public void WaitsWhileTheGameHoldsThePlayerInMovementNone()
    {
        var w = new FakeWorld { GroundLoadsAt = double.PositiveInfinity };
        var a = Begin(w);
        RunUntil(a, w, SafeArrival.InitialHold + 0.1);
        // The game freezes the player (MovementMode None) far below the ground while cells load: not a fall-through.
        w.Movement = ArrivalMovement.None;
        w.Position = w.Position with { Z = Ground - 5000 };
        for (int i = 0; i < 20; i++) { w.Now += Dt; a.Tick(); }
        Assert.False(a.Done);
        Assert.Equal(0, a.FallThroughs);
    }

    /// <summary>Runs until the drop has seen the player falling, then puts the player at <paramref name="p"/> in <paramref name="m"/>
    /// (the game moved it there) and ticks without further movement for <paramref name="seconds"/>.</summary>
    private static void PlaceDuringDrop(SafeArrival a, FakeWorld w, Vec3 p, ArrivalMovement m, FloorInfo floor, double seconds)
    {
        RunUntil(a, w, SafeArrival.InitialHold + 0.2);
        Assert.Equal(ArrivalMovement.Falling, w.Movement);
        w.Paused = true;
        w.Position = p;
        w.Movement = m;
        w.Floor = floor;
        for (double end = w.Now + seconds; !a.Done && w.Now < end;) { w.Step(Dt); a.Tick(); }
    }

    [Fact]
    public void WalkingOnARealFloorFarBelowTheGrid_IsAccepted()
    {
        // A cave floor 800 cm under the ground reference: within the tolerance, so a landing and not a fall-through.
        var w = new FakeWorld();
        var a = Begin(w);
        double floorZ = Ground - 800;
        PlaceDuringDrop(a, w, new Vec3(TargetX, TargetY, floorZ + 90 + 2), ArrivalMovement.Walking, new FloorInfo(true, true, false, floorZ, 2), 1);

        Assert.True(a.Succeeded, a.Message);
        Assert.StartsWith("Arrived at waypoint", a.Message);
        Assert.Contains("800 cm below", a.Message);
        Assert.Equal(0, a.FallThroughs);
    }

    [Fact]
    public void StaleWalkingAtTheHoverPoint_FailsAsPausedAndReturns()
    {
        // The game is not ticking movement (map open / paused): Walking and the start's floor never change after the teleport.
        var w = new FakeWorld { Paused = true };
        var a = Begin(w);
        Run(a, w);

        Assert.True(a.Failed);
        Assert.DoesNotContain("Arrived", a.Message);
        Assert.Contains("unpause and try again", a.Message);
        Assert.Contains("Returned to the start", a.Message);
        Assert.InRange(w.Now, SafeArrival.InitialHold + SafeArrival.StaleLimit, SafeArrival.InitialHold + SafeArrival.StaleLimit + 0.2
            + SafeArrival.ReturnHold + SafeArrival.StaleLimit + 0.2);
        Assert.Equal(Start, w.Teleports[^1]);
        Assert.Null(w.UndoPoint);
        Assert.True(w.FallDamage);
    }

    [Fact]
    public void FloorNotUnderThePlayer_IsNotALanding()
    {
        // Walking after a fall, but CurrentFloor still describes the start's floor (210 cm off the capsule bottom).
        var w = new FakeWorld { StaleFloorOnLanding = true };
        var a = Begin(w);
        Run(a, w);

        Assert.True(a.Failed);
        Assert.Contains("floor reading not under the player", a.Message);
        Assert.Contains("Returned to the start", a.Message);
        Assert.Null(w.UndoPoint);
        Assert.True(w.FallDamage);
    }

    [Fact]
    public void WalkingFarFromTheTarget_IsNotALanding()
    {
        var w = new FakeWorld();
        var a = Begin(w);
        PlaceDuringDrop(a, w, new Vec3(TargetX + SafeArrival.DriftLimit + 200, TargetY, Ground + 90), ArrivalMovement.Walking,
            new FloorInfo(true, true, false, Ground, 0), SafeArrival.SettleTime + 0.2);

        Assert.False(a.Succeeded);
        Assert.Equal(1, a.FallThroughs);
        Assert.Contains("Pushed away", a.Message);
    }

    [Fact]
    public void SwimmingFarBelowTheExpectedGround_HoldsAgain()
    {
        var w = new FakeWorld();
        var a = Begin(w);
        PlaceDuringDrop(a, w, new Vec3(TargetX, TargetY, Ground - SafeArrival.FallThroughTolerance - 100 + 90), ArrivalMovement.Swimming, default, Dt);

        Assert.False(a.Done);
        Assert.Equal(1, a.FallThroughs);
        Assert.Contains("holding again", a.Message);
    }

    [Fact]
    public void SwimmingAwayFromTheTarget_HoldsAgain()
    {
        var w = new FakeWorld();
        var a = Begin(w);
        PlaceDuringDrop(a, w, new Vec3(TargetX, TargetY + SafeArrival.DriftLimit + 1, Ground + 90), ArrivalMovement.Swimming, default, Dt);

        Assert.False(a.Done);
        Assert.Equal(1, a.FallThroughs);
        Assert.Contains("Pushed away", a.Message);
    }

    [Fact]
    public void NoFallDamageSwitchedOnDuringTheArrival_KeepsTheTrueOriginal()
    {
        var w = new FakeWorld();
        var a = Begin(w);
        RunUntil(a, w, 1.0);
        w.NoFallDamageTick(); // switched on mid-arrival: must not record the arrival's false as the original
        Run(a, w);
        Assert.True(a.Succeeded);
        Assert.False(w.FallDamage); // still held by No Fall Damage

        w.NoFallDamageOff();
        Assert.True(w.FallDamage);
    }

    [Fact]
    public void NoFallDamageSwitchedOffDuringTheArrival_KeepsFallDamageOffUntilTheEnd()
    {
        var w = new FakeWorld();
        w.NoFallDamageTick();
        Assert.False(w.FallDamage);
        var a = Begin(w);
        RunUntil(a, w, 1.0);
        w.NoFallDamageOff();
        Assert.False(w.FallDamage); // the arrival still holds it

        Run(a, w);
        Assert.True(a.Succeeded);
        Assert.True(w.FallDamage);
    }

    [Fact]
    public void OtherLocationActionsRefuseWhileAnArrivalRuns()
    {
        var w = new FakeWorld();
        var a = Begin(w);
        Assert.True(SafeArrival.Active);
        foreach (var cheat in new G2.Cheats.Cheat[] { new Teleport(), new UndoTeleport(), new SaveLocation(), new TeleportToWaypoint() })
            Assert.Equal("Teleport to Waypoint is in progress.", Assert.Throws<InvalidOperationException>(cheat.Apply).Message);

        a.Cancel();
        Assert.False(SafeArrival.Active);

        Begin(new FakeWorld());
        Assert.True(SafeArrival.Active);
        SafeArrival.ClearActive(); // TeleportToWaypoint.Reset (game exited)
        Assert.False(SafeArrival.Active);
    }

    [Fact]
    public void ActiveFlagClearsOnEveryEnd()
    {
        var ok = new FakeWorld();
        var a = Begin(ok);
        Run(a, ok);
        Assert.True(a.Succeeded);
        Assert.False(SafeArrival.Active);

        var bad = new FakeWorld { GroundLoadsAt = double.PositiveInfinity };
        var b = Begin(bad);
        Run(b, bad);
        Assert.True(b.Failed);
        Assert.False(SafeArrival.Active);

        var refused = new ThrowingTeleportWorld(new FakeWorld()) { Throw = true };
        Assert.Throws<InvalidOperationException>(new SafeArrival(refused, Start, TargetX, TargetY, Ground, Ground).Begin);
        Assert.False(SafeArrival.Active);

        var lost = new FakeWorld();
        var c = Begin(lost);
        lost.PawnIsCurrent = false;
        c.Tick();
        Assert.True(c.Failed);
        Assert.False(SafeArrival.Active);
    }

    // ---- stage 2: cover above the ground, peeled layer by layer from the top ----

    private const double Top = 34000;

    /// <summary>Capsule bottoms the player was put at above the target (without the lift), in order, repeats while holding left out.</summary>
    private static List<double> Placed(FakeWorld w)
    {
        var list = new List<double>();
        foreach (var p in w.Teleports.Where(p => p.X == TargetX))
            if (list.Count == 0 || list[^1] != p.Z - 90) list.Add(p.Z - 90);
        return list;
    }

    /// <summary>What every finished arrival leaves behind: fall damage never came on meanwhile and is back, nothing active.</summary>
    private static void AssertReleased(FakeWorld w)
    {
        Assert.False(w.FallDamageSeenOn);
        Assert.True(w.FallDamage);
        Assert.Equal(0, w.Owner.Holders);
        Assert.False(SafeArrival.Active);
    }

    private static void AssertArrivedOn(double floorZ, SafeArrival a, FakeWorld w, string message = "")
    {
        Assert.True(a.Succeeded, a.Message);
        Assert.StartsWith("Arrived at waypoint (floor ", a.Message);
        Assert.Contains(message, a.Message);
        Assert.Equal(new Vec3(TargetX, TargetY, floorZ + 90), w.Position);
        Assert.Equal(Start, w.UndoPoint);
        AssertReleased(w);
    }

    [Fact]
    public void OpenGround_EndsAfterStageOne()
    {
        var w = new FakeWorld();
        var a = Begin(w);
        Run(a, w);
        Assert.Equal([Ground], w.LandedOn);
        AssertArrivedOn(Ground, a, w);
    }

    [Fact]
    public void FallsThroughATopWithoutCollisionToTheGround_NoStageTwo()
    {
        var w = new FakeWorld();
        var a = Begin(w, Top);
        Run(a, w);

        Assert.Equal([Top + SafeArrival.HoverMargin], Placed(w));
        Assert.Equal(0, a.FallThroughs);
        Assert.DoesNotContain("layer", a.Message);
        AssertArrivedOn(Ground, a, w);
    }

    [Theory]
    [InlineData(SafeArrival.LowerSearchThreshold, false)]
    [InlineData(SafeArrival.LowerSearchThreshold + 1, true)]
    public void StageTwoRunsOnlyAboveTheThreshold(double coverAboveGround, bool search)
    {
        double cover = Ground + coverAboveGround;
        var w = new FakeWorld { CoverZ = cover };
        var a = Begin(w, cover);
        Run(a, w);

        Assert.Equal(search ? [cover, Ground] : [cover], w.LandedOn);
        AssertArrivedOn(search ? Ground : cover, a, w);
    }

    [Fact]
    public void CanopyThenGround()
    {
        var w = new FakeWorld { CoverZ = Top };
        var a = Begin(w, Top);
        var progress = new List<string>();
        while (!a.Done) { w.Step(Dt); a.Tick(); progress.Add(a.Message); }

        Assert.Contains("Looking for ground under cover (layer 1)...", progress);
        Assert.Equal([Top + SafeArrival.HoverMargin, Top - SafeArrival.PeelDepths[0]], Placed(w));
        Assert.True(w.Now > SafeArrival.InitialHold + 2 * SafeArrival.PeelAttemptTimeout); // a long fall is not cut off by the attempt timeout
        AssertArrivedOn(Ground, a, w, "1 layer below the top)");
    }

    [Fact]
    public void CanopyThenBranchThenGround()
    {
        const double branch = 10000;
        var w = new FakeWorld { CoverZ = Top, Floors = [branch] };
        var a = Begin(w, Top);
        Run(a, w);

        Assert.Equal([Top, branch, Ground], w.LandedOn);
        Assert.Equal([Top + SafeArrival.HoverMargin, Top - SafeArrival.PeelDepths[0], branch - SafeArrival.PeelDepths[0]], Placed(w));
        AssertArrivedOn(Ground, a, w, "2 layers below the top)");
    }

    [Fact]
    public void ThickCover_PopsBackUpAtTheFirstDepth_TheSecondGetsThrough()
    {
        var w = new FakeWorld { CoverZ = Top, PopsUp = (Top - 1000, Top) };
        var a = Begin(w, Top);
        Run(a, w);

        Assert.Equal([Top + SafeArrival.HoverMargin, Top - SafeArrival.PeelDepths[0], Top - SafeArrival.PeelDepths[1]], Placed(w));
        AssertArrivedOn(Ground, a, w, "1 layer below the top)");
    }

    [Fact]
    public void SlidingAlongAnUnwalkableSurfaceDuringALongFall_IsNotCutOff()
    {
        // As measured live: a fall of 270 m onto something too steep, a slide at constant height, then the rest of the way down.
        const double slideSeconds = 4;
        var w = new FakeWorld { CoverZ = Top, Slide = (4500, 400 / slideSeconds, 400) };
        var a = Begin(w, Top);
        Run(a, w);

        Assert.True(slideSeconds > 2 * SafeArrival.ProgressTime);
        Assert.True(w.Now > SafeArrival.InitialHold + 2 * SafeArrival.PeelAttemptTimeout + slideSeconds);
        Assert.Equal([Top + SafeArrival.HoverMargin, Top - SafeArrival.PeelDepths[0]], Placed(w)); // one attempt
        Assert.Equal([Top, Ground], w.LandedOn);
        Assert.InRange(w.Position.X - TargetX, 400, 410);
        Assert.True(a.Succeeded, a.Message);
        Assert.StartsWith("Arrived at waypoint (floor 0 cm above", a.Message);
        Assert.EndsWith("1 layer below the top), 4 m from the spot (slid off something).", a.Message);
        AssertReleased(w);
    }

    [Fact]
    public void ALandingBeyondThePeelDriftLimit_TriesTheNextDepth()
    {
        var w = new FakeWorld { CoverZ = Top, Ejects = (Top - 500, Top - 300), EjectBy = SafeArrival.PeelDriftLimit + 100 };
        var a = Begin(w, Top);
        Run(a, w);

        Assert.Equal([Top + SafeArrival.HoverMargin, Top - SafeArrival.PeelDepths[0], Top - SafeArrival.PeelDepths[1]], Placed(w));
        AssertArrivedOn(Ground, a, w);
    }

    [Fact]
    public void ABadFloorIsNotALayer()
    {
        const double branch = 10000;
        var w = new FakeWorld { CoverZ = Top, Floors = [branch], PenetratingOnLanding = n => n == 2 }; // 2 = the first landing on the branch
        var a = Begin(w, Top);
        Run(a, w);

        Assert.Equal([Top + SafeArrival.HoverMargin, Top - SafeArrival.PeelDepths[0], Top - SafeArrival.PeelDepths[1], branch - SafeArrival.PeelDepths[0]], Placed(w));
        AssertArrivedOn(Ground, a, w, "2 layers");
    }

    [Theory]
    [InlineData(0)]
    [InlineData(5)] // shaking in place is not progress either
    public void StuckAtEveryDepth_GoesBackToTheLayer(double jitter)
    {
        var w = new FakeWorld { CoverZ = Top, Solid = (Top - 4000, Top - 100), StuckJitter = jitter };
        var a = Begin(w, Top);
        while (!a.Done && !a.Message.Contains("(layer 1)")) { w.Step(Dt); a.Tick(); }
        double began = w.Now;
        while (!a.Done && a.Message.Contains("(layer 1)")) { w.Step(Dt); a.Tick(); }
        double expected = SafeArrival.PeelDepths.Count * (SafeArrival.PeelHold + SafeArrival.PeelAttemptTimeout);
        Assert.InRange(w.Now - began, expected - 0.1, expected + 0.4);
        Run(a, w);

        Assert.Equal([Top + SafeArrival.HoverMargin, .. SafeArrival.PeelDepths.Select(d => Top - d), Top], Placed(w));
        AssertArrivedOn(Top, a, w, "(on top of something; no way down through it found)");
    }

    [Fact]
    public void HighGroundWithNothingUnderIt_FallsThroughOnceAndGoesBack()
    {
        // A hill far above the lowest mapped height nearby: the "cover" is the ground itself.
        double hill = Ground + 5000;
        var w = new FakeWorld { GroundZ = hill };
        var a = Begin(w, hill);
        Run(a, w);

        Assert.Equal([hill + SafeArrival.HoverMargin, hill - SafeArrival.PeelDepths[0], hill], Placed(w)); // no further depths
        AssertArrivedOn(hill, a, w, "(nothing solid found underneath)");
    }

    [Fact]
    public void WaterUnderCover()
    {
        var w = new FakeWorld { CoverZ = Top, GroundLoadsAt = double.PositiveInfinity, WaterZ = Ground + 50 };
        var a = Begin(w, Top);
        Run(a, w);

        Assert.Equal("Arrived at waypoint (in water under cover).", a.Message);
        AssertReleased(w);
    }

    [Fact]
    public void StopsAfterMaxLayers()
    {
        double Floor(int layer) => Top - 2000 * layer;
        var w = new FakeWorld { CoverZ = Top, Floors = Enumerable.Range(1, 12).Select(Floor).ToList() };
        var a = Begin(w, Top);
        Run(a, w);

        Assert.Equal(SafeArrival.MaxLayers + 1, w.LandedOn.Count);
        AssertArrivedOn(Floor(SafeArrival.MaxLayers), a, w, $"{SafeArrival.MaxLayers} layers below the top) (on something above ground level; budget/depth limit reached)");
    }

    [Fact]
    public void BudgetUsedUpMidDescent_StaysOnTheLastLayerWithinTheOverallTimeout()
    {
        // Loading takes 45 s, which shortens stage 2; under the branch the player is stuck at every depth.
        const double branch = 20000;
        var w = new FakeWorld { CoverZ = Top, CoverLoadsAt = 45, GroundLoadsAt = double.PositiveInfinity, Floors = [], Solid = (branch - 4000, branch - 100) };
        var a = Begin(w, Top);
        RunUntil(a, w, 48);
        w.Floors = [branch];
        Run(a, w);

        Assert.InRange(w.Now, SafeArrival.Timeout - SafeArrival.ReturnTimeout, SafeArrival.Timeout);
        AssertArrivedOn(branch, a, w, "1 layer below the top) (on something above ground level; budget/depth limit reached)");
    }

    [Fact]
    public void NoTimeLeftForStageTwo_StaysWhereItLanded()
    {
        var w = new FakeWorld { CoverZ = Top, CoverLoadsAt = 62, GroundLoadsAt = double.PositiveInfinity };
        var a = Begin(w, Top);
        Run(a, w);

        Assert.Equal([Top + SafeArrival.HoverMargin], Placed(w));
        AssertArrivedOn(Top, a, w, "budget/depth limit reached");
    }

    [Fact]
    public void WayBackToTheLayerNotConfirmed_GoesBackToStart()
    {
        // The cover is gone once stage 2 has started: nothing below, and nothing to land on when going back.
        var w = new FakeWorld { CoverZ = Top, CoverGoneAt = 3, GroundLoadsAt = double.PositiveInfinity };
        var a = Begin(w, Top);
        Run(a, w);

        Assert.True(a.Failed);
        Assert.Contains("landing back on the last floor was not confirmed", a.Message);
        Assert.EndsWith("Returned to the start.", a.Message);
        Assert.Equal(Start, w.Teleports[^1]);
        Assert.Equal(StartGround + 90, w.Position.Z, 3);
        Assert.Null(w.UndoPoint);
        AssertReleased(w);
    }

    [Fact]
    public void CancelDuringStageTwo_GoesBackToStart()
    {
        var w = new FakeWorld { CoverZ = Top };
        var a = Begin(w, Top);
        while (!a.Done && !a.Message.Contains("(layer 1)")) { w.Step(Dt); a.Tick(); }
        a.Cancel();

        Assert.False(a.Succeeded);
        Assert.Equal(Start, w.Teleports[^1]);
        Assert.Null(w.UndoPoint);
        AssertReleased(w);
    }

    // ---- a spot measured in the running game: normal walking surface (tree roots) at -475 under a
    // grid height of 34502, and another walkable floor below that ----

    private const double LiveTop = 34502, LiveGroundRef = -891, LiveFloor = -475, LiveUnderground = -1538;

    [Theory]
    [InlineData(true)]
    [InlineData(false)]
    public void LiveSpot_EndsOnTheRealFloorNeverOnTheOneBelowIt(bool coverHasCollision)
    {
        var w = new FakeWorld { CoverZ = coverHasCollision ? LiveTop : null, GroundZ = LiveFloor, Floors = [LiveUnderground] };
        var a = new SafeArrival(w, Start, TargetX, TargetY, LiveTop, LiveGroundRef);
        a.Begin();
        Run(a, w);

        Assert.Equal(coverHasCollision ? [LiveTop, LiveFloor] : [LiveFloor], w.LandedOn);
        Assert.Equal(0, a.FallThroughs);
        AssertArrivedOn(LiveFloor, a, w, $"floor {LiveFloor - LiveGroundRef:F0} cm above");
    }

    // ---- landings the way the game really does them ----

    [Fact]
    public void SnapOntoAFloorJustBelow_IsALandingWithoutEverFalling()
    {
        var w = new FakeWorld { SnapWithin = 30 };
        var a = BeginKnown(w);
        while (!a.Done)
        {
            w.Step(Dt);
            Assert.Equal(ArrivalMovement.Walking, w.Movement);
            a.Tick();
        }
        Assert.Equal("Teleported to slot 3.", a.Message);
        Assert.InRange(w.Now, SafeArrival.InitialHold, SafeArrival.InitialHold + SafeArrival.SettleTime + 0.2);
        Assert.Equal(Spot, w.Position);
        AssertReleased(w);
    }

    [Fact]
    public void SnapOntoABadFloor_IsHeldAgainAndNotTakenForAPausedGame()
    {
        var w = new FakeWorld { SnapWithin = 30, PenetratingOnLanding = _ => true };
        var a = BeginKnown(w);
        Run(a, w);

        Assert.True(a.Failed);
        Assert.True(a.FallThroughs > 1);
        Assert.Contains("Timed out", a.Message);
        Assert.DoesNotContain("unpause", a.Message);
        AssertReleased(w);
    }

    [Fact]
    public void ImpactPointAboveTheCapsuleBottomOnASlope_IsStillTheFloorUnderThePlayer()
    {
        var w = new FakeWorld { SnapWithin = 30, FloorDist = 2, SlopeRise = 23.2 }; // gap -25.2, as measured live
        var a = BeginKnown(w);
        Run(a, w);
        Assert.Equal("Teleported to slot 3.", a.Message);
        AssertReleased(w);
    }

    // ---- ToKnownSpot: Teleport to a slot and Undo Teleport ----

    private static readonly Vec3 Spot = new(TargetX, TargetY, Ground + 90);

    private static SafeArrival BeginKnown(FakeWorld w, Vec3? spot = null)
    {
        var a = SafeArrival.ToKnownSpot(w, Start, spot ?? Spot, "Teleport", "slot 3", "Teleported to slot 3.");
        a.Begin();
        return a;
    }

    [Fact]
    public void KnownSpot_LandsThereAndSetsTheUndoPointOnSuccessOnly()
    {
        var w = new FakeWorld();
        var a = BeginKnown(w);
        Assert.Equal(Spot, w.Teleports[0]);
        Assert.Contains("slot 3", a.Message);
        Assert.Null(w.UndoPoint);
        Run(a, w);

        Assert.True(a.Succeeded, a.Message);
        Assert.Equal("Teleported to slot 3.", a.Message);
        Assert.Equal(Spot, w.Position);
        Assert.Equal(Start, w.UndoPoint);
        Assert.Equal(0, a.FallThroughs);
        Assert.InRange(w.Now, SafeArrival.InitialHold, SafeArrival.InitialHold + SafeArrival.SettleTime + 0.5);
        AssertReleased(w);
    }

    [Fact]
    public void KnownSpot_ShortHopWithinTheLoadedArea()
    {
        var w = new FakeWorld();
        var a = BeginKnown(w, Start with { X = 300 });
        Run(a, w);
        Assert.True(a.Succeeded, a.Message);
        Assert.Equal(new Vec3(300, 0, StartGround + 90), w.Position);
        AssertReleased(w);
    }

    [Fact]
    public void KnownSpot_GroundNotLoadedAtFirst_HoldsAgainAndLandsOnTheRealFloor()
    {
        // As measured live: a second floor 1064 below the real one, which is not there yet at the first drop.
        var w = new FakeWorld { GroundLoadsAt = SafeArrival.InitialHold + 1, CoverZ = Ground - 1064 };
        var a = BeginKnown(w);
        var progress = new List<string>();
        while (!a.Done) { w.Step(Dt); a.Tick(); progress.Add(a.Message); }

        Assert.True(a.Succeeded, a.Message);
        Assert.Equal(1, a.FallThroughs);
        Assert.Contains("Ground not loaded yet; holding again (retry 1)...", progress);
        Assert.Equal(1, w.Landings); // never on the lower floor
        Assert.Equal(Spot, w.Position);
        AssertReleased(w);
    }

    [Fact]
    public void KnownSpot_LandingAwayFromItIsNotAccepted()
    {
        // The exact spot is known, so the generous limit for map waypoints does not apply (with it, the ground there would be accepted).
        double away = SafeArrival.ReturnDriftLimit + 200;
        Assert.True(away < SafeArrival.DriftLimit);
        var w = new FakeWorld { Ejects = (Ground + 15, Ground + 20), EjectBy = away };
        var a = BeginKnown(w);
        var progress = new List<string>();
        while (!a.Done) { w.Step(Dt); a.Tick(); progress.Add(a.Message); }

        Assert.Contains("Pushed away from slot 3; holding again (retry 1)...", progress);
        Assert.True(a.Failed);
        AssertReleased(w);
    }

    [Fact]
    public void KnownSpot_NeverLoads_GoesBackToWhereItStartedAndFails()
    {
        var w = new FakeWorld { GroundLoadsAt = double.PositiveInfinity };
        var a = BeginKnown(w);
        Run(a, w);

        Assert.True(a.Failed);
        Assert.Contains("Timed out", a.Message);
        Assert.Contains("slot 3", a.Message);
        Assert.EndsWith("Returned to the start.", a.Message);
        Assert.Equal(Start, w.Teleports[^1]);
        Assert.Equal(StartGround + 90, w.Position.Z, 3);
        Assert.Null(w.UndoPoint);
        Assert.InRange(w.Now, SafeArrival.KnownSpotTimeout, SafeArrival.KnownSpotTimeout + SafeArrival.ReturnTimeout);
        AssertReleased(w);
    }

    [Fact]
    public void KnownSpot_LandingBetweenTwoTicksCounts()
    {
        // A game hitch: the short fall is over before the next tick, which then sees only Walking.
        var w = new FakeWorld();
        var a = BeginKnown(w);
        while (!a.Message.StartsWith("Letting go")) { w.Step(Dt); a.Tick(); }
        w.Step(0.5);
        Assert.Equal(ArrivalMovement.Walking, w.Movement);
        Run(a, w);
        Assert.True(a.Succeeded, a.Message);
    }

    [Fact]
    public void KnownSpot_PausedGameIsNotALanding()
    {
        var w = new FakeWorld { Paused = true };
        var a = BeginKnown(w);
        Run(a, w);
        Assert.True(a.Failed);
        Assert.Contains("unpause", a.Message);
        Assert.Null(w.UndoPoint);
    }

    [Fact]
    public void KnownSpot_Water()
    {
        var w = new FakeWorld { WaterZ = Ground + 10, GroundLoadsAt = double.PositiveInfinity };
        var a = BeginKnown(w);
        Run(a, w);
        Assert.Equal("Teleported to slot 3.", a.Message);
        AssertReleased(w);
    }

    [Fact]
    public void KnownSpot_CancelAndRefusalNameTheRunningOption()
    {
        var w = new FakeWorld();
        var a = BeginKnown(w);
        Assert.Equal("Teleport is in progress.", Assert.Throws<InvalidOperationException>(new TeleportToWaypoint().Apply).Message);
        Assert.Equal("Teleport is in progress.", Assert.Throws<InvalidOperationException>(new UndoTeleport().Apply).Message);
        a.Cancel();
        Assert.StartsWith("Teleport cancelled", a.Message);
        Assert.Equal(Start, w.Teleports[^1]);
        AssertReleased(w);
    }

    [Fact]
    public void EmptySlotAndNothingToUndoAreRefused()
    {
        SafeArrival.ClearActive();
        PlayerLocation.Slots.Remove(7);
        PlayerLocation.UndoPoint = null;
        var teleport = new Teleport { Value = 7 };
        Assert.Contains("slot 7 is empty", Assert.Throws<InvalidOperationException>(teleport.Apply).Message);
        Assert.Equal("Nothing to undo yet.", Assert.Throws<InvalidOperationException>(new UndoTeleport().Apply).Message);
        Assert.False(teleport.Busy);
        Assert.False(SafeArrival.Active);
    }

    // ---- TeleportToWaypoint.StartArrival: what the grid says decides whether anything moves ----

    /// <summary>2 x 2 nodes around the target.</summary>
    private static ElevationGrid Grid(params float[] values) => ElevationGrid.FromRaw(2500, new Vec3(TargetX - 1000, TargetY - 1000, -100),
        new Vec3(TargetX + 1500, TargetY + 1500, 100), 2, 2, _ => values)!;

    [Fact]
    public void OutsideTheMappedArea_IsRefusedWithoutMovingThePlayer()
    {
        const float none = -float.MaxValue;
        var w = new FakeWorld();
        var target = new Vec3(TargetX, TargetY, none);
        void Refused(ElevationGrid? grid, Vec3 at, string message) => Assert.Contains(message,
            Assert.Throws<InvalidOperationException>(() => TeleportToWaypoint.StartArrival(grid, w, Start, at)).Message);

        const string outside = "That spot is outside the mapped area; pick a spot inside the yard.";
        Refused(Grid(none, none, none, none), target, outside);
        Refused(Grid(1, 2, 3, 4), target with { X = TargetX + 90_000 }, outside);
        Refused(null, target, "no readable elevation data");

        Assert.Empty(w.Teleports);
        Assert.Equal(0, w.FallDamageWrites);
        Assert.False(SafeArrival.Active);
    }

    [Fact]
    public void StartArrival_TakesTheGroundReferenceFromGroundRadiusCells()
    {
        // The target is in the middle of cell 5; the lowest node is as far out as the radius reaches, a lower one just beyond it.
        const int n = 12, cell = 5;
        var values = Enumerable.Repeat((float)Ground, n * n).ToArray();
        values[cell - SafeArrival.GroundRadiusCells + cell * n] = (float)Ground - 100;
        values[cell - SafeArrival.GroundRadiusCells - 1 + cell * n] = (float)Ground - 200;
        double half = (cell + 0.5) * 2500;
        var min = new Vec3(TargetX - half, TargetY - half, -100);
        var grid = ElevationGrid.FromRaw(2500, min, new Vec3(min.X + (n - 1) * 2500, min.Y + (n - 1) * 2500, 100), n, n, _ => values);

        var w = new FakeWorld();
        var a = TeleportToWaypoint.StartArrival(grid, w, Start, new Vec3(TargetX, TargetY, 0));
        Run(a, w);
        Assert.Contains("floor 100 cm above", a.Message);
    }

    [Fact]
    public void TargetOverrideIsDroppedOnResetAndUsedOnlyOnce()
    {
        var cheat = new TeleportToWaypoint();
        TeleportToWaypoint.TargetOverride = new Vec3(1, 2, 0);
        cheat.Reset();
        Assert.Null(TeleportToWaypoint.TargetOverride);

        TeleportToWaypoint.TargetOverride = new Vec3(1, 2, 0);
        Assert.ThrowsAny<Exception>(cheat.Apply); // not attached to a game
        Assert.Null(TeleportToWaypoint.TargetOverride);
    }

    [Fact]
    public void StartArrival_HoversAboveTheHighestNodeAndSearchesFromTheLowest()
    {
        var w = new FakeWorld { CoverZ = Top };
        var a = TeleportToWaypoint.StartArrival(Grid(-float.MaxValue, (float)Top, (float)Ground, 5000), w, Start, new Vec3(TargetX, TargetY, 0));
        Assert.Equal(new Vec3(TargetX, TargetY, Top + 90 + SafeArrival.HoverMargin), w.Teleports[0]);
        Run(a, w);
        AssertArrivedOn(Ground, a, w);
    }
}

/// <summary>The shared fall-damage owner on its own: the No Fall Damage option's behaviour with no arrival involved.</summary>
public class FallDamageOwnerTests
{
    private bool _flag = true;
    private int _writes;
    private readonly FallDamageOwner _owner = new();

    private void Hold(ulong pawn, int who) => _owner.Hold(pawn, who, () => _flag, v => { _writes++; _flag = v; });
    private void Release(ulong pawn, int who) => _owner.Release(pawn, who, () => _flag, v => { _writes++; _flag = v; });

    [Fact]
    public void HoldClearsAndReleaseRestores()
    {
        Hold(1, Holders.NoFallDamage);
        Hold(1, Holders.NoFallDamage); // every tick: no extra write while it stays false
        Assert.False(_flag);
        Assert.Equal(1, _writes);
        Release(1, Holders.NoFallDamage);
        Assert.True(_flag);
        Assert.Equal(2, _writes);
    }

    [Fact]
    public void OriginalFalseIsNeverWritten()
    {
        _flag = false;
        Hold(1, Holders.NoFallDamage);
        Release(1, Holders.NoFallDamage);
        Assert.False(_flag);
        Assert.Equal(0, _writes);
    }

    [Fact]
    public void NewPawnRecapturesAndReleaseOnAnotherPawnIsIgnored()
    {
        Hold(1, Holders.NoFallDamage);
        _flag = true; // respawned pawn 2 starts with fall damage on
        Hold(2, Holders.NoFallDamage);
        Assert.False(_flag);
        Release(1, Holders.NoFallDamage); // not the held pawn
        Assert.False(_flag);
        Release(2, Holders.NoFallDamage);
        Assert.True(_flag);
    }

    [Fact]
    public void GameWritingTheFlagBackIsLeftAlone()
    {
        Hold(1, Holders.NoFallDamage);
        _flag = true; // someone else turned it back on
        int writes = _writes;
        Release(1, Holders.NoFallDamage);
        Assert.Equal(writes, _writes);
    }

    [Fact]
    public void SwitchedOnAgainRecapturesTheOriginal()
    {
        Hold(1, Holders.NoFallDamage);
        Release(1, Holders.NoFallDamage);
        _flag = false; // the game turned it off meanwhile
        Hold(1, Holders.NoFallDamage);
        Release(1, Holders.NoFallDamage);
        Assert.False(_flag);
    }

    [Fact]
    public void ForgetKeepsTheOriginalWhileAnotherHolderRemains()
    {
        Hold(1, Holders.NoFallDamage);
        Hold(1, Holders.Arrival);
        _owner.Forget(Holders.NoFallDamage); // its Reset ran first on shutdown
        Assert.Equal(Holders.Arrival, _owner.Holders);
        Release(1, Holders.Arrival);
        Assert.True(_flag);
        _owner.Forget(Holders.Arrival);
        Assert.Equal(0, _owner.Holders);
    }
}
