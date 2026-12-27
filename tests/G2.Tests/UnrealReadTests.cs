using System.Text;
using G2.Memory;
using G2.Unreal;

namespace G2.Tests;

/// <summary>TArray reads and weak-pointer slot resolution against synthetic memory.</summary>
public class UnrealReadTests
{
    private const ulong Header = 0x1000_0000, Data = 0x1100_0000;

    private static FakeMemory ArrayMemory(ulong data, int num, int max, params float[] values)
    {
        var mem = new FakeMemory();
        var header = mem.Map(Header, 0x10);
        BitConverter.TryWriteBytes(header.AsSpan(0), data);
        BitConverter.TryWriteBytes(header.AsSpan(8), num);
        BitConverter.TryWriteBytes(header.AsSpan(12), max);
        var bytes = mem.Map(Data, Math.Max(4, values.Length * 4));
        for (int i = 0; i < values.Length; i++) BitConverter.TryWriteBytes(bytes.AsSpan(i * 4), values[i]);
        return mem;
    }

    [Fact]
    public void ReadArrayReturnsElements()
    {
        var mem = ArrayMemory(Data, 3, 4, 1.5f, -2f, 7f);
        Assert.Equal([1.5f, -2f, 7f], UnrealEngine.ReadArray<float>(mem, Header, 3)!);
    }

    [Fact]
    public void ReadArrayReturnsEmptyForEmptyArray()
    {
        Assert.Empty(UnrealEngine.ReadArray<float>(ArrayMemory(0, 0, 0), Header, 10)!);
        Assert.Empty(UnrealEngine.ReadArray<float>(ArrayMemory(Data, 0, 8), Header, 10)!);
    }

    [Theory]
    [InlineData(-1, 4, 10, 4)]   // negative count
    [InlineData(5, 4, 10, 5)]    // count above capacity (all 5 elements are mapped: only the header check rejects it)
    [InlineData(3, 4, 2, 3)]     // count above the caller's limit (all 3 elements are mapped)
    [InlineData(3, 3, 10, 1)]    // elements beyond the mapped data (only one float is mapped)
    public void ReadArrayRejectsInsaneHeaders(int num, int max, int maxCount, int mapped)
        => Assert.Null(UnrealEngine.ReadArray<float>(ArrayMemory(Data, num, max, Enumerable.Repeat(1f, mapped).ToArray()), Header, maxCount));

    [Fact]
    public void ReadArrayHeaderCasesWouldReadWithoutTheHeaderChecks()
    {
        // The same mapped data with a sane header reads, so the rejections above come from the header checks alone.
        Assert.Equal(5, UnrealEngine.ReadArray<float>(ArrayMemory(Data, 5, 5, Enumerable.Repeat(1f, 5).ToArray()), Header, 10)!.Length);
        Assert.Equal(3, UnrealEngine.ReadArray<float>(ArrayMemory(Data, 3, 4, Enumerable.Repeat(1f, 3).ToArray()), Header, 3)!.Length);
    }

    [Fact]
    public void ReadArrayRejectsBadDataPointerAndUnreadableHeader()
    {
        Assert.Null(UnrealEngine.ReadArray<float>(ArrayMemory(0x100, 1, 1, 1f), Header, 10));
        Assert.Null(UnrealEngine.ReadArray<float>(ArrayMemory(Data, 1, 1, 1f), 0x2000_0000, 10));
    }

    /// <summary>A module whose .data holds an object table with items {8 bytes, object pointer at +8, 8 bytes}, like this build.</summary>
    private static (FakeMemory mem, ObjectArray table, byte[] objects) BuildObjectTable()
    {
        const ulong ImageBase = 0x1_4000_0000, ChunkTable = 0x3000_0000, Chunk0 = 0x3100_0000, ObjectsBase = 0x4000_0000;
        const int DataRva = 0x1000, Count = 1500, ItemSize = 0x18, ObjectSize = 0x30;
        var mem = new FakeMemory();
        var image = mem.Map(ImageBase, 0x3000);
        image[0] = (byte)'M'; image[1] = (byte)'Z';
        BitConverter.TryWriteBytes(image.AsSpan(0x3C), 0x80);
        BitConverter.TryWriteBytes(image.AsSpan(0x80), 0x4550u);
        BitConverter.TryWriteBytes(image.AsSpan(0x86), (ushort)1);
        BitConverter.TryWriteBytes(image.AsSpan(0x94), (ushort)0xF0);
        int section = 0x80 + 24 + 0xF0;
        Encoding.ASCII.GetBytes(".data").CopyTo(image, section);
        BitConverter.TryWriteBytes(image.AsSpan(section + 8), 0x2000);
        BitConverter.TryWriteBytes(image.AsSpan(section + 12), DataRva);
        BitConverter.TryWriteBytes(image.AsSpan(section + 36), 0xC000_0040u);

        BitConverter.TryWriteBytes(mem.Map(ChunkTable, 0x10), Chunk0);
        var items = mem.Map(Chunk0, Count * ItemSize);
        var objects = mem.Map(ObjectsBase, Count * ObjectSize);
        for (int i = 0; i < Count; i++)
        {
            BitConverter.TryWriteBytes(items.AsSpan(i * ItemSize + 8), ObjectsBase + (ulong)(i * ObjectSize));
            BitConverter.TryWriteBytes(objects.AsSpan(i * ObjectSize + ObjectArray.OffIndex), i);
        }
        int at = DataRva + 0x200;
        BitConverter.TryWriteBytes(image.AsSpan(at), ChunkTable);
        BitConverter.TryWriteBytes(image.AsSpan(at + 0x10), 0x20000);
        BitConverter.TryWriteBytes(image.AsSpan(at + 0x14), Count);
        BitConverter.TryWriteBytes(image.AsSpan(at + 0x18), 2);
        BitConverter.TryWriteBytes(image.AsSpan(at + 0x1C), 1);

        var table = ObjectArray.Find(mem, new ModuleImage(ImageBase, image)) ?? throw new InvalidOperationException("table not found");
        Assert.Equal(8, table.ItemObjectOffset);
        return (mem, table, objects);
    }

    [Fact]
    public void ResolvesObjectIndexThroughTheTable()
    {
        var (_, table, objects) = BuildObjectTable();
        Assert.Equal(0x4000_0000UL + 42 * 0x30, table.Resolve(42));
        Assert.Equal(0UL, table.Resolve(-1));
        Assert.Equal(0UL, table.Resolve(1500));   // beyond Num

        // Slot 7 now holds an object whose own index disagrees (slot reused mid-read / stale entry).
        BitConverter.TryWriteBytes(objects.AsSpan(7 * 0x30 + ObjectArray.OffIndex), 8);
        Assert.Equal(0UL, table.Resolve(7));
    }
}
