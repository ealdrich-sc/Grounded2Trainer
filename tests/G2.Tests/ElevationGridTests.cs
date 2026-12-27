using G2.Cheats.World;

namespace G2.Tests;

/// <summary>The game's ground-height lookup (ElevationGrid.Sample): node values, bilinear blend, edge clamping, index order.</summary>
public class ElevationGridTests
{
    // 3 x 2 grid, spacing 100, origin (-50, 1000); values chosen so every node is distinct: value = 10 * x + 100 * y.
    private const int CountX = 3, CountY = 2;
    private const double MinX = -50, MinY = 1000, Spacing = 100;
    private static readonly float[] Values = [0, 10, 20, 100, 110, 120];

    private static float? At(double x, double y) => ElevationGrid.Sample(Values, CountX, CountY, MinX, MinY, Spacing, x, y);

    [Theory]
    [InlineData(0, 0, 0f)]
    [InlineData(1, 0, 10f)]
    [InlineData(2, 0, 20f)]
    [InlineData(0, 1, 100f)]
    [InlineData(2, 1, 120f)]
    public void ExactNodeReturnsItsValue(int ix, int iy, float expected)
        => Assert.Equal(expected, At(MinX + ix * Spacing, MinY + iy * Spacing));

    [Fact]
    public void BlendsBilinearlyBetweenNodes()
    {
        Assert.Equal(5f, At(MinX + 50, MinY)!.Value, 4);                 // midway along X on row 0
        Assert.Equal(50f, At(MinX, MinY + 50)!.Value, 4);                // midway along Y on column 0
        Assert.Equal(55f, At(MinX + 50, MinY + 50)!.Value, 4);           // centre of the first cell
        Assert.Equal(117.5f, At(MinX + 175, MinY + 100)!.Value, 4);      // three quarters into the last column pair on row 1
        Assert.Equal(77.5f, At(MinX + 25, MinY + 75)!.Value, 4);         // (2.5 on row 0, 102.5 on row 1) at 0.75
    }

    [Fact]
    public void ClampsOutsideTheGridOnEverySide()
    {
        Assert.Equal(At(MinX, MinY + 50), At(MinX - 1e6, MinY + 50));          // left: column 0
        Assert.Equal(At(MinX + 200, MinY + 50), At(MinX + 1e6, MinY + 50));    // right: last column
        Assert.Equal(At(MinX + 150, MinY), At(MinX + 150, MinY - 1e6));        // below: row 0
        Assert.Equal(At(MinX + 150, MinY + 100), At(MinX + 150, MinY + 1e6));  // above: last row
        Assert.Equal(0f, At(double.NegativeInfinity, double.NegativeInfinity));   // corner node
        Assert.Equal(120f, At(double.PositiveInfinity, double.PositiveInfinity)); // opposite corner node
    }

    [Fact]
    public void IndexesRowsByCountX()
    {
        // On a non-square grid, x + y * countX is the only order that reads 20 at node (2,0) and 100 at node (0,1);
        // y + x * countY would read Values[4] = 110 and Values[1] = 10.
        Assert.Equal(20f, At(MinX + 200, MinY));
        Assert.Equal(100f, At(MinX, MinY + 100));
        Assert.Equal(110f, At(MinX + 100, MinY + 100));
    }

    [Fact]
    public void EmptyGridReturnsZero()
        => Assert.Equal(0f, ElevationGrid.Sample([], 0, 0, 0, 0, 100, 5, 5));

    // ---- ElevationGrid.FromRaw: validation of the raw ElevationGridInfo fields (what Read does after reading them) ----

    private static readonly Vec3 BoxMin = new(MinX, MinY, -500), BoxMax = new(MinX + 200, MinY + 100, 500);

    private static ElevationGrid? Raw(float spacing = 100, int countX = CountX, int countY = CountY, Vec3? min = null, Vec3? max = null,
        Func<int, float[]?>? read = null)
        => ElevationGrid.FromRaw(spacing, min ?? BoxMin, max ?? BoxMax, countX, countY, read ?? (n => n == Values.Length ? Values : null));

    [Fact]
    public void FromRawBuildsTheGridAndAsksForExactlyCountXTimesCountY()
    {
        int asked = -1;
        var grid = Raw(read: n => { asked = n; return Values; });
        Assert.NotNull(grid);
        Assert.Equal(CountX * CountY, asked);
        Assert.Equal(110f, grid.HeightAt(MinX + 100, MinY + 100));
        Assert.Equal(0f, grid.MinValue);
        Assert.Equal(120f, grid.MaxValue);
        Assert.True(grid.Contains(MinX + 10, MinY + 10));
        Assert.False(grid.Contains(MinX - 10, MinY + 10));
    }

    [Theory]
    [InlineData(0f)]
    [InlineData(-100f)]
    [InlineData(float.NaN)]
    [InlineData(float.PositiveInfinity)]
    public void FromRawRejectsBadSpacing(float spacing) => Assert.Null(Raw(spacing));

    [Theory]
    [InlineData(1, 2)]
    [InlineData(2, 1)]
    [InlineData(0, 5)]
    [InlineData(-3, 5)]
    [InlineData(8193, 2)]
    [InlineData(2, 8193)]
    public void FromRawRejectsBadSides(int countX, int countY)
        => Assert.Null(Raw(countX: countX, countY: countY, read: n => new float[n]));

