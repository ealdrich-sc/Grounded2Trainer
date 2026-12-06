using System.Globalization;

namespace G2.Memory;

/// <summary>Byte pattern with wildcards, e.g. "48 8B 05 ?? ?? ?? ?? 48 85 C0".</summary>
public sealed class Pattern
{
    private readonly byte[] _bytes;
    private readonly bool[] _wild;
    private readonly int _anchor; // index of first non-wildcard byte

    public int Length => _bytes.Length;

    private Pattern(byte[] bytes, bool[] wild)
    {
        _bytes = bytes;
        _wild = wild;
        _anchor = Array.IndexOf(wild, false);
        if (_anchor < 0) throw new FormatException("Pattern has no fixed bytes.");
    }

    public static Pattern Parse(string text)
    {
        var parts = text.Split((char[]?)null, StringSplitOptions.RemoveEmptyEntries);
        if (parts.Length == 0) throw new FormatException("Empty pattern.");
        var bytes = new byte[parts.Length];
        var wild = new bool[parts.Length];
        for (int i = 0; i < parts.Length; i++)
        {
            if (parts[i] is "?" or "??") wild[i] = true;
            else if (parts[i].Length == 2 && byte.TryParse(parts[i], NumberStyles.HexNumber, CultureInfo.InvariantCulture, out var b)) bytes[i] = b;
            else throw new FormatException($"Bad pattern token '{parts[i]}'.");
        }
        return new Pattern(bytes, wild);
    }

    /// <summary>Index of the first match at or after start, or -1.</summary>
    public int Find(ReadOnlySpan<byte> data, int start = 0)
    {
        int last = data.Length - _bytes.Length;
        int i = start;
        while (i <= last)
        {
            int hit = data.Slice(i + _anchor, last - i + 1).IndexOf(_bytes[_anchor]);
            if (hit < 0) return -1;
            i += hit;
            if (MatchesAt(data, i)) return i;
            i++;
        }
        return -1;
    }

    public List<int> FindAll(ReadOnlySpan<byte> data, int max = int.MaxValue)
    {
        var hits = new List<int>();
        for (int i = Find(data); i >= 0 && hits.Count < max; i = Find(data, i + 1)) hits.Add(i);
        return hits;
    }

    private bool MatchesAt(ReadOnlySpan<byte> data, int at)
    {
        for (int k = 0; k < _bytes.Length; k++)
            if (!_wild[k] && data[at + k] != _bytes[k]) return false;
        return true;
    }
}
