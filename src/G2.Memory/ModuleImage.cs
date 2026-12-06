using System.Text;

namespace G2.Memory;

public sealed record ImageSection(string Name, int Rva, int Size, bool Executable, bool Writable);

/// <summary>
/// Snapshot of the game's main module as mapped in memory. The exe cannot be read from disk
/// (GDK protection), so this snapshot is what signatures and disassembly run against.
/// Offsets into <see cref="Data"/> are RVAs.
/// </summary>
public sealed class ModuleImage
{
    public ulong Base { get; }
    public byte[] Data { get; }
    public IReadOnlyList<ImageSection> Sections { get; }

    public ModuleImage(ulong baseAddress, byte[] data)
    {
        Base = baseAddress;
        Data = data;
        Sections = ParseSections(data);
    }

    /// <summary>Reads the module page by page; unreadable pages stay zero.</summary>
    public static ModuleImage Capture(IMemory memory, ulong baseAddress, int size)
    {
        const int Chunk = 0x10000, Page = 0x1000;
        var data = new byte[size];
        for (int off = 0; off < size; off += Chunk)
        {
            int len = Math.Min(Chunk, size - off);
            if (memory.TryRead(baseAddress + (ulong)off, data.AsSpan(off, len))) continue;
            for (int p = off; p < off + len; p += Page)
                memory.TryRead(baseAddress + (ulong)p, data.AsSpan(p, Math.Min(Page, size - p)));
        }
        return new ModuleImage(baseAddress, data);
    }

    public bool Contains(ulong address) => address >= Base && address < Base + (ulong)Data.Length;

    public ulong ToAddress(int rva) => Base + (ulong)rva;

    /// <summary>Absolute addresses of every match, optionally limited to executable sections.</summary>
    public List<ulong> Scan(Pattern pattern, bool executableOnly = true, int max = 64)
    {
        var hits = new List<ulong>();
        foreach (var s in Sections)
        {
            if (executableOnly && !s.Executable) continue;
            int len = Math.Min(s.Size, Data.Length - s.Rva);
            if (len <= 0) continue;
            foreach (int i in pattern.FindAll(Data.AsSpan(s.Rva, len), max - hits.Count))
                hits.Add(ToAddress(s.Rva + i));
            if (hits.Count >= max) break;
        }
        return hits;
    }

    /// <summary>Resolves a RIP-relative operand: the rel32 at instruction+operandOffset, relative to instruction end.</summary>
    public ulong ResolveRip(ulong instruction, int operandOffset, int instructionLength)
    {
        int rva = checked((int)(instruction - Base));
        int rel = BitConverter.ToInt32(Data, rva + operandOffset);
        return instruction + (ulong)instructionLength + (ulong)(long)rel;
    }

    private static List<ImageSection> ParseSections(byte[] d)
    {
        var list = new List<ImageSection>();
        if (d.Length < 0x400 || d[0] != (byte)'M' || d[1] != (byte)'Z') return list;
        int pe = BitConverter.ToInt32(d, 0x3C);
        if (pe <= 0 || pe + 0x108 > d.Length || BitConverter.ToUInt32(d, pe) != 0x4550) return list;
        int count = BitConverter.ToUInt16(d, pe + 6);
        int optSize = BitConverter.ToUInt16(d, pe + 20);
        int table = pe + 24 + optSize;
        for (int i = 0; i < count && table + 40 <= d.Length; i++, table += 40)
        {
            string name = Encoding.ASCII.GetString(d, table, 8).TrimEnd('\0');
            int vsize = BitConverter.ToInt32(d, table + 8);
            int rva = BitConverter.ToInt32(d, table + 12);
            uint ch = BitConverter.ToUInt32(d, table + 36);
            list.Add(new ImageSection(name, rva, vsize, (ch & 0x2000_0000) != 0, (ch & 0x8000_0000) != 0));
        }
        return list;
    }
}
