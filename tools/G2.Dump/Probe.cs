using System.Text;
using G2.Memory;
using G2.Unreal;
using Iced.Intel;

/// <summary>Read-only inspection commands used while researching cheats.</summary>
static class Probe
{
    public static ulong ParseHex(string s) => Convert.ToUInt64(s.StartsWith("0x", StringComparison.OrdinalIgnoreCase) ? s[2..] : s, 16);

    /// <summary>player: addresses of the local player chain.</summary>
    public static void Player(UnrealEngine ue)
    {
        void Line(string label, ulong a) => Console.WriteLine($"{label,-17}0x{a:X}  {ue.ClassNameOf(a)}  {ue.NameOf(a)}");
        Line("GameEngine", ue.GameEngine);
        Line("GameInstance", ue.GameInstance);
        Line("World", ue.World);
        Line("LocalPlayer", ue.LocalPlayer);
        Line("PlayerController", ue.PlayerController);
        Line("LocalPawn", ue.LocalPawn);
    }

    /// <summary>instances &lt;Class&gt; [max]: live objects of the class or subclasses.</summary>
    public static void Instances(UnrealEngine ue, string className, int max)
    {
        var found = ue.FindInstances(className);
        Console.WriteLine($"{found.Count} instance(s) of {className}");
        foreach (var a in found.Take(max)) Console.WriteLine($"0x{a:X}  {ue.ClassNameOf(a)}  {ue.PathOf(a)}");
    }

    /// <summary>obj &lt;address&gt; [filter]: every reflected property of the object with its current value.</summary>
    public static void Object(UnrealEngine ue, ulong address, string? filter)
    {
        var header = ue.Objects.ReadHeader(address);
        if (header == null) { Console.WriteLine("unreadable"); return; }
        Console.WriteLine($"0x{address:X}  {ue.ClassNameOf(address)}  {ue.PathOf(address)}");
        for (var s = ue.GetStruct(header.Value.Class); s != null; s = ue.GetStruct(s.Super))
        {
            var props = s.Properties.Where(p => filter == null || p.Name.Contains(filter, StringComparison.OrdinalIgnoreCase)).ToList();
            if (props.Count == 0) continue;
            Console.WriteLine($"-- {s.Name}");
            foreach (var p in props) Console.WriteLine($"  +0x{p.Offset:X4} {p.TypeText} {p.Name}{(p.IsSaveGame ? " [SaveGame]" : "")} = {Value(ue, address + (ulong)p.Offset, p)}");
        }
    }

    /// <summary>struct &lt;address&gt; &lt;StructName&gt;: decode raw memory as the named struct (for struct/array elements).</summary>
    public static void Struct(UnrealEngine ue, ulong address, string structName)
    {
        for (var s = ue.GetStruct(structName); s != null; s = ue.GetStruct(s.Super))
            foreach (var p in s.Properties) Console.WriteLine($"  +0x{p.Offset:X4} {p.TypeText} {p.Name}{(p.IsSaveGame ? " [SaveGame]" : "")} = {Value(ue, address + (ulong)p.Offset, p)}");
    }

