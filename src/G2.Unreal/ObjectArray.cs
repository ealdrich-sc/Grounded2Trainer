using G2.Memory;

namespace G2.Unreal;

/// <summary>Header fields common to every UObject.</summary>
public readonly record struct ObjectHeader(ulong Address, int Index, ulong Class, int NameIndex, int NameNumber, ulong Outer);

/// <summary>Reads Unreal's global object table (FUObjectArray / FChunkedFixedUObjectArray).</summary>
public sealed class ObjectArray
{
    public const int OffIndex = 0x0C, OffClass = 0x10, OffName = 0x18, OffOuter = 0x20, HeaderSize = 0x28;
    private const int ChunkElements = 0x10000;

    private readonly IMemory _memory;

    /// <summary>Address of the embedded FChunkedFixedUObjectArray (Objects**, PreAllocated, Max, Num, MaxChunks, NumChunks).</summary>
    public ulong Address { get; }
    public int ItemSize { get; }
    /// <summary>Offset of the UObject pointer inside each table item (0 on older engines, 8 on newer ones).</summary>
    public int ItemObjectOffset { get; }

    private ObjectArray(IMemory memory, ulong address, int itemSize, int itemObjectOffset)
    {
        _memory = memory;
        Address = address;
        ItemSize = itemSize;
        ItemObjectOffset = itemObjectOffset;
    }

    public int Count => _memory.Read<int>(Address + 0x14);

    /// <summary>Locates the table by shape: consistent element/chunk counts, and objects whose InternalIndex matches their slot.</summary>
    public static ObjectArray? Find(IMemory memory, ModuleImage image)
    {
        var d = image.Data;
        foreach (var s in image.Sections)
        {
            if (!s.Writable) continue;
            int end = Math.Min(s.Rva + s.Size, d.Length) - 0x20;
            for (int off = (s.Rva + 7) & ~7; off < end; off += 8)
            {
                ulong objects = BitConverter.ToUInt64(d, off);
                int max = BitConverter.ToInt32(d, off + 0x10), num = BitConverter.ToInt32(d, off + 0x14);
                int maxChunks = BitConverter.ToInt32(d, off + 0x18), numChunks = BitConverter.ToInt32(d, off + 0x1C);
                if (!Mem.IsUserPtr(objects) || image.Contains(objects)) continue;
                if (num < 1000 || num > max || max > 0x0400_0000) continue;
                if (numChunks < 1 || numChunks > maxChunks) continue;
                // Chunks are never released, so more can be in use than the current count needs.
                if (numChunks < (num + ChunkElements - 1) / ChunkElements) continue;
                if (maxChunks != max / ChunkElements && maxChunks != max / ChunkElements + 1) continue;

                ulong chunk0 = memory.ReadPtr(objects);
                foreach (int itemSize in new[] { 0x18, 0x10, 0x14, 0x20 })
                    foreach (int objectOffset in new[] { 0, 8 })
                        if (objectOffset + 8 <= itemSize && LooksValid(memory, chunk0, itemSize, objectOffset))
                            return new ObjectArray(memory, image.ToAddress(off), itemSize, objectOffset);
            }
        }
        return null;
    }

    private static bool LooksValid(IMemory memory, ulong chunk0, int itemSize, int objectOffset)
    {
        if (!Mem.IsUserPtr(chunk0)) return false;
        for (int i = 0; i < 6; i++)
        {
            ulong obj = memory.ReadPtr(chunk0 + (ulong)(i * itemSize + objectOffset));
            if (!memory.TryRead<int>(obj + OffIndex, out int index) || index != i) return false;
        }
        return true;
    }

    /// <summary>Reads the header of every live object. Takes on the order of a second for a full game.</summary>
    public List<ObjectHeader> Snapshot()
    {
        int count = Count;
        var result = new List<ObjectHeader>(count);
        ulong chunkTable = _memory.ReadPtr(Address);
        Span<byte> header = stackalloc byte[HeaderSize];
        for (int first = 0; first < count; first += ChunkElements)
        {
            int n = Math.Min(ChunkElements, count - first);
            ulong chunk = _memory.ReadPtr(chunkTable + (ulong)(first / ChunkElements) * 8);
            var items = _memory.ReadBytes(chunk, n * ItemSize);
            if (items == null) continue;
            for (int i = 0; i < n; i++)
            {
                ulong obj = BitConverter.ToUInt64(items, i * ItemSize + ItemObjectOffset);
                if (!Mem.IsUserPtr(obj) || !_memory.TryRead(obj, header)) continue;
                int index = BitConverter.ToInt32(header.Slice(OffIndex));
                if (index != first + i) continue; // slot was reused mid-read
                result.Add(new ObjectHeader(obj, index,
                    BitConverter.ToUInt64(header.Slice(OffClass)),
                    BitConverter.ToInt32(header.Slice(OffName)),
                    BitConverter.ToInt32(header.Slice(OffName + 4)),
                    BitConverter.ToUInt64(header.Slice(OffOuter))));
            }
        }
        return result;
    }

    /// <summary>The object pointer stored in table slot <paramref name="index"/> (0 when out of range or unreadable).</summary>
    public ulong ObjectAt(int index)
    {
        if (index < 0 || index >= Count) return 0;
        ulong chunk = _memory.ReadPtr(_memory.ReadPtr(Address) + (ulong)(index / ChunkElements) * 8);
        if (!Mem.IsUserPtr(chunk)) return 0;
        ulong obj = _memory.ReadPtr(chunk + (ulong)((index % ChunkElements) * ItemSize + ItemObjectOffset));
        return Mem.IsUserPtr(obj) ? obj : 0;
    }

    /// <summary>The live object in slot <paramref name="index"/>, verified by its own InternalIndex; 0 otherwise.</summary>
    public ulong Resolve(int index)
    {
        ulong obj = ObjectAt(index);
        return obj != 0 && ReadHeader(obj) is { } h && h.Index == index ? obj : 0;
    }

    public ObjectHeader? ReadHeader(ulong obj)
    {
        Span<byte> header = stackalloc byte[HeaderSize];
        if (!Mem.IsUserPtr(obj) || !_memory.TryRead(obj, header)) return null;
        return new ObjectHeader(obj, BitConverter.ToInt32(header.Slice(OffIndex)),
            BitConverter.ToUInt64(header.Slice(OffClass)),
            BitConverter.ToInt32(header.Slice(OffName)),
            BitConverter.ToInt32(header.Slice(OffName + 4)),
            BitConverter.ToUInt64(header.Slice(OffOuter)));
    }
}