    [Fact]
    public void FromRawRejectsBadBounds()
    {
        Assert.Null(Raw(max: BoxMin));                                         // empty box
        Assert.Null(Raw(max: BoxMax with { X = MinX - 1 }));                   // max below min in X
        Assert.Null(Raw(max: BoxMax with { Y = MinY }));                       // zero size in Y
        Assert.Null(Raw(min: BoxMin with { Z = double.NaN }));
        Assert.Null(Raw(max: BoxMax with { X = double.PositiveInfinity }));
    }

    [Fact]
    public void FromRawRejectsTooManyValuesBeforeReading()
    {
        bool read = false;
        Assert.Null(Raw(countX: 8000, countY: 8000, read: n => { read = true; return new float[n]; }));
        Assert.False(read); // 64 million values: refused before anything is allocated
        Assert.True(8000L * 8000 > ElevationGrid.MaxValues);
    }

    [Fact]
    public void FromRawRejectsBadValues()
    {
        Assert.Null(Raw(read: _ => null));                                     // unreadable / insane TArray header
        Assert.Null(Raw(read: _ => [0, 10, 20, 100, 110]));                   // fewer values than nodes
        Assert.Null(Raw(read: _ => [0, 10, float.NaN, 100, 110, 120]));       // non-finite height
        Assert.Null(Raw(read: _ => [0, 10, 20, 100, float.NegativeInfinity, 120]));
        Assert.Null(Raw(read: _ => [None, 10, float.NaN, 100, 110, None]));   // no data does not excuse a NaN elsewhere
    }

    // ---- no data (-FLT_MAX outside the playable yard), TopAt and GroundReference ----

    private const float None = -float.MaxValue;

    [Fact]
    public void NoDataIsLegalAndLeftOutOfTheRange()
    {
        var grid = Raw(read: _ => [None, 10, 20, None, 110, None])!;
        Assert.Equal(3, grid.NoDataCount);
        Assert.Equal(10f, grid.MinValue);
        Assert.Equal(110f, grid.MaxValue);

        var empty = Raw(read: _ => [None, None, None, None, None, None])!;
        Assert.Equal(6, empty.NoDataCount);
        Assert.Null(empty.MinValue);
        Assert.Null(empty.MaxValue);
        Assert.Null(empty.TopAt(MinX + 50, MinY + 50));
        Assert.Null(empty.GroundReference(MinX + 50, MinY + 50));
    }

    [Fact]
    public void HeightAtNeverBlendsNoData()
    {
        var grid = Raw(read: _ => [None, 10, 20, 100, 110, 120])!;
        Assert.Null(grid.HeightAt(MinX + 50, MinY + 50));
        Assert.Null(grid.HeightAt(MinX + 99, MinY + 99));                      // tiny weight on the no-data node
        Assert.Equal(65f, grid.HeightAt(MinX + 150, MinY + 50));              // its cell has data everywhere
    }

    [Fact]
    public void TopAtIsTheHighestValidNeighbourNotABlend()
    {
        var grid = Raw()!;
        Assert.Equal(110f, grid.TopAt(MinX + 1, MinY + 1));
        Assert.Equal(120f, grid.TopAt(MinX + 101, MinY + 1));
        Assert.Equal(10f, grid.TopAt(MinX + 100, MinY));                       // exactly on a node: that node

        var mixed = Raw(read: _ => [None, 10, 20, 100, None, None])!;
        Assert.Equal(100f, mixed.TopAt(MinX + 50, MinY + 50));
        Assert.Equal(20f, mixed.TopAt(MinX + 150, MinY + 50));
        Assert.Null(mixed.TopAt(MinX + 150, MinY + 100));                      // on the last row: only its two nodes, both no data
    }

    [Fact]
    public void QueriesAreNullOutsideBoundsAndWorkOnTheEdges()
    {
        var grid = Raw()!;
        foreach (var (x, y) in new[] { (MinX - 1, MinY), (MinX + 201, MinY), (MinX, MinY - 1), (MinX, MinY + 101), (double.NaN, MinY), (MinX, double.PositiveInfinity) })
        {
            Assert.Null(grid.TopAt(x, y));
            Assert.Null(grid.GroundReference(x, y));
        }
        Assert.Equal(0f, grid.TopAt(MinX, MinY));
        Assert.Equal(120f, grid.TopAt(MinX + 200, MinY + 100));
        Assert.Equal(0f, grid.GroundReference(MinX, MinY));
        Assert.Equal(120f, grid.GroundReference(MinX + 200, MinY + 100, 0));

        // Bounds one spacing larger than the last node, as in the game (232 nodes of 25 m over 5800 m): the last node counts.
        var wide = Raw(max: BoxMax with { X = MinX + 300 })!;
        Assert.Equal(120f, wide.TopAt(MinX + 280, MinY + 50));
        Assert.Equal(20f, wide.GroundReference(MinX + 300, MinY + 50, 0));
    }

    [Fact]
    public void GroundReferenceIsTheLowestValidNodeWithinTheRadius()
    {
        // 9 x 9 nodes at 1000, one low node at (1, 4), no data at (4, 4).
        var values = Enumerable.Repeat(1000f, 81).ToArray();
        values[1 + 4 * 9] = -50;
        values[4 + 4 * 9] = None;
        var grid = Raw(countX: 9, countY: 9, max: new Vec3(MinX + 800, MinY + 800, 500), read: _ => values)!;
        double y = MinY + 450;
        Assert.Equal(-50f, grid.GroundReference(MinX + 350, y));               // cell 3..4, nodes 1..6
        Assert.Equal(1000f, grid.GroundReference(MinX + 450, y));              // cell 4..5, nodes 2..7
        Assert.Equal(1000f, grid.GroundReference(MinX + 350, y, 1));
        Assert.Equal(-50f, grid.GroundReference(MinX + 450, y, 3));
    }
}
