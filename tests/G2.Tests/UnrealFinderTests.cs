using System.Text;
using G2.Memory;
using G2.Unreal;

namespace G2.Tests;

/// <summary>Checks that the name pool and object table are found by shape in a synthetic module.</summary>
public class UnrealFinderTests
{
    private const ulong ImageBase = 0x1_4000_0000;
    private const int DataRva = 0x1000;

    private static (FakeMemory, ModuleImage, byte[] image) BuildModule()
    {
        var mem = new FakeMemory();
        var image = mem.Map(ImageBase, 0x3000);
        image[0] = (byte)'M'; image[1] = (byte)'Z';
        BitConverter.TryWriteBytes(image.AsSpan(0x3C), 0x80);
        BitConverter.TryWriteBytes(image.AsSpan(0x80), 0x4550u);
        BitConverter.TryWriteBytes(image.AsSpan(0x86), (ushort)1);      // one section
        BitConverter.TryWriteBytes(image.AsSpan(0x94), (ushort)0xF0);   // optional header size
        int table = 0x80 + 24 + 0xF0;
        Encoding.ASCII.GetBytes(".data").CopyTo(image, table);
        BitConverter.TryWriteBytes(image.AsSpan(table + 8), 0x2000);
        BitConverter.TryWriteBytes(image.AsSpan(table + 12), DataRva);
        BitConverter.TryWriteBytes(image.AsSpan(table + 36), 0xC000_0040u);
        return (mem, null!, image);
    }

    private static int WriteEntry(byte[] block, int at, string name)
    {
        BitConverter.TryWriteBytes(block.AsSpan(at), (ushort)(name.Length << 6));
        Encoding.ASCII.GetBytes(name).CopyTo(block, at + 2);
        return (at + 2 + name.Length + 1) & ~1;
    }

    [Fact]
    public void FindsNamePoolAndResolvesNames()
    {
        var (mem, _, image) = BuildModule();
        const ulong Block0 = 0x2000_0000;
        var block = mem.Map(Block0, 0x20000);
        int next = WriteEntry(block, 0, "None");
        int health = WriteEntry(block, next, "ByteProperty");
        WriteEntry(block, health, "Health");
        BitConverter.TryWriteBytes(image.AsSpan(DataRva + 0x40 + 0x0C), 0x100u);  // byte cursor
        BitConverter.TryWriteBytes(image.AsSpan(DataRva + 0x40 + 0x10), Block0);

        var pool = NamePool.Find(mem, new ModuleImage(ImageBase, image));

        Assert.NotNull(pool);
        Assert.Equal(ImageBase + DataRva + 0x40, pool.Address);
        Assert.Equal("None", pool.Get(0));
        Assert.Equal("ByteProperty", pool.Get(next / 2));
        Assert.Equal("Health", pool.Get(health / 2));
        Assert.Equal("Health_2", pool.Get(health / 2, 3));
        Assert.Equal("", pool.Get(5 << 16)); // block beyond CurrentBlock
    }

    [Fact]
    public void FindsObjectArrayAndSnapshots()
    {
        var (mem, _, image) = BuildModule();
        const ulong ChunkTable = 0x3000_0000, Chunk0 = 0x3100_0000, ObjectsBase = 0x4000_0000;
        const int Count = 1500, ItemSize = 0x18, ObjectSize = 0x30;

        BitConverter.TryWriteBytes(mem.Map(ChunkTable, 0x10), Chunk0);
        var items = mem.Map(Chunk0, Count * ItemSize);
        var objects = mem.Map(ObjectsBase, Count * ObjectSize);
        for (int i = 0; i < Count; i++)
        {
            BitConverter.TryWriteBytes(items.AsSpan(i * ItemSize), ObjectsBase + (ulong)(i * ObjectSize));
            BitConverter.TryWriteBytes(objects.AsSpan(i * ObjectSize + ObjectArray.OffIndex), i);
            BitConverter.TryWriteBytes(objects.AsSpan(i * ObjectSize + ObjectArray.OffName), 100 + i);
        }
        int at = DataRva + 0x200;
        BitConverter.TryWriteBytes(image.AsSpan(at), ChunkTable);
        BitConverter.TryWriteBytes(image.AsSpan(at + 0x10), 0x20000);  // max elements
        BitConverter.TryWriteBytes(image.AsSpan(at + 0x14), Count);
        BitConverter.TryWriteBytes(image.AsSpan(at + 0x18), 2);        // max chunks
        BitConverter.TryWriteBytes(image.AsSpan(at + 0x1C), 1);        // chunks in use

        var array = ObjectArray.Find(mem, new ModuleImage(ImageBase, image));

        Assert.NotNull(array);
        Assert.Equal(ItemSize, array.ItemSize);
        var snapshot = array.Snapshot();
        Assert.Equal(Count, snapshot.Count);
        Assert.Equal(100 + 42, snapshot[42].NameIndex);
        Assert.Equal(ObjectsBase + 42 * ObjectSize, snapshot[42].Address);
    }
}
