using G2.Memory;
using G2.Unreal;

namespace G2.Cheats.World;

/// <summary>Unreal FGuid as four ints (the order the game compares and prints them in).</summary>
internal readonly record struct UGuid(int A, int B, int C, int D)
{
    public bool IsEmpty => A == 0 && B == 0 && C == 0 && D == 0;
    public override string ToString() => $"{A:X8}-{B:X8}-{C:X8}-{D:X8}";
}

/// <summary>One HUDMarkerData as read from the game (a snapshot; nothing here points back into live memory except Address).</summary>
/// <param name="ReferenceObject">What ReferenceActor resolves to (any class), or 0 when null / not live.</param>
/// <param name="ReferenceState">ReferenceObject when it is a PlayerState, else 0. Only this is used to decide the owner:
/// the weak pointer's serial number is not checked, so a reused slot may resolve to an unrelated object.</param>
internal readonly record struct MarkerRecord(ulong Address, Vec3 Location, byte Type, ulong ReferenceObject, ulong ReferenceState, UGuid RestrictedTo);

internal enum MarkerOwner { Unknown, Mine, Other }

/// <summary>Everything <see cref="Waypoint.Scan"/> read, for the option and for G2.Dump.</summary>
/// <param name="Registered">HUDMarkerManagerComponent.RegisteredPlayerWaypointMarkerData.MarkerArray; null when unreadable.</param>
/// <param name="Replicated">HUDMarkerManagerComponent.ReplicatedMarkerList (every marker type); null when unreadable.</param>
internal sealed record WaypointScan(ulong GameState, ulong Manager, MarkerRecord[]? Registered, MarkerRecord[]? Replicated,
    ulong LocalState, UGuid LocalGuid, byte WaypointType);

/// <summary>
/// The waypoint the local player set on the game's map:
/// World.GameState (SurvivalGameState) . HUDMarkerManagerComponent . RegisteredPlayerWaypointMarkerData.MarkerArray
/// (TArray of HUDMarkerData*), falling back to ReplicatedMarkerList filtered by MarkerType == PlayerWaypoint.
/// A player waypoint's ReferenceActor is its owner's PlayerState, and RestrictedToPlayer its owner's PlayerGuid.
/// </summary>
internal static class Waypoint
{
    /// <summary>Most markers read from one array; the game keeps a handful.</summary>
    private const int MaxMarkers = 256;
    /// <summary>Largest |X|, |Y| accepted for a waypoint (cm). The playable map is a few hundred metres across.</summary>
    private const double MaxHorizontal = 5_000_000;
    /// <summary>EHUDMarkerType::PlayerWaypoint in the dumped build; used only when the enum cannot be read.</summary>
    private const byte DefaultPlayerWaypoint = 20;

    /// <summary>Throws (readable message) when a reflected name used here is missing in this game version.</summary>
    public static void Validate(UnrealEngine u)
    {
        if (u.FindStruct("SurvivalGameState") == 0) throw new KeyNotFoundException("SurvivalGameState not found in this game version.");
        u.Offset("World", "GameState");
        u.Offset("SurvivalGameState", "HUDMarkerManagerComponent");
        u.Offset("HUDMarkerManagerComponent", "RegisteredPlayerWaypointMarkerData");
        u.Offset("HUDMarkerArray", "MarkerArray");
        u.Offset("HUDMarkerManagerComponent", "ReplicatedMarkerList");
        u.CheckedOffset<Vec3>("HUDMarkerData", "Location");
        u.CheckedOffset<byte>("HUDMarkerData", "MarkerType");
        u.Offset("HUDMarkerData", "ReferenceActor");
        u.CheckedOffset<UGuid>("HUDMarkerData", "RestrictedToPlayer");
        u.Offset("Controller", "PlayerState");
        u.CheckedOffset<UGuid>("SurvivalPlayerState", "PlayerGuid");
        WaypointType(u);
    }

