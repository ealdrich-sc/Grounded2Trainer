using G2.Cheats.World;

namespace G2.Tests;

public class WaypointSelectionTests
{
    private const byte Waypoint = 20, PlayerMarker = 6;
    private const ulong LocalState = 0x1000_0000, OtherState = 0x2000_0000;
    private static readonly UGuid LocalGuid = new(1, 2, 3, 4), OtherGuid = new(5, 6, 7, 8);

    private static MarkerRecord M(double x, ulong referenceState = 0, UGuid restrictedTo = default, byte type = Waypoint)
        => new(0x5000_0000 + (ulong)x, new Vec3(x, 0, 0), type, referenceState, referenceState, restrictedTo);

    private static double? Picked(params MarkerRecord[] markers)
        => G2.Cheats.World.Waypoint.Select(markers, Waypoint, LocalState, LocalGuid)?.Location.X;

    [Fact]
    public void PicksTheMarkerOwnedThroughReferenceActor() =>
        Assert.Equal(2, Picked(M(1, OtherState), M(2, LocalState), M(3, OtherState)));

    [Fact]
    public void FallsBackToRestrictedToPlayerWhenReferenceActorDoesNotResolve() =>
        Assert.Equal(2, Picked(M(1, restrictedTo: OtherGuid), M(2, restrictedTo: LocalGuid)));

    [Fact]
    public void SingleWaypointWithNoOwnerInformationIsAccepted() =>
        Assert.Equal(1, Picked(M(1)));

    [Fact]
    public void SingleWaypointOfAnotherPlayerIsRejected()
    {
        Assert.Null(Picked(M(1, OtherState)));
        Assert.Null(Picked(M(1, restrictedTo: OtherGuid)));
    }

    [Fact]
    public void SeveralWaypointsWithUnknownOwnersAreNotGuessed() =>
        Assert.Null(Picked(M(1), M(2)));

    [Fact]
    public void ReferenceAndGuidDisagreeing_CountsAsAnotherPlayers()
    {
        Assert.Equal(MarkerOwner.Other, G2.Cheats.World.Waypoint.OwnerOf(M(1, LocalState, OtherGuid), LocalState, LocalGuid));
        Assert.Null(Picked(M(1, LocalState, OtherGuid)));
    }

    [Fact]
    public void GuidIsNotComparedWhenTheLocalGuidIsUnknown()
    {
        var picked = G2.Cheats.World.Waypoint.Select([M(1, restrictedTo: OtherGuid)], Waypoint, LocalState, default);
        Assert.Equal(1, picked?.Location.X); // single waypoint, owner cannot be evaluated
    }

    [Fact]
    public void OtherMarkerTypesAreIgnored()
    {
        Assert.Equal(2, Picked(M(1, type: PlayerMarker), M(2)));
        Assert.Null(Picked(M(1, LocalState, type: PlayerMarker)));
    }

    [Fact]
    public void LastOwnedWaypointWins() =>
        Assert.Equal(3, Picked(M(1, LocalState), M(2, OtherState), M(3, restrictedTo: LocalGuid)));

    [Fact]
    public void PickUsesTheReplicatedListOnlyWhenTheRegisteredOneIsEmptyOrUnreadable()
    {
        MarkerRecord[] replicated = [M(9, type: PlayerMarker), M(10, LocalState)];
        var empty = new WaypointScan(1, 1, [], replicated, LocalState, LocalGuid, Waypoint);
        var unreadable = empty with { Registered = null };
        var registered = empty with { Registered = [M(5, LocalState)] };
        Assert.Equal(10, G2.Cheats.World.Waypoint.Pick(empty)?.Location.X);
        Assert.Equal(10, G2.Cheats.World.Waypoint.Pick(unreadable)?.Location.X);
        Assert.Equal(5, G2.Cheats.World.Waypoint.Pick(registered)?.Location.X);
    }

    [Theory]
    [InlineData(0, 0, 0, true)]
    [InlineData(250_000, -180_000, 3_000, true)]
    [InlineData(double.NaN, 0, 0, false)]
    [InlineData(0, double.PositiveInfinity, 0, false)]
    [InlineData(1e9, 0, 0, false)]
    [InlineData(0, 0, -3.4e38, true)] // Z comes from the grid (no data outside the yard) and is not used
    public void LocationSanity(double x, double y, double z, bool sane) =>
        Assert.Equal(sane, G2.Cheats.World.Waypoint.IsSane(new Vec3(x, y, z)));
}
