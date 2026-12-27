using G2.Memory;
using G2.Unreal;

namespace G2.Cheats.World;

/// <summary>
/// The level's baked height grid: SurvivalWorldSettings.ElevationGridInfo (SpacingDistance, Bounds, MaxIndices,
/// ElevationValues). The heights are the top surface seen from above (tree canopies, the house, fences), not the ground;
/// nodes outside the playable yard hold -FLT_MAX (no data). It covers the whole map even where World Partition has not
/// streamed anything in yet, so it gives a height to arrive at before there is anything to stand on.
/// A snapshot copied into trainer memory.
/// </summary>
internal sealed class ElevationGrid
{
    /// <summary>Largest grid side accepted (nodes per axis).</summary>
    private const int MaxSide = 8192;
    /// <summary>Largest number of nodes (MaxIndices.X * MaxIndices.Y) accepted; checked before the values are read.</summary>
    internal const long MaxValues = 16_000_000;

    /// <summary>Values below this mean "no data" (the game stores -FLT_MAX there).</summary>
    private const float NoDataBelow = -1e30f;

    private readonly float[] _values;

    public double Spacing { get; }
    public int CountX { get; }
    public int CountY { get; }
    public Vec3 Min { get; }
    public Vec3 Max { get; }
    /// <summary>Lowest and highest value that is not "no data"; null when there is none.</summary>
    public float? MinValue { get; }
    public float? MaxValue { get; }
    /// <summary>Number of nodes without data.</summary>
    public int NoDataCount { get; }

    private ElevationGrid(float[] values, double spacing, int countX, int countY, Vec3 min, Vec3 max)
    {
        _values = values;
        Spacing = spacing;
        CountX = countX;
        CountY = countY;
        Min = min;
        Max = max;
        foreach (float v in values)
        {
            if (IsNoData(v)) { NoDataCount++; continue; }
            MinValue = MinValue is { } lo ? Math.Min(lo, v) : v;
            MaxValue = MaxValue is { } hi ? Math.Max(hi, v) : v;
        }
    }

    private static bool IsNoData(float v) => v < NoDataBelow;

    /// <summary>Number of ElevationValues a grid of countX by countY nodes must hold. The one place this assumption lives.</summary>
    private static long ExpectedCount(int countX, int countY) => (long)countX * countY;

    /// <summary>Box.Min/Max: FName casing is first-registered-wins (this build stores "min"/"max"), so accept either.</summary>
    private static int BoxField(UnrealEngine u, string name)
        => (u.FindProperty("Box", name) ?? u.FindProperty("Box", name.ToLowerInvariant()))?.Offset
           ?? throw new KeyNotFoundException($"Box.{name} not found in this game version.");

    /// <summary>Throws (readable message) when the reflected names needed are missing in this game version.</summary>
    public static void Validate(UnrealEngine u)
    {
        if (u.FindStruct("SurvivalWorldSettings") == 0) throw new KeyNotFoundException("SurvivalWorldSettings not found in this game version.");
        u.Offset("SurvivalWorldSettings", "ElevationGridInfo");
        u.CheckedOffset<float>("ElevationGridInfo", "SpacingDistance");
        u.Offset("ElevationGridInfo", "Bounds");
        u.Offset("ElevationGridInfo", "MaxIndices");
        u.Offset("ElevationGridInfo", "ElevationValues");
        BoxField(u, "Min");
        BoxField(u, "Max");
        u.CheckedOffset<int>("IntVector2", "X");
        u.CheckedOffset<int>("IntVector2", "Y");
    }

    /// <summary>Reads and validates the grid from a SurvivalWorldSettings actor; null when absent, empty or not sane.</summary>
    public static ElevationGrid? Read(UnrealEngine u, ulong worldSettings)
    {
        if (!Mem.IsUserPtr(worldSettings) || !u.IsA(worldSettings, "SurvivalWorldSettings")) return null;
        var m = u.Memory;
        ulong info = worldSettings + (ulong)u.Offset("SurvivalWorldSettings", "ElevationGridInfo");
        ulong bounds = info + (ulong)u.Offset("ElevationGridInfo", "Bounds");
        ulong indices = info + (ulong)u.Offset("ElevationGridInfo", "MaxIndices");

        if (!m.TryRead<float>(info + (ulong)u.CheckedOffset<float>("ElevationGridInfo", "SpacingDistance"), out float spacing)
            || !m.TryRead<Vec3>(bounds + (ulong)BoxField(u, "Min"), out var min)
            || !m.TryRead<Vec3>(bounds + (ulong)BoxField(u, "Max"), out var max)
            || !m.TryRead<int>(indices + (ulong)u.CheckedOffset<int>("IntVector2", "X"), out int countX)
            || !m.TryRead<int>(indices + (ulong)u.CheckedOffset<int>("IntVector2", "Y"), out int countY))
            return null;

        ulong array = info + (ulong)u.Offset("ElevationGridInfo", "ElevationValues");
        return FromRaw(spacing, min, max, countX, countY, count => u.ReadArray<float>(array, count));
    }

