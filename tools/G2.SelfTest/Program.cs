// Self-test: runs every trainer option against the live game and reports what each one changed in
// game memory, whether the change held, and whether it was put back when the option was switched off.
//
// It watches the reflected properties of the player, its components, the controller, game state,
// game-mode settings, world settings, global item data, a few creatures and analyzers. For each option:
//   two "before" snapshots (differences = values the game changes on its own; ignored)
//   -> option on (or APPLY) -> wait -> "during" snapshot -> option off -> wait -> "after" snapshot.
// It proves the memory side only; whether the game honours a value still needs a look in game.
//
// Options whose effect is meant to persist (currencies, item count) are written back to their
// original values by the test afterwards.
using System.Text;
using G2.Cheats;
using G2.Memory;
using G2.Unreal;

int? holdMs = Array.IndexOf(args, "--hold") is var hi and >= 0 ? int.Parse(args[hi + 1]) : null;
var only = args.Where((a, i) => !a.StartsWith("--") && (i == 0 || args[i - 1] != "--hold")).ToHashSet();
string reportPath = Path.GetFullPath("dist/selftest.txt");

using var process = ProcessMemory.Attach();
if (process == null) { Console.Error.WriteLine("Grounded 2 is not running."); return 1; }
var ue = UnrealEngine.Attach(process, process.CaptureImage());
if (ue.LocalPawn == 0) { Console.Error.WriteLine("No player pawn: load into a save first."); return 1; }

using var host = new CheatHost();
host.Start();
for (int i = 0; i < 300 && !host.IsAttached; i++) Thread.Sleep(100);
if (!host.IsAttached) { Console.Error.WriteLine("Trainer host could not attach: " + host.StatusText); return 1; }

