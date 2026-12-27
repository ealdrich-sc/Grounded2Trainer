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
//   G2.Dump elevation [x y]            top-surface height grid; top and ground reference at x,y or at the player (with capsule and floor)
//   G2.Dump waypoint                   map markers (registered waypoints and replicated list) and the waypoint the trainer would use
//   G2.Dump init-check                initialize every cheat read-only and list which are available
//   G2.Dump diag-objects               object-table finder diagnostics
using System.Diagnostics;
using System.Globalization;
using System.Text;
using G2.Cheats.World;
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
        case "elevation": return Elevation(ue, args);
        case "waypoint": return WaypointInfo(ue);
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

static string Height(float? v) => v is { } h ? h.ToString("F1") : "no data";

// elevation [x y]: the SurvivalWorldSettings height grid (top surface seen from above) and what Teleport to Waypoint takes
// from it at x,y, or at the local player next to the player's real floor (CurrentFloor is only refreshed while Walking).
static int Elevation(UnrealEngine ue, string[] args)
{
    ElevationGrid.Validate(ue);
    ulong settings = WorldChain.WorldSettings(ue);
    Console.WriteLine($"WorldSettings     0x{settings:X}  {ue.ClassNameOf(settings)}");
    var grid = ElevationGrid.Read(ue, settings);
    if (grid == null) { Console.WriteLine("No sane elevation grid (absent, empty or failed validation)."); return 4; }
    Console.WriteLine($"Spacing           {grid.Spacing:R}");
    Console.WriteLine($"Bounds            min ({grid.Min.X:F1}, {grid.Min.Y:F1}, {grid.Min.Z:F1})  max ({grid.Max.X:F1}, {grid.Max.Y:F1}, {grid.Max.Z:F1})");
    Console.WriteLine($"Counts            {grid.CountX} x {grid.CountY}");
    Console.WriteLine($"Values            {Height(grid.MinValue)} .. {Height(grid.MaxValue)}, {grid.NoDataCount} of {grid.CountX * grid.CountY} nodes have no data");

    if (args.Length > 2)
    {
        double x = double.Parse(args[1], CultureInfo.InvariantCulture), y = double.Parse(args[2], CultureInfo.InvariantCulture);
        Console.WriteLine($"At                ({x:F1}, {y:F1}){(grid.Contains(x, y) ? "" : "  (outside bounds)")}");
        Console.WriteLine($"TopAt             {Height(grid.TopAt(x, y))}");
        Console.WriteLine($"GroundReference   {Height(grid.GroundReference(x, y, SafeArrival.GroundRadiusCells))}");
        return 0;
    }

    ulong pawn = ue.LocalPawn;
    ulong root = ue.ReadObject(pawn, "Actor", "RootComponent");
    if (root == 0) { Console.WriteLine("No player in the world; pass x y."); return 4; }
    var at = ue.Read<Vec3>(root, "SceneComponent", "RelativeLocation"); // unattached root: its world location
    float? top = grid.TopAt(at.X, at.Y), ground = grid.GroundReference(at.X, at.Y, SafeArrival.GroundRadiusCells);
    string Above(double z) => $"{Height((float?)(z - top))} above top, {Height((float?)(z - ground))} above ground reference";
    Console.WriteLine($"Player            ({at.X:F1}, {at.Y:F1}, {at.Z:F1}) capsule centre{(grid.Contains(at.X, at.Y) ? "" : "  (outside bounds)")}");
    Console.WriteLine($"TopAt             {Height(top)}");
    Console.WriteLine($"GroundReference   {Height(ground)}");
    ulong capsule = ue.ReadObject(pawn, "Character", "CapsuleComponent");
    if (capsule != 0)
    {
        float half = ue.Read<float>(capsule, "CapsuleComponent", "CapsuleHalfHeight");
        Console.WriteLine($"CapsuleHalfHeight {half:F1}  (capsule bottom {at.Z - half:F1}: {Above(at.Z - half)})");
    }
    ulong cmc = WorldChain.Movement(ue, pawn);
    if (cmc == 0) { Console.WriteLine("Pawn has no CharacterMovementComponent."); return 0; }
    Console.WriteLine($"MovementMode      {ue.Read<byte>(cmc, "CharacterMovementComponent", "MovementMode")}  (1 Walking, 3 Falling, 4 Swimming, 5 Flying, 6 Custom)");
    ulong floor = cmc + (ulong)ue.Offset("CharacterMovementComponent", "CurrentFloor");
    var impact = ue.Memory.Read<Vec3>(floor + (ulong)ue.Offset("FindFloorResult", "HitResult") + (ulong)ue.Offset("HitResult", "ImpactPoint"));
    Console.WriteLine($"CurrentFloor      bBlockingHit={ue.ReadBool(floor, "FindFloorResult", "bBlockingHit")} bWalkableFloor={ue.ReadBool(floor, "FindFloorResult", "bWalkableFloor")} " +
                      $"FloorDist={ue.Read<float>(floor, "FindFloorResult", "FloorDist"):F2}");
    Console.WriteLine($"  ImpactPoint     ({impact.X:F1}, {impact.Y:F1}, {impact.Z:F1})  ({Above(impact.Z)})");
    // What the floor is made of: terrain (a Landscape collision component) or some object's mesh.
    ulong hit = floor + (ulong)ue.Offset("FindFloorResult", "HitResult");
    ulong floorComponent = ue.ResolveWeak(hit + (ulong)ue.Offset("HitResult", "Component"));
    Console.WriteLine(floorComponent == 0
        ? "  Floor component (does not resolve)"
        : $"  Floor component 0x{floorComponent:X}  {ue.ClassNameOf(floorComponent)}  {ue.PathOf(floorComponent)}");
    return 0;
}