    /// <summary>
    /// Validates the raw ElevationGridInfo fields and builds the grid; null when not sane. <paramref name="readValues"/>
    /// (the TArray read, given the exact count expected) is called only after the header passed, so an insane MaxIndices
    /// never causes a large allocation. "No data" values are legal; NaN and infinities are not.
    /// </summary>
    internal static ElevationGrid? FromRaw(float spacing, Vec3 min, Vec3 max, int countX, int countY, Func<int, float[]?> readValues)
    {
        if (!float.IsFinite(spacing) || spacing <= 0) return null;
        if (countX is < 2 or > MaxSide || countY is < 2 or > MaxSide) return null;
        if (!double.IsFinite(min.X) || !double.IsFinite(min.Y) || !double.IsFinite(min.Z)
            || !double.IsFinite(max.X) || !double.IsFinite(max.Y) || !double.IsFinite(max.Z)
            || max.X <= min.X || max.Y <= min.Y) return null;

        long expected = ExpectedCount(countX, countY);
        if (expected > MaxValues) return null;
        var values = readValues((int)expected);
        if (values == null || values.Length != expected) return null;
        foreach (float v in values)
            if (!float.IsFinite(v)) return null;

        return new ElevationGrid(values, spacing, countX, countY, min, max);
    }

    /// <summary>True when (x, y) lies inside Bounds in X and Y.</summary>
    public bool Contains(double x, double y) => x >= Min.X && x <= Max.X && y >= Min.Y && y <= Max.Y;

    /// <summary>
    /// Highest valid value among the four nodes around (x, y), not a blend: a height to start from above everything nearby.
    /// Null outside Bounds or when none of the four has data.
    /// </summary>
    public float? TopAt(double x, double y) => Extreme(x, y, 0, Math.Max);

    /// <summary>
    /// Lowest valid value among the nodes of the cell containing (x, y) and those up to <paramref name="radiusCells"/> further
    /// out on each side: an estimate of the real ground near a covered spot. Null outside Bounds or when none has data.
    /// </summary>
    public float? GroundReference(double x, double y, int radiusCells = 2) => Extreme(x, y, radiusCells, Math.Min);

    private float? Extreme(double x, double y, int radius, Func<float, float, float> pick)
    {
        if (!Contains(x, y)) return null; // also NaN
        double fx = (x - Min.X) / Spacing, fy = (y - Min.Y) / Spacing;
        int x0 = Index(Math.Floor(fx) - radius, CountX), x1 = Index(Math.Ceiling(fx) + radius, CountX);
        int y0 = Index(Math.Floor(fy) - radius, CountY), y1 = Index(Math.Ceiling(fy) + radius, CountY);
        float? result = null;
        for (int iy = y0; iy <= y1; iy++)
            for (int ix = x0; ix <= x1; ix++)
            {
                float v = _values[ix + iy * CountX];
                if (!IsNoData(v)) result = result is { } r ? pick(r, v) : v;
            }
        return result;
    }

    /// <summary>The game's own bilinear lookup (clamped to the grid edge outside it), which is where a waypoint's Z comes from.
    /// Only for checking the grid against the game (G2.Dump). Null when any node involved has no data.</summary>
    public float? HeightAt(double x, double y) => Sample(_values, CountX, CountY, Min.X, Min.Y, Spacing, x, y);

    /// <summary>
    /// The game's lookup, as disassembled: f = (P - Bounds.Min) / SpacingDistance per axis; the two neighbouring nodes
    /// floor(f) and ceil(f) are clamped to [0, count - 1]; values are indexed x + y * countX; bilinear interpolation
    /// along X on both rows, then along Y. 0 when the array is empty; null when any of the nodes has no data.
    /// </summary>
    public static float? Sample(float[] values, int countX, int countY, double minX, double minY, double spacing, double x, double y)
    {
        if (values.Length == 0 || countX <= 0 || countY <= 0) return 0;
        double fx = (x - minX) / spacing, fy = (y - minY) / spacing;
        double floorX = Math.Floor(fx), floorY = Math.Floor(fy);
        int x0 = Index(floorX, countX), x1 = Index(Math.Ceiling(fx), countX);
        int y0 = Index(floorY, countY), y1 = Index(Math.Ceiling(fy), countY);
        double ax = fx - floorX, ay = fy - floorY;
        if (!double.IsFinite(ax)) ax = 0; // infinite input: clamped to an edge node, where the weight does not matter
        if (!double.IsFinite(ay)) ay = 0;

        float At(int ix, int iy)
        {
            long i = ix + (long)iy * countX;
            return i < values.Length ? values[i] : 0;
        }
        float v00 = At(x0, y0), v10 = At(x1, y0), v01 = At(x0, y1), v11 = At(x1, y1);
        if (IsNoData(v00) || IsNoData(v10) || IsNoData(v01) || IsNoData(v11)) return null;
        double row0 = Lerp(v00, v10, ax);
        double row1 = Lerp(v01, v11, ax);
        return (float)Lerp(row0, row1, ay);
    }

    private static int Index(double f, int count) => double.IsNaN(f) ? 0 : (int)Math.Clamp(f, 0, count - 1);

    private static double Lerp(double a, double b, double t) => a + (b - a) * t;
}
