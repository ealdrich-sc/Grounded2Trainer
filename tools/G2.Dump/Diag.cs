using G2.Memory;

/// <summary>Developer diagnostics for calibrating the Unreal finders against a new game build.</summary>
static class Diag
{
    public sealed class NoMemory : IMemory
    {
        public bool TryRead(ulong address, Span<byte> buffer) => false;
        public bool TryWrite(ulong address, ReadOnlySpan<byte> data) => false;
        public bool TryWriteProtected(ulong address, ReadOnlySpan<byte> data) => false;
    }

    /// <summary>Prints loosely matching object-table candidates with what their first chunk holds.</summary>
    public static void Objects(IMemory memory, ModuleImage image)
    {
        var d = image.Data;
        int shown = 0;
        foreach (var s in image.Sections)
        {
            if (!s.Writable) continue;
            int end = Math.Min(s.Rva + s.Size, d.Length) - 0x20;
            for (int off = (s.Rva + 7) & ~7; off < end && shown < 40; off += 8)
            {
                ulong objects = BitConverter.ToUInt64(d, off);
                int max = BitConverter.ToInt32(d, off + 0x10), num = BitConverter.ToInt32(d, off + 0x14);
                int maxChunks = BitConverter.ToInt32(d, off + 0x18), numChunks = BitConverter.ToInt32(d, off + 0x1C);
                if (!Mem.IsUserPtr(objects) || image.Contains(objects)) continue;
                if (num < 1000 || num > max || max > 0x0400_0000) continue;
                if (numChunks < 1 || numChunks > 4096 || maxChunks < numChunks || maxChunks > 0x10000) continue;
                shown++;
                ulong chunk0 = memory.ReadPtr(objects);
                Console.WriteLine($"rva 0x{off:X} [{s.Name}] objects=0x{objects:X} max={max} num={num} maxChunks={maxChunks} numChunks={numChunks} chunk0=0x{chunk0:X}");
                if (memory.ReadBytes(chunk0, 0x60) is not { } items) { Console.WriteLine("   chunk0 unreadable"); continue; }
                Console.WriteLine("   items: " + Convert.ToHexString(items));
                ulong first = BitConverter.ToUInt64(items, 0);
                if (memory.ReadBytes(first, 0x30) is { } obj) Console.WriteLine("   obj0:  " + Convert.ToHexString(obj));
            }
        }
        Console.WriteLine($"{shown} candidate(s)");
    }
}