// waypoint: every HUD marker in RegisteredPlayerWaypointMarkerData and ReplicatedMarkerList, who owns it as far as the
// trainer can tell, which one Teleport to Waypoint would use, and the top surface and ground reference there.
static int WaypointInfo(UnrealEngine ue)
{
    Waypoint.Validate(ue);
    if (Waypoint.Scan(ue) is not { } scan) { Console.WriteLine("No SurvivalGameState / HUDMarkerManagerComponent (load into a save)."); return 4; }
    Console.WriteLine($"GameState         0x{scan.GameState:X}  {ue.ClassNameOf(scan.GameState)}");
    Console.WriteLine($"MarkerManager     0x{scan.Manager:X}");
    Console.WriteLine($"Local PlayerState 0x{scan.LocalState:X}  {(scan.LocalState != 0 ? ue.ClassNameOf(scan.LocalState) : "-")}  PlayerGuid {scan.LocalGuid}");
    Console.WriteLine($"PlayerWaypoint    MarkerType {scan.WaypointType}");

    void List(string title, MarkerRecord[]? markers)
    {
        Console.WriteLine();
        Console.WriteLine(markers == null ? $"{title}: unreadable" : $"{title}: {markers.Length} marker(s)");
        foreach (var m in markers ?? [])
        {
            string reference = m.ReferenceObject == 0 ? "unresolved" : $"0x{m.ReferenceObject:X} {ue.ClassNameOf(m.ReferenceObject)}";
            Console.WriteLine($"  0x{m.Address:X}  type {m.Type,2}{(m.Type == scan.WaypointType ? " (PlayerWaypoint)" : "")}  " +
                              $"at ({m.Location.X:F1}, {m.Location.Y:F1}, {m.Location.Z:F1})");
            Console.WriteLine($"      ReferenceActor {reference}  RestrictedToPlayer {m.RestrictedTo}  " +
                              $"owner {Waypoint.OwnerOf(m, scan.LocalState, scan.LocalGuid)}");
        }
    }
    List("RegisteredPlayerWaypointMarkerData", scan.Registered);
    List("ReplicatedMarkerList", scan.Replicated);

    Console.WriteLine();
    if (Waypoint.Pick(scan) is not { } picked) { Console.WriteLine("Picked            none (no waypoint attributable to the local player)."); return 0; }
    var p = picked.Location;
    Console.WriteLine($"Picked            0x{picked.Address:X} at ({p.X:F1}, {p.Y:F1}, {p.Z:F1}){(Waypoint.IsSane(p) ? "" : "  NOT A VALID POSITION")}");
    ElevationGrid.Validate(ue);
    var grid = ElevationGrid.Read(ue, WorldChain.WorldSettings(ue));
    if (grid == null) { Console.WriteLine("Elevation grid    not readable; the option would refuse"); return 0; }
    float? top = grid.TopAt(p.X, p.Y), blend = grid.HeightAt(p.X, p.Y);
    Console.WriteLine($"TopAt             {Height(top)}{(top == null ? "  (outside the mapped area; the option would refuse)" : "")}");
    Console.WriteLine($"GroundReference   {Height(grid.GroundReference(p.X, p.Y, SafeArrival.GroundRadiusCells))}");
    Console.WriteLine($"Game lookup       {Height(blend)}{(blend is { } h ? $"  (waypoint Z - lookup = {p.Z - h:F1}; about 0 when the grid is read right)" : "")}");
    Console.WriteLine($"No-data nodes     {grid.NoDataCount} of {grid.CountX * grid.CountY}");
    return 0;
}