    private static string Value(UnrealEngine ue, ulong at, PropertyInfo p)
    {
        var m = ue.Memory;
        switch (p.Type)
        {
            case "FloatProperty": return m.Read<float>(at).ToString("R");
            case "DoubleProperty": return m.Read<double>(at).ToString("R");
            case "IntProperty": return m.Read<int>(at).ToString();
            case "UInt32Property": return m.Read<uint>(at).ToString();
            case "Int64Property": return m.Read<long>(at).ToString();
            case "UInt64Property": return m.Read<ulong>(at).ToString();
            case "Int16Property": return m.Read<short>(at).ToString();
            case "UInt16Property": return m.Read<ushort>(at).ToString();
            case "Int8Property": return m.Read<sbyte>(at).ToString();
            case "ByteProperty": return m.Read<byte>(at).ToString();
            case "EnumProperty": return p.ElementSize switch { 1 => m.Read<byte>(at).ToString(), 2 => m.Read<ushort>(at).ToString(), _ => m.Read<int>(at).ToString() };
            case "BoolProperty": return ((m.Read<byte>(at) & p.BoolMask) != 0).ToString();
            case "NameProperty": return ue.Names.Get(m.Read<int>(at), m.Read<int>(at + 4));
            case "StrProperty":
            {
                int num = m.Read<int>(at + 8);
                var raw = num is > 0 and < 512 ? m.ReadBytes(m.ReadPtr(at), num * 2) : null;
                return raw == null ? "\"\"" : "\"" + Encoding.Unicode.GetString(raw).TrimEnd('\0') + "\"";
            }
            case "ArrayProperty":
                return $"[num={m.Read<int>(at + 8)} max={m.Read<int>(at + 12)} data=0x{m.ReadPtr(at):X}]";
            case "StructProperty":
                return "{" + Convert.ToHexString(m.ReadBytes(at, Math.Min(Math.Max(p.ElementSize, 0), 48)) ?? Array.Empty<byte>()) + (p.ElementSize > 48 ? "..." : "") + "}";
            case "ObjectProperty" or "ClassProperty" or "ObjectPtrProperty":
            {
                ulong o = m.ReadPtr(at);
                return o == 0 ? "null" : $"0x{o:X} ({ue.ClassNameOf(o)} {ue.NameOf(o)})";
            }
            default:
                return "raw " + Convert.ToHexString(m.ReadBytes(at, Math.Min(Math.Max(p.ElementSize, 0), 16)) ?? Array.Empty<byte>());
        }
    }

    /// <summary>disasm &lt;rva&gt; [count]: disassemble from the captured image.</summary>
    public static void Disasm(ModuleImage image, int rva, int count)
    {
        var decoder = Iced.Intel.Decoder.Create(64, new ByteArrayCodeReader(image.Data, rva, Math.Min(count * 15, image.Data.Length - rva)));
        decoder.IP = (ulong)rva; // show RVAs, so branch targets are RVAs too
        var formatter = new IntelFormatter();
        formatter.Options.RipRelativeAddresses = false;
        var output = new StringOutput();
        for (int i = 0; i < count && decoder.IP < (ulong)image.Data.Length; i++)
        {
            decoder.Decode(out var ins);
            formatter.Format(ins, output);
            string bytes = Convert.ToHexString(image.Data, (int)ins.IP, ins.Length);
            Console.WriteLine($"{ins.IP:X8}  {bytes,-30} {output.ToStringAndReset()}");
        }
    }

    /// <summary>xref &lt;rva&gt; [max]: code locations whose rel32 operand resolves to the target (calls, jumps, RIP-relative data).</summary>
    public static void Xref(ModuleImage image, int targetRva, int max)
    {
        var d = image.Data;
        int shown = 0;
        foreach (var s in image.Sections)
        {
            if (!s.Executable) continue;
            int end = Math.Min(s.Rva + s.Size, d.Length) - 4;
            for (int i = s.Rva; i < end && shown < max; i++)
            {
                // rel32 followed directly by the next instruction (no trailing immediate)
                if (i + 4 + BitConverter.ToInt32(d, i) != targetRva) continue;
                shown++;
                Console.WriteLine($"rel32 at {i:X8}  (preceding bytes {Convert.ToHexString(d, Math.Max(i - 3, 0), Math.Min(3, i))})");
            }
        }
        Console.WriteLine($"{shown} reference(s){(shown >= max ? " (limit reached)" : "")}");
    }

    /// <summary>scan "&lt;pattern&gt;" [max]: RVAs of pattern matches in executable sections.</summary>
    public static void Scan(ModuleImage image, string pattern, int max)
    {
        var hits = image.Scan(Pattern.Parse(pattern), executableOnly: true, max);
        foreach (var h in hits) Console.WriteLine($"{h - image.Base:X8}");
        Console.WriteLine($"{hits.Count} match(es){(hits.Count >= max ? " (limit reached)" : "")}");
    }
}
