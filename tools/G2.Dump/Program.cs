// Research tool for the running game. Read-only: the process is opened without write access.
//
//   G2.Dump dump [dir]                 full reflection dump + module image into dir (default ./dump)
//   G2.Dump player                     local player chain addresses
//   G2.Dump instances <Class> [max]    live objects of a class (or subclasses)
//   G2.Dump obj <address> [filter]     an object's reflected properties with current values
//   G2.Dump struct <address> <Struct>  decode raw memory as a named struct
//   G2.Dump hex <address> <length>     raw bytes
//   G2.Dump disasm <rva> [count]       disassemble game code (live)
//   G2.Dump xref <rva> [max]           code references to an RVA
//   G2.Dump scan "<pattern>" [max]     byte-pattern matches in code, e.g. "48 8B ?? 05"
//   G2.Dump init-check                 initialize every cheat read-only and list which are available
//   G2.Dump diag-objects               object-table finder diagnostics
using System.Diagnostics;
using System.Text;
using G2.Memory;
using G2.Unreal;

string command = args.Length > 0 ? args[0] : "dump";
string Arg(int i, string fallback = "") => args.Length > i ? args[i] : fallback;

if (command == "init-check")
{
    using var host = new G2.Cheats.CheatHost { ReadOnly = true };
    host.Start();
    for (int i = 0; i < 300 && !host.IsAttached; i++) Thread.Sleep(100);
    Console.WriteLine(host.StatusText);
    foreach (var e in host.Entries)
        Console.WriteLine($"{e.Status,-12} {e.Definition.Id,-32} {e.Message}");
    Console.WriteLine($"{host.Entries.Count(e => e.Status == G2.Cheats.CheatStatus.Off)} of {host.Entries.Count} available");
    return host.IsAttached ? 0 : 1;
}
using var process = ProcessMemory.Attach(readOnly: true);
if (process == null)
{
    Console.Error.WriteLine("Grounded 2 is not running. Start the game and load a save first.");
    return 1;
}

if (command == "hex")
{
    ulong at = Probe.ParseHex(Arg(1));
    var bytes = process.ReadBytes(at, (int)Probe.ParseHex(Arg(2, "40")));
    if (bytes == null) { Console.Error.WriteLine("unreadable"); return 4; }
    for (int i = 0; i < bytes.Length; i += 16)
        Console.WriteLine($"{at + (ulong)i:X}  {Convert.ToHexString(bytes, i, Math.Min(16, bytes.Length - i))}");
    return 0;
}

var sw = Stopwatch.StartNew();
var image = process.CaptureImage();

switch (command)
{
    case "disasm": Probe.Disasm(image, (int)Probe.ParseHex(Arg(1)), int.Parse(Arg(2, "40"))); return 0;
    case "xref": Probe.Xref(image, (int)Probe.ParseHex(Arg(1)), int.Parse(Arg(2, "50"))); return 0;
    case "scan": Probe.Scan(image, Arg(1), int.Parse(Arg(2, "20"))); return 0;
    case "diag-objects": Diag.Objects(process, image); return 0;
}

UnrealEngine ue;
try { ue = UnrealEngine.Attach(process, image); }
catch (InvalidOperationException ex)
{
    Console.Error.WriteLine("Unreal attach failed: " + ex.Message);
    return 2;
}

try
{
    switch (command)
    {
        case "player": Probe.Player(ue); return 0;
        case "instances": Probe.Instances(ue, Arg(1), int.Parse(Arg(2, "40"))); return 0;
        case "obj": Probe.Object(ue, Probe.ParseHex(Arg(1)), args.Length > 2 ? args[2] : null); return 0;
        case "struct": Probe.Struct(ue, Probe.ParseHex(Arg(1)), Arg(2)); return 0;
        case "dump": break;
        default: Console.Error.WriteLine($"Unknown command '{command}'. See the header of Program.cs."); return 5;
    }
}
catch (KeyNotFoundException ex)
{
    Console.Error.WriteLine(ex.Message);
    return 3;
}

