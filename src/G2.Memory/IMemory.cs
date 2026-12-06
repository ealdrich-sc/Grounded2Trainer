using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;

namespace G2.Memory;

/// <summary>Address space of the target process. Implemented by <see cref="ProcessMemory"/> and by test fakes.</summary>
public interface IMemory
{
    bool TryRead(ulong address, Span<byte> buffer);

    /// <summary>Writes to data pages. Use <see cref="PatchManager"/> for code.</summary>
    bool TryWrite(ulong address, ReadOnlySpan<byte> data);

    /// <summary>Writes regardless of page protection (code pages) and flushes the instruction cache.</summary>
    bool TryWriteProtected(ulong address, ReadOnlySpan<byte> data);
}

public static class Mem
{
    /// <summary>True when the value could be a user-mode pointer on x64 Windows.</summary>
    public static bool IsUserPtr(ulong p) => p >= 0x10000 && p < 0x7FFF_FFFF_FFFF;

    public static bool TryRead<T>(this IMemory m, ulong address, out T value) where T : unmanaged
    {
        value = default;
        if (!IsUserPtr(address)) return false;
        Span<byte> buf = stackalloc byte[Unsafe.SizeOf<T>()];
        if (!m.TryRead(address, buf)) return false;
        value = MemoryMarshal.Read<T>(buf);
        return true;
    }

    /// <summary>Reads a value, returning default(T) when the address is unreadable.</summary>
    public static T Read<T>(this IMemory m, ulong address) where T : unmanaged
        => m.TryRead<T>(address, out var v) ? v : default;

    public static ulong ReadPtr(this IMemory m, ulong address) => m.Read<ulong>(address);

    /// <summary>Reads count bytes, or null when unreadable.</summary>
    public static byte[]? ReadBytes(this IMemory m, ulong address, int count)
    {
        if (!IsUserPtr(address) || count < 0) return null;
        var buf = new byte[count];
        return m.TryRead(address, buf) ? buf : null;
    }

    public static bool Write<T>(this IMemory m, ulong address, T value) where T : unmanaged
    {
        if (!IsUserPtr(address)) return false;
        Span<byte> buf = stackalloc byte[Unsafe.SizeOf<T>()];
        MemoryMarshal.Write(buf, in value);
        return m.TryWrite(address, buf);
    }
}
