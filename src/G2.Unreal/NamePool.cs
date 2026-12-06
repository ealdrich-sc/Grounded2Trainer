using System.Text;
using G2.Memory;

namespace G2.Unreal;

/// <summary>Reads Unreal's global FNamePool from the game process.</summary>
public sealed class NamePool
{
    private const int BlocksOffset = 0x10;   // FNameEntryAllocator: lock(8) CurrentBlock(4) ByteCursor(4) Blocks[]
    private const int BlockBytes = 0x20000;  // 65536 slots * stride 2
    private const int Stride = 2;

    private readonly IMemory _memory;
    private readonly Dictionary<int, byte[]> _blocks = new();
    private readonly Dictionary<int, string> _cache = new();

    public ulong Address { get; }

    private NamePool(IMemory memory, ulong address)
    {
        _memory = memory;
        Address = address;
    }

    /// <summary>
    /// Locates the pool by shape rather than by code signature: a global whose first block
    /// starts with the entry "None" followed by "ByteProperty".
    /// </summary>
    public static NamePool? Find(IMemory memory, ModuleImage image)
    {
        var d = image.Data;
        Span<byte> head = stackalloc byte[0x20];
        foreach (var s in image.Sections)
        {
            if (!s.Writable) continue;
            int end = Math.Min(s.Rva + s.Size, d.Length) - 0x18;
            for (int off = (s.Rva + 7) & ~7; off < end; off += 8)
            {
                uint currentBlock = BitConverter.ToUInt32(d, off + 8);
                uint cursor = BitConverter.ToUInt32(d, off + 12);
                ulong block0 = BitConverter.ToUInt64(d, off + BlocksOffset);
                if (currentBlock >= 0x2000 || cursor > BlockBytes || !Mem.IsUserPtr(block0) || image.Contains(block0)) continue;
                if (!memory.TryRead(block0, head)) continue;
                if (!IsEntry(head, 0, "None", out int next) || !IsEntry(head, next, "ByteProperty", out _)) continue;
                return new NamePool(memory, image.ToAddress(off));
            }
        }
        return null;
    }

    private static bool IsEntry(ReadOnlySpan<byte> block, int at, string expected, out int next)
    {
        next = 0;
        ushort header = BitConverter.ToUInt16(block.Slice(at, 2));
        int len = header >> 6;
        if ((header & 1) != 0 || len != expected.Length || at + 2 + len > block.Length) return false;
        if (!block.Slice(at + 2, len).SequenceEqual(Encoding.ASCII.GetBytes(expected))) return false;
        next = (at + 2 + len + Stride - 1) & ~(Stride - 1);
        return true;
    }

    /// <summary>Resolves an FName comparison index to its string ("" when invalid).</summary>
    public string Get(int index)
    {
        if (index < 0) return "";
        if (_cache.TryGetValue(index, out var cached)) return cached;
        string name = Read(index, allowReload: true);
        if (name.Length > 0) _cache[index] = name;
        return name;
    }

    /// <summary>Resolves an 8-byte FName (index + number) the way Unreal prints it, e.g. "Foo_3".</summary>
    public string Get(int index, int number)
    {
        string name = Get(index);
        return number > 0 ? $"{name}_{number - 1}" : name;
    }

    private string Read(int index, bool allowReload)
    {
        int blockIndex = index >> 16;
        int offset = (index & 0xFFFF) * Stride;
        if (!_blocks.TryGetValue(blockIndex, out var block))
        {
            if ((uint)blockIndex > _memory.Read<uint>(Address + 8)) return ""; // beyond CurrentBlock: not a real name
            ulong ptr = _memory.ReadPtr(Address + BlocksOffset + (ulong)blockIndex * 8);
            block = _memory.ReadBytes(ptr, BlockBytes);
            if (block == null) return "";
            _blocks[blockIndex] = block;
            allowReload = false;
        }
        ushort header = BitConverter.ToUInt16(block, offset);
        int len = header >> 6;
        bool wide = (header & 1) != 0;
        int bytes = wide ? len * 2 : len;
        if (len == 0 || offset + 2 + bytes > block.Length)
        {
            // The newest block keeps growing after it was cached; refresh once.
            if (!allowReload) return "";
            _blocks.Remove(blockIndex);
            return Read(index, allowReload: false);
        }
        return wide ? Encoding.Unicode.GetString(block, offset + 2, bytes) : Encoding.Latin1.GetString(block, offset + 2, bytes);
    }
}