string outDir = Path.GetFullPath(Arg(1, "dump"));
Directory.CreateDirectory(outDir);
Console.WriteLine($"Attached to {process.ProcessName} (pid {process.ProcessId}), base 0x{process.BaseAddress:X}, size 0x{process.ModuleSize:X}");
File.WriteAllBytes(Path.Combine(outDir, "image.bin"), image.Data);
var imageInfo = new StringBuilder($"base=0x{image.Base:X} size=0x{image.Data.Length:X}\n");
foreach (var s in image.Sections)
    imageInfo.Append($"{s.Name,-10} rva=0x{s.Rva:X8} size=0x{s.Size:X8} {(s.Executable ? "X" : "-")}{(s.Writable ? "W" : "-")}\n");
File.WriteAllText(Path.Combine(outDir, "image.txt"), imageInfo.ToString());

Console.WriteLine($"FNamePool      0x{ue.Names.Address:X} (rva 0x{ue.Names.Address - image.Base:X})");
Console.WriteLine($"ObjObjects     0x{ue.Objects.Address:X} (rva 0x{ue.Objects.Address - image.Base:X}), item size 0x{ue.Objects.ItemSize:X}, {ue.Snapshot.Count} objects");
Console.WriteLine($"Layout         {ue.Layout}");

// classes.txt: every class/struct with its own properties and functions.
int structCount = 0;
using (var w = new StreamWriter(Path.Combine(outDir, "classes.txt")))
using (var enums = new StreamWriter(Path.Combine(outDir, "enums.txt")))
using (var objects = new StreamWriter(Path.Combine(outDir, "objects.txt")))
{
    w.WriteLine($"# {process.ProcessName}  {ue.Layout}");
    w.WriteLine("# <Kind> <path> : <Super>  size  |  +offset[:boolmask] Type Name  |  fn rva=<native exec rva> Name(params)");
    foreach (var h in ue.Snapshot)
    {
        string kind = ue.NameOf(h.Class);
        string path = ue.PathOf(h.Address);
        objects.WriteLine($"{h.Index}\t0x{h.Address:X}\t{kind}\t{path}");

        if (kind.EndsWith("Enum", StringComparison.Ordinal))
        {
            enums.WriteLine($"Enum {path}");
            foreach (var (name, value) in ue.GetEnumNames(h.Address)) enums.WriteLine($"  {value,4} {name}");
            continue;
        }
        if (!(kind.EndsWith("Class", StringComparison.Ordinal) || kind.EndsWith("Struct", StringComparison.Ordinal))) continue;
        if (ue.GetStruct(h.Address) is not { } info) continue;
        structCount++;

        string super = info.Super != 0 ? ue.NameOf(info.Super) : "-";
        w.WriteLine();
        w.WriteLine($"{kind} {path} : {super}  size=0x{info.Size:X}");
        foreach (var p in info.Properties) w.WriteLine("  " + Format(p));
        foreach (var fn in ue.GetFunctions(h.Address))
        {
            string rva = image.Contains(fn.Native) ? $"0x{fn.Native - image.Base:X}" : "?";
            w.WriteLine($"  fn rva={rva} {fn.Name}({string.Join(", ", fn.Params.Select(p => $"{p.TypeText} {p.Name}"))})");
        }
    }
}
Console.WriteLine($"Wrote {structCount} classes/structs to {outDir} ({sw.ElapsedMilliseconds} ms)");
Probe.Player(ue);
if (ue.LocalPawn == 0) Console.WriteLine("No pawn: load into a save, then run again.");
return 0;

static string Format(PropertyInfo p)
{
    string at = p.Type == "BoolProperty" && p.BoolMask != 0xFF ? $"+0x{p.Offset:X4}:{p.BoolMask:X2}" : $"+0x{p.Offset:X4}";
    string dim = p.ArrayDim > 1 ? $"[{p.ArrayDim}]" : "";
    return $"{at} {p.TypeText} {p.Name}{dim}";
}
