namespace G2.Memory;

/// <summary>
/// Applies code patches and detours, remembering original bytes so every change can be undone.
/// Dispose (or <see cref="RestoreAll"/>) puts the game's code back exactly as it was.
/// </summary>
public sealed class PatchManager : IDisposable
{
    private readonly IMemory _memory;
    private readonly Func<ulong, int, ulong>? _allocateNear;
    private readonly Action<ulong>? _free;
    private readonly Dictionary<ulong, byte[]> _originals = new();
    private readonly Dictionary<ulong, ulong> _caves = new(); // patch site -> cave

    public PatchManager(IMemory memory, Func<ulong, int, ulong>? allocateNear = null, Action<ulong>? free = null)
    {
        _memory = memory;
        _allocateNear = allocateNear;
        _free = free;
    }

    public PatchManager(ProcessMemory process) : this(process, process.AllocateNear, process.Free) { }

    public bool IsApplied(ulong address) => _originals.ContainsKey(address);

    /// <summary>
    /// Overwrites code at address. When <paramref name="expected"/> is given, the patch is refused unless
    /// the current bytes match it (guards against a game update moving the code).
    /// </summary>
    public bool Apply(ulong address, ReadOnlySpan<byte> patch, ReadOnlySpan<byte> expected = default)
    {
        if (_originals.ContainsKey(address)) return true;
        var original = _memory.ReadBytes(address, patch.Length);
        if (original == null) return false;
        if (!expected.IsEmpty && !original.AsSpan(0, Math.Min(expected.Length, original.Length)).SequenceEqual(expected)) return false;
        if (!_memory.TryWriteProtected(address, patch)) return false;
        _originals[address] = original;
        return true;
    }

    /// <summary>
    /// Redirects execution at <paramref name="address"/> into a new code cave. The cave runs
    /// <paramref name="buildBody"/>'s code, then jumps back to address + stolenLength.
    /// The body must itself reproduce any stolen instructions it still needs (position-dependent
    /// instructions cannot be copied blindly). stolenLength must be at least 5 and end on an instruction boundary.
    /// </summary>
    /// <param name="buildBody">Given the cave address, returns the machine code to place there.</param>
    /// <returns>The cave address, or 0 on failure.</returns>
    public ulong Detour(ulong address, int stolenLength, Func<ulong, byte[]> buildBody, int caveSize = 0x1000)
    {
        if (_caves.TryGetValue(address, out var existing)) return existing;
        if (stolenLength < 5 || _allocateNear == null) return 0;

        ulong cave = _allocateNear(address, caveSize);
        if (cave == 0) return 0;

        byte[] body = buildBody(cave);
        var code = new byte[body.Length + 5];
        body.CopyTo(code, 0);
        WriteJmp(code, body.Length, cave + (ulong)body.Length, address + (ulong)stolenLength);

        var site = new byte[stolenLength];
        Array.Fill(site, (byte)0x90);
        WriteJmp(site, 0, address, cave);

        if (code.Length > caveSize || !_memory.TryWrite(cave, code) || !Apply(address, site))
        {
            _free?.Invoke(cave);
            return 0;
        }
        _caves[address] = cave;
        return cave;
    }

    public bool Restore(ulong address)
    {
        if (!_originals.TryGetValue(address, out var original)) return true;
        if (!_memory.TryWriteProtected(address, original)) return false;
        _originals.Remove(address);
        // The cave is intentionally not freed here: a game thread may still be executing inside it.
        _caves.Remove(address);
        return true;
    }

    public void RestoreAll()
    {
        foreach (var address in _originals.Keys.ToArray()) Restore(address);
    }

    public void Dispose() => RestoreAll();

    private static void WriteJmp(byte[] buffer, int offset, ulong from, ulong to)
    {
        long rel = (long)to - (long)(from + 5);
        if (rel is > int.MaxValue or < int.MinValue) throw new InvalidOperationException("Jump target out of rel32 range.");
        buffer[offset] = 0xE9;
        BitConverter.TryWriteBytes(buffer.AsSpan(offset + 1, 4), (int)rel);
    }
}