    /// <summary>EHUDMarkerType::PlayerWaypoint, read from the game's enum when it can be found.</summary>
    public static byte WaypointType(UnrealEngine u)
        => (byte)UnrealEnums.Value(u, "EHUDMarkerType", "PlayerWaypoint", DefaultPlayerWaypoint);

    /// <summary>
    /// Location of the local player's waypoint, or null when none is set (or none can be attributed to the local player).
    /// </summary>
    /// <exception cref="InvalidOperationException">The waypoint's location is not a sane world position.</exception>
    public static Vec3? FindLocal(UnrealEngine u)
    {
        if (Scan(u) is not { } scan || Pick(scan) is not { } marker) return null;
        var p = marker.Location;
        if (!IsSane(p))
            throw new InvalidOperationException($"The waypoint's location ({p.X:F0}, {p.Y:F0}, {p.Z:F0}) is not a valid world position.");
        return p;
    }

    /// <summary>X and Y are usable. Z is not checked because it is not used: the game takes it from the elevation grid, so outside
    /// the mapped area it may be derived from the grid's no-data value (the grid lookup refuses such a spot with its own message).</summary>
    public static bool IsSane(Vec3 p)
        => double.IsFinite(p.X) && double.IsFinite(p.Y) && Math.Abs(p.X) <= MaxHorizontal && Math.Abs(p.Y) <= MaxHorizontal;

    /// <summary>Reads the marker arrays and the local player's identity; null when there is no SurvivalGameState / marker manager.</summary>
    public static WaypointScan? Scan(UnrealEngine u)
    {
        ulong gs = u.ReadObject(u.World, "World", "GameState");
        if (!Mem.IsUserPtr(gs) || !u.IsA(gs, "SurvivalGameState")) return null;
        ulong manager = u.ReadObject(gs, "SurvivalGameState", "HUDMarkerManagerComponent");
        if (!Mem.IsUserPtr(manager) || !u.IsA(manager, "HUDMarkerManagerComponent")) return null;

        ulong registered = manager + (ulong)u.Offset("HUDMarkerManagerComponent", "RegisteredPlayerWaypointMarkerData")
                                   + (ulong)u.Offset("HUDMarkerArray", "MarkerArray");
        ulong replicated = manager + (ulong)u.Offset("HUDMarkerManagerComponent", "ReplicatedMarkerList");

        ulong state = u.ReadObject(u.PlayerController, "Controller", "PlayerState");
        var guid = default(UGuid);
        if (Mem.IsUserPtr(state) && u.IsA(state, "SurvivalPlayerState"))
            guid = u.Read<UGuid>(state, "SurvivalPlayerState", "PlayerGuid");
        else if (!Mem.IsUserPtr(state) || !u.IsA(state, "PlayerState")) state = 0;

        return new WaypointScan(gs, manager, ReadMarkers(u, registered), ReadMarkers(u, replicated), state, guid, WaypointType(u));
    }

    private static MarkerRecord[]? ReadMarkers(UnrealEngine u, ulong arrayAddress)
    {
        var pointers = u.ReadArray<ulong>(arrayAddress, MaxMarkers);
        if (pointers == null) return null;
        var list = new List<MarkerRecord>(pointers.Length);
        foreach (ulong m in pointers)
        {
            if (!Mem.IsUserPtr(m) || !u.IsA(m, "HUDMarkerData")) continue;
            ulong reference = u.ResolveWeak(m + (ulong)u.Offset("HUDMarkerData", "ReferenceActor"));
            ulong referenceState = reference != 0 && u.IsA(reference, "PlayerState") ? reference : 0;
            list.Add(new MarkerRecord(m,
                u.Read<Vec3>(m, "HUDMarkerData", "Location"),
                u.Read<byte>(m, "HUDMarkerData", "MarkerType"),
                reference, referenceState,
                u.Read<UGuid>(m, "HUDMarkerData", "RestrictedToPlayer")));
        }
        return list.ToArray();
    }

