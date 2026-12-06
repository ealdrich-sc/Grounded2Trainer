using G2.Memory;

namespace G2.Tests;

/// <summary>In-memory stand-in for a process: a set of mapped regions.</summary>
public sealed class FakeMemory : IMemory
{
    private readonly SortedDictionary<ulong, byte[]> _regions = new();
    public int ProtectedWrites { get; private set; }

    public byte[] Map(ulong address, int size)
    {
        var data = new byte[size];
        _regions[address] = data;
        return data;
    }

    private bool Locate(ulong address, int length, out byte[] region, out int offset)
    {
        foreach (var (start, data) in _regions)
        {
            if (address >= start && address + (ulong)length <= start + (ulong)data.Length)
            {
                region = data;
                offset = (int)(address - start);
                return true;
            }
        }
        region = Array.Empty<byte>();
        offset = 0;
        return false;
    }

    public bool TryRead(ulong address, Span<byte> buffer)
    {
        if (!Locate(address, buffer.Length, out var region, out int offset)) return false;
        region.AsSpan(offset, buffer.Length).CopyTo(buffer);
        return true;
    }

    public bool TryWrite(ulong address, ReadOnlySpan<byte> data)
    {
        if (!Locate(address, data.Length, out var region, out int offset)) return false;
        data.CopyTo(region.AsSpan(offset));
        return true;
    }

    public bool TryWriteProtected(ulong address, ReadOnlySpan<byte> data)
    {
        ProtectedWrites++;
        return TryWrite(address, data);
    }
}