if (args.Contains("--teleport-trace"))
{
    // Follows the player's height for two seconds after Teleport and after Undo Teleport.
    // A +20 jump followed by a smooth fall back means the game's movement code accepted the new position.
    (double X, double Y, double Z) Position()
    {
        ulong capsule = ue.ReadObject(ue.LocalPawn, "Character", "CapsuleComponent");
        ulong at = capsule + (ulong)ue.Offset("SceneComponent", "RelativeLocation");
        return (ue.Memory.Read<double>(at), ue.Memory.Read<double>(at + 8), ue.Memory.Read<double>(at + 16));
    }
    void Trace(string id)
    {
        var start = Position();
        host.Trigger(id);
        var entry = host.Entries.First(e => e.Definition.Id == id);
        var zs = new List<double>();
        double maxDrift = 0;
        for (int i = 0; i < 66; i++)
        {
            var p = Position();
            zs.Add(p.Z - start.Z);
            maxDrift = Math.Max(maxDrift, Math.Max(Math.Abs(p.X - start.X), Math.Abs(p.Y - start.Y)));
            Thread.Sleep(30);
        }
        Console.WriteLine($"{id}: status {entry.Status} {entry.Message}");
        Console.WriteLine($"  height above start, every 30 ms: {string.Join(" ", zs.Select(z => z.ToString("0.#")))}");
        Console.WriteLine($"  peak +{zs.Max():0.#}, final {zs[^1]:0.#}, sideways drift {maxDrift:0.#}");
    }
    host.SetValue("save_location", 1);
    host.SetValue("teleport", 1);
    host.Trigger("save_location");
    if (args.Contains("--up"))
    {
        // Move the saved slot 250 units straight up so the teleport is a real displacement.
        var type = typeof(Cheat).Assembly.GetType("G2.Cheats.World.PlayerLocation")!;
        var slots = (System.Collections.IDictionary)type.GetField("Slots")!.GetValue(null)!;
        object saved = slots[1]!;
        var vt = saved.GetType();
        double Get(string n) => (double)vt.GetProperty(n)!.GetValue(saved)!;
        slots[1] = Activator.CreateInstance(vt, Get("X"), Get("Y"), Get("Z") + 250)!;
        host.SetEnabled("no_fall_damage", true);
    }
    Trace("teleport");
    Thread.Sleep(1500);
    Trace("undo_teleport");
    host.SetEnabled("no_fall_damage", false);
    return 0;
}
var watcher = new Watcher(ue);
Console.WriteLine($"Watching {watcher.Roots().Count} objects. Measuring background changes...");
var noise = new HashSet<string>();
var previous = watcher.Snapshot();
for (int i = 0; i < 4; i++)
{
    Thread.Sleep(700);
    var next = watcher.Snapshot();
    noise.UnionWith(Watcher.Diff(previous, next).Select(d => d.Key));
    previous = next;
}
Console.WriteLine($"{previous.Count} values watched, {noise.Count} change on their own and are ignored.");

var persistent = new HashSet<string> { "edit_raw_science", "edit_milk_molar", "edit_mega_milk_molar", "edit_item_amount" };
// Options that top a value up; leaving it topped up after switching off is the intended result.
var refills = new HashSet<string> { "infinite_health", "infinite_food", "infinite_water", "infinite_oxygen", "stable_body_temperature",
    "infinite_equipment_durability", "infinite_torch_duration", "infinite_analyzer_charges", "instant_item_cooldown" };

// The game must be ticking, or "the value held" proves nothing and nothing re-syncs after a write.
double Clock()
{
    ulong calendar = ue.ReadObject(ue.ReadObject(ue.World, "World", "GameState"), "SurvivalGameState", "CalendarComponent");
    return ue.Read<double>(calendar, "CalendarComponent", "CurrentTime");
}
double clock0 = Clock();
Thread.Sleep(1500);
bool paused = Clock() == clock0;
if (paused && !args.Contains("--allow-paused"))
{
    Console.Error.WriteLine("The game clock is not advancing: the game is paused (menu open, or it pauses without focus).");
    Console.Error.WriteLine("Unpause it and run again, or pass --allow-paused to test writes and restores only.");
    return 2;
}
var report = new StringBuilder();
int pass = 0, noChange = 0, bad = 0;

foreach (var entry in host.Entries)
{
    var def = entry.Definition;
    if (only.Count > 0 && !only.Contains(def.Id)) continue;
    string verdict;
    var lines = new List<string>();

    if (entry.Status is CheatStatus.Unavailable or CheatStatus.Waiting)
    {
        verdict = "UNAVAILABLE: " + entry.Message;
        bad++;
    }
    else
    {
        var a = watcher.Snapshot();
        Thread.Sleep(500);
        var b = watcher.Snapshot();
        var local = new HashSet<string>(noise);
        local.UnionWith(Watcher.Diff(a, b).Select(d => d.Key));

        if (def.DefaultValue is { } v) host.SetValue(def.Id, v);
        if (def.Kind == CheatKind.Toggle) host.SetEnabled(def.Id, true); else host.Trigger(def.Id);
        Thread.Sleep(holdMs ?? (def.Id == "infinite_analyzer_charges" ? 5000 : 1800));
        var during = watcher.Snapshot();
        var statusOn = entry.Status;
        string? messageOn = entry.Message;

        if (def.Kind == CheatKind.Toggle) host.SetEnabled(def.Id, false);
        Thread.Sleep(1200);
        var after = watcher.Snapshot();

        var changed = Watcher.Diff(b, during).Where(d => !local.Contains(d.Key)).ToList();
        var notRestored = new List<string>();
        foreach (var d in changed)
        {
            bool restored = after.TryGetValue(d.Key, out var end) && end.Raw.AsSpan().SequenceEqual(d.Before.Raw);
            lines.Add($"    {d.Key}: {d.Before.Text} -> {d.After.Text} -> {(after.TryGetValue(d.Key, out var e2) ? e2.Text : "?")}{(restored ? "" : "  (not restored)")}");
            if (!restored) notRestored.Add(d.Key);
        }

        if (statusOn == CheatStatus.Error || entry.Status == CheatStatus.Error)
        {
            verdict = "ERROR: " + (messageOn ?? entry.Message);
            bad++;
        }
        else if (changed.Count == 0)
        {
            verdict = "NO CHANGE SEEN (nothing to do in the current state, or its target is outside the watched set)";
            noChange++;
        }
        else if (persistent.Contains(def.Id))
        {
            // Meant to stick. Put the originals back so the save is left as it was found.
            int undone = 0;
            foreach (var d in changed)
                if (d.Before.Address != 0 && d.Before.Raw.Length <= 64 && process.TryWrite(d.Before.Address, d.Before.Raw)) undone++;
            verdict = $"PASS (change stuck as intended; test wrote {undone} original value(s) back)";
            pass++;
        }
        else if (def.Kind == CheatKind.Action)
        {
            verdict = "PASS (action changed the game)";
            pass++;
        }
        else if (refills.Contains(def.Id))
        {
            verdict = "PASS (topped up; staying topped up after off is intended)";
            pass++;
        }
        else if (notRestored.Count == 0)
        {
            verdict = "PASS (changed while on, restored when off)";
            pass++;
        }
        else
        {
            verdict = $"NOT RESTORED: {notRestored.Count} value(s) left changed after switching off";
            bad++;
        }
    }

    string head = $"{def.Id,-30} {verdict}";
    Console.WriteLine(head);
    foreach (var l in lines.Take(12)) Console.WriteLine(l);
    if (lines.Count > 12) Console.WriteLine($"    ... and {lines.Count - 12} more");
    report.AppendLine(head);
    foreach (var l in lines) report.AppendLine(l);
}

string summary = $"{pass} passed, {noChange} showed no change, {bad} failed{(paused ? " (game was PAUSED: writes and restores checked, holding against the game not checked)" : "")}";
Console.WriteLine(summary);
report.AppendLine(summary);
Directory.CreateDirectory(Path.GetDirectoryName(reportPath)!);
File.WriteAllText(reportPath, report.ToString());
Console.WriteLine("Report: " + reportPath);
return 0;

/// <summary>One watched value: where it lives, its bytes, and a readable rendering.</summary>
sealed record Sample(ulong Address, byte[] Raw, string Text);

sealed class Watcher(UnrealEngine ue)
{
    private const int MaxObjects = 500;

    public static List<(string Key, Sample Before, Sample After)> Diff(Dictionary<string, Sample> x, Dictionary<string, Sample> y)
    {
        var list = new List<(string, Sample, Sample)>();
        foreach (var (key, before) in x)
            if (y.TryGetValue(key, out var after) && !after.Raw.AsSpan().SequenceEqual(before.Raw)) list.Add((key, before, after));
        return list;
    }

    /// <summary>Objects to watch, labelled by how they were reached. Re-resolved on every snapshot.</summary>
    public List<(string Label, ulong Address)> Roots()
    {
        var roots = new List<(string, ulong)>();
        var seen = new HashSet<ulong>();
        void Add(string label, ulong address)
        {
            if (address != 0 && roots.Count < MaxObjects && seen.Add(address) && ue.Objects.ReadHeader(address) != null) roots.Add((label, address));
        }
        void AddWithComponents(string label, ulong address, bool followArrays)
        {
            if (address == 0) return;
            Add(label, address);
            foreach (var p in AllProperties(address))
            {
                if (p.Type != "ObjectProperty") continue;
                ulong target = ue.Memory.ReadPtr(address + (ulong)p.Offset);
                if (!ue.IsA(target, "ActorComponent")) continue;
                Add($"{label}.{p.Name}", target);
                foreach (var cp in AllProperties(target))
                {
                    ulong at = target + (ulong)cp.Offset;
                    if (cp.Type == "ObjectProperty" && ue.ClassNameOf(ue.Memory.ReadPtr(at)).Contains("Settings"))
                        Add($"{label}.{p.Name}.{cp.Name}", ue.Memory.ReadPtr(at));
                    if (followArrays && cp.Type == "ArrayProperty" && cp.Detail != null && cp.Detail.StartsWith("ObjectProperty"))
                    {
                        int i = 0;
                        foreach (ulong element in ue.ReadObjectArray(at, 80))
                            if (ue.IsA(element, "Item")) Add($"{label}.{p.Name}.{cp.Name}[{i++}]", element);
                    }
                }
            }
        }

        ulong pawn = ue.LocalPawn, controller = ue.PlayerController, world = ue.World;
        AddWithComponents("Pawn", pawn, followArrays: true);
        AddWithComponents("Controller", controller, followArrays: false);
        if (ue.FindProperty("Controller", "PlayerState") != null) Add("PlayerState", ue.ReadObject(controller, "Controller", "PlayerState"));
        AddWithComponents("GameState", ue.ReadObject(world, "World", "GameState"), followArrays: false);
        ulong level = ue.ReadObject(world, "World", "PersistentLevel");
        if (ue.FindProperty("Level", "WorldSettings") != null) Add("WorldSettings", ue.ReadObject(level, "Level", "WorldSettings"));

        int n = 0;
        foreach (ulong o in ue.FindInstances("GlobalItemData").Take(2)) Add($"GlobalItemData{n++}", o);
        n = 0;
        foreach (ulong o in ue.FindInstances("ResourceAnalyzerBuilding").Where(o => ue.IsA(o, "ResourceAnalyzerBuilding")).Take(3)) Add($"Analyzer{n++}", o);
        n = 0;
        foreach (ulong o in ue.FindInstances("SurvivalCharacter").Where(o => o != pawn && ue.IsA(o, "SurvivalCharacter") && !ue.IsA(o, "SurvivalPlayerCharacter")).Take(4)) Add($"Creature{n++}", o);
        return roots;
    }

    private IEnumerable<PropertyInfo> AllProperties(ulong obj)
    {
        if (ue.Objects.ReadHeader(obj) is not { } h) yield break;
        for (var s = ue.GetStruct(h.Class); s != null; s = ue.GetStruct(s.Super))
            foreach (var p in s.Properties) yield return p;
    }

    public Dictionary<string, Sample> Snapshot()
    {
        var result = new Dictionary<string, Sample>();
        foreach (var (label, address) in Roots())
        {
            if (ue.Objects.ReadHeader(address) is not { } h) continue;
            var top = ue.GetStruct(h.Class);
            if (top == null || top.Size <= 0 || top.Size > 0x20000) continue;
            var bytes = ue.Memory.ReadBytes(address, top.Size);
            if (bytes == null) continue;

            for (var s = top; s != null; s = ue.GetStruct(s.Super))
            {
                foreach (var p in s.Properties)
                {
                    if (p.Type.Contains("Delegate")) continue;
                    int size = p.Type == "BoolProperty" ? 1 : Math.Max(p.ElementSize, 0) * Math.Max(p.ArrayDim, 1);
                    if (size == 0 || p.Offset < 0 || p.Offset + size > bytes.Length) continue;
                    byte[] raw = bytes.AsSpan(p.Offset, size).ToArray();
                    if (p.Type == "BoolProperty") raw[0] &= p.BoolMask;
                    ulong at = address + (ulong)p.Offset;
                    string key = $"{label}.{s.Name}.{p.Name}";

                    if (p.Type is "MapProperty" or "ArrayProperty" && size >= 16)
                    {
                        // Also watch the container's contents (the first part of its buffer), not just its header.
                        int num = BitConverter.ToInt32(raw, 8);
                        ulong data = BitConverter.ToUInt64(raw, 0);
                        if (num is > 0 and < 100000 && (ue.Memory.ReadBytes(data, 0x400) ?? ue.Memory.ReadBytes(data, 0x80)) is { } content)
                            result[key + "(contents)"] = new Sample(0, content, $"#{Hash(content):X8}");
                    }
                    result[key] = new Sample(p.Type == "BoolProperty" ? 0 : at, raw, Render(p, raw));
                }
            }
        }
        return result;
    }

    private static uint Hash(byte[] data)
    {
        uint h = 2166136261;
        foreach (byte b in data) h = (h ^ b) * 16777619;
        return h;
    }

    private static string Render(PropertyInfo p, byte[] raw) => p.Type switch
    {
        "FloatProperty" when raw.Length == 4 => BitConverter.ToSingle(raw).ToString("0.###"),
        "DoubleProperty" when raw.Length == 8 => BitConverter.ToDouble(raw).ToString("0.###"),
        "IntProperty" when raw.Length == 4 => BitConverter.ToInt32(raw).ToString(),
        "BoolProperty" => (raw[0] != 0).ToString(),
        "ByteProperty" or "EnumProperty" when raw.Length == 1 => raw[0].ToString(),
        "StructProperty" when raw.Length == 24 => $"({BitConverter.ToDouble(raw, 0):0.#}, {BitConverter.ToDouble(raw, 8):0.#}, {BitConverter.ToDouble(raw, 16):0.#})",
        _ => raw.Length <= 16 ? Convert.ToHexString(raw) : $"#{Hash(raw):X8}",
    };
}