    /// <summary>The registered waypoint list when it has entries, otherwise the replicated list; then <see cref="Select"/>.</summary>
    public static MarkerRecord? Pick(WaypointScan s)
    {
        var source = s.Registered is { Length: > 0 } registered ? registered : s.Replicated ?? [];
        return Select(source, s.WaypointType, s.LocalState, s.LocalGuid);
    }

    /// <summary>
    /// Owner of a marker. ReferenceActor (the owner's PlayerState) and RestrictedToPlayer (the owner's PlayerGuid) are each
    /// used when they can be evaluated; when both can and disagree the marker counts as another player's (never guessed as ours).
    /// </summary>
    public static MarkerOwner OwnerOf(MarkerRecord m, ulong localState, UGuid localGuid)
    {
        var byReference = m.ReferenceState == 0 || localState == 0 ? MarkerOwner.Unknown
            : m.ReferenceState == localState ? MarkerOwner.Mine : MarkerOwner.Other;
        var byGuid = m.RestrictedTo.IsEmpty || localGuid.IsEmpty ? MarkerOwner.Unknown
            : m.RestrictedTo == localGuid ? MarkerOwner.Mine : MarkerOwner.Other;
        if (byReference == MarkerOwner.Unknown) return byGuid;
        if (byGuid == MarkerOwner.Unknown) return byReference;
        return byReference == byGuid ? byReference : MarkerOwner.Other;
    }

    /// <summary>
    /// The local player's waypoint among <paramref name="markers"/> (other marker types are ignored): the last one owned by
    /// the local player; otherwise, when exactly one waypoint exists and its owner cannot be evaluated, that one
    /// (single player). A marker identified as another player's is never returned.
    /// </summary>
    public static MarkerRecord? Select(IReadOnlyList<MarkerRecord> markers, byte waypointType, ulong localState, UGuid localGuid)
    {
        var waypoints = markers.Where(m => m.Type == waypointType).ToList();
        MarkerRecord? mine = null;
        foreach (var m in waypoints)
            if (OwnerOf(m, localState, localGuid) == MarkerOwner.Mine) mine = m;
        if (mine != null) return mine;
        if (waypoints.Count == 1 && OwnerOf(waypoints[0], localState, localGuid) == MarkerOwner.Unknown) return waypoints[0];
        return null;
    }
}

/// <summary>Enum values looked up by name in the game's reflection data, cached per attached engine.</summary>
internal static class UnrealEnums
{
    private static UnrealEngine? _engine;
    private static readonly Dictionary<string, List<(string Name, long Value)>?> Cache = new();

    /// <summary>
    /// Value of <paramref name="entry"/> ("Walking" matches "MOVE_Walking", "PlayerWaypoint" matches "EHUDMarkerType::PlayerWaypoint")
    /// in enum <paramref name="enumName"/>. <paramref name="fallback"/> when the enum or its entry list cannot be read at all;
    /// throws when the enum was read but has no such entry (the meaning changed in this game version).
    /// </summary>
    public static long Value(UnrealEngine u, string enumName, string entry, long fallback)
    {
        var entries = Entries(u, enumName);
        if (entries == null || entries.Count == 0) return fallback;
        foreach (var (name, value) in entries)
        {
            string shortName = name[(name.LastIndexOf(':') + 1)..];
            if (shortName == entry || shortName.EndsWith("_" + entry, StringComparison.Ordinal)) return value;
        }
        throw new KeyNotFoundException($"{enumName}.{entry} not found in this game version.");
    }

    private static List<(string Name, long Value)>? Entries(UnrealEngine u, string enumName)
    {
        lock (Cache)
        {
            if (!ReferenceEquals(_engine, u)) { Cache.Clear(); _engine = u; }
            if (Cache.TryGetValue(enumName, out var cached)) return cached;
            List<(string, long)>? found = null;
            foreach (var h in u.Snapshot)
                if (u.NameOf(h) == enumName && u.NameOf(h.Class).EndsWith("Enum", StringComparison.Ordinal))
                {
                    found = u.GetEnumNames(h.Address);
                    break;
                }
            Cache[enumName] = found;
            return found;
        }
    }
}
