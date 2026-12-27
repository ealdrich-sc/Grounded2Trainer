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
// original values by the test afterwards. Teleport to Waypoint is skipped: it really moves the player
// across the map and runs for seconds; --waypoint-trace exercises it on its own.
//
//   G2.SelfTest [ids...] [--hold ms] [--allow-paused]   every option, or only the ids given
//   G2.SelfTest --teleport-trace [--up]                 player height through Teleport and Undo Teleport
//   G2.SelfTest --goto x y z                            Teleport to that capsule centre, sampled every 50 ms; stays there
//   G2.SelfTest --waypoint-trace [--at x y] [--stay]    Teleport to Waypoint, sampled every 50 ms, then Undo Teleport;
//                                                       --at goes to that X,Y instead of the map waypoint
using System.Diagnostics;
using System.Globalization;
using System.Text;
using G2.Cheats;
using G2.Cheats.World;
using G2.Memory;
using G2.Unreal;

// Arguments are checked before attaching, so a typo never touches the game.
string[] knownFlags = ["--hold", "--allow-paused", "--teleport-trace", "--up", "--waypoint-trace", "--stay", "--goto", "--at"];
int holdIndex = Array.IndexOf(args, "--hold");
int? holdMs = null;
if (holdIndex >= 0)
{
    if (holdIndex + 1 >= args.Length || !int.TryParse(args[holdIndex + 1], out int hold) || hold < 0)
    {
        Console.Error.WriteLine("--hold needs a number of milliseconds, e.g. --hold 3000.");
        return 2;
    }
    holdMs = hold;
}
if (args.FirstOrDefault(a => a.StartsWith("--") && !knownFlags.Contains(a)) is { } unknown)
{
    Console.Error.WriteLine($"Unknown option {unknown}. Known: {string.Join(" ", knownFlags)}.");
    return 2;
}
bool waypointTrace = args.Contains("--waypoint-trace");
// The numbers right after a flag, up to the next flag; null unless there are exactly that many, all sane world coordinates.
double[]? Coordinates(int flagIndex, int count)
{
    double[] n = args.Skip(flagIndex + 1).TakeWhile(a => !a.StartsWith("--"))
        .Select(a => double.TryParse(a, NumberStyles.Float, CultureInfo.InvariantCulture, out double v) ? v : double.NaN).ToArray();
    return n.Length == count && n.All(v => Math.Abs(v) <= 1_000_000) ? n : null; // the comparison is false for NaN
}
Vec3? atSpot = null;
int atIndex = Array.IndexOf(args, "--at");
if (atIndex >= 0)
{
    if (!waypointTrace || Coordinates(atIndex, 2) is not { } n)
    {
        Console.Error.WriteLine("--at needs --waypoint-trace and exactly two numbers: --waypoint-trace --at -31500 36900");
        return 2;
    }
    atSpot = new Vec3(n[0], n[1], 0);
}
if (waypointTrace && args.Contains("--teleport-trace"))
{
    Console.Error.WriteLine("--waypoint-trace and --teleport-trace are separate runs; pass one of them.");
    return 2;
}
Vec3? gotoSpot = null;
int gotoIndex = Array.IndexOf(args, "--goto");
if (gotoIndex >= 0)
{
    if (args.Length != 4 || Coordinates(gotoIndex, 3) is not { } n)
    {
        Console.Error.WriteLine("--goto needs exactly three numbers and nothing else, the capsule centre: --goto -31878.0 36623.1 -374.6");
        return 2;
    }
    gotoSpot = new Vec3(n[0], n[1], n[2]);
}
if (args.Contains("--stay") && !waypointTrace)
{
    Console.Error.WriteLine("--stay only applies to --waypoint-trace.");
    return 2;
}
var only = args.Where((a, i) => !a.StartsWith("--") && (i == 0 || args[i - 1] != "--hold")).ToHashSet();
string reportPath = Path.GetFullPath("dist/selftest.txt");
// Actions the general run never triggers, with the reason printed in their place.
var traceOnly = new Dictionary<string, string>
{
    ["teleport_waypoint"] = "really teleports the player when a waypoint is set and runs for seconds; only exercised by --waypoint-trace",
};

using var process = ProcessMemory.Attach();
if (process == null) { Console.Error.WriteLine("Grounded 2 is not running."); return 1; }
var ue = UnrealEngine.Attach(process, process.CaptureImage());
if (ue.LocalPawn == 0) { Console.Error.WriteLine("No player pawn: load into a save first."); return 1; }

using var host = new CheatHost();
host.Start();
for (int i = 0; i < 300 && !host.IsAttached; i++) Thread.Sleep(100);
if (!host.IsAttached) { Console.Error.WriteLine("Trainer host could not attach: " + host.StatusText); return 1; }

// Location actions are busy until the player has landed; false when still busy after the cap.
double knownSpotCap = SafeArrival.KnownSpotTimeout + SafeArrival.ReturnTimeout + 2; // 30 s: such an arrival and its way back end before this
bool WaitUntilIdle(string id, double seconds)
{
    var entry = host.Entries.First(e => e.Definition.Id == id);
    for (var wait = Stopwatch.StartNew(); entry.Status == CheatStatus.On; Thread.Sleep(50))
        if (wait.Elapsed.TotalSeconds >= seconds) return false;
    return true;
}

if (args.Contains("--teleport-trace"))
{
    // Follows the player's height through Teleport and Undo Teleport until one second after each has finished.
    // Held about +20 up, then a smooth fall back, means the game's movement code accepted the new position.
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
        var time = Stopwatch.StartNew();
        double? finished = null;
        while (finished == null || time.Elapsed.TotalSeconds < finished + 1)
        {
            if (finished == null && (entry.Status != CheatStatus.On || time.Elapsed.TotalSeconds >= knownSpotCap)) finished = time.Elapsed.TotalSeconds;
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

// The game must be ticking, or "the value held" proves nothing and nothing re-syncs after a write.
double Clock()
{
    ulong calendar = ue.ReadObject(ue.ReadObject(ue.World, "World", "GameState"), "SurvivalGameState", "CalendarComponent");
    return ue.Read<double>(calendar, "CalendarComponent", "CurrentTime");
}
double clock0 = Clock();
Thread.Sleep(1500);
bool paused = Clock() == clock0;
if (paused && (waypointTrace || gotoSpot != null))
{
    // A paused game never moves the player, so the arrival could only time out.
    Console.Error.WriteLine("The game clock is not advancing: the game is paused (menu open, or it pauses without focus).");
    Console.Error.WriteLine("Unpause it and run again; this trace needs a running game (--allow-paused does not apply).");
    return 2;
}
if (paused && !args.Contains("--allow-paused"))
{
    Console.Error.WriteLine("The game clock is not advancing: the game is paused (menu open, or it pauses without focus).");
    Console.Error.WriteLine("Unpause it and run again, or pass --allow-paused to test writes and restores only.");
    return 2;
}

if (waypointTrace || gotoSpot != null)
{
    // Follows Teleport to Waypoint through its whole arrival (top landing, then the search for ground under cover) every 50 ms,
    // then takes the player back with Undo Teleport unless --stay. --goto follows Teleport to the given spot the same way and
    // stays there. Everything printed also goes to dist\waypoint-trace.txt or dist\goto-trace.txt.
    string actionId = gotoSpot != null ? "teleport" : "teleport_waypoint";
    string tracePath = Path.GetFullPath(gotoSpot != null ? "dist/goto-trace.txt" : "dist/waypoint-trace.txt");
    var log = new StringBuilder();
    void Out(string line)
    {
        Console.WriteLine(line);
        log.AppendLine(line);
    }
    int Finish(int code)
    {
        Directory.CreateDirectory(Path.GetDirectoryName(tracePath)!);
        File.WriteAllText(tracePath, log.ToString());
        Console.WriteLine("Trace: " + tracePath);
        return code;
    }

    var entry = host.Entries.First(e => e.Definition.Id == actionId);
    if (entry.Status is CheatStatus.Unavailable or CheatStatus.Waiting)
    {
        Out(actionId + " is unavailable: " + entry.Message);
        return Finish(1);
    }

    // What the option will use, read the same way it reads it (Waypoint, then ElevationGrid).
    Vec3? target = null;
    float? top = null, ground = null;
    static string Height(float? v) => v is { } h ? h.ToString("F1") : "no data";
    if (gotoSpot is { } spot)
    {
        const int slot = 9; // slots live in this process only; the trainer's are not touched
        PlayerLocation.Slots[slot] = spot;
        host.SetValue("teleport", slot);
        Out($"Going to          ({spot.X:F1}, {spot.Y:F1}, {spot.Z:F1}) capsule centre, through slot {slot}");
    }
    else try { target = atSpot ?? Waypoint.FindLocal(ue); }
    catch (Exception ex) { Out("Waypoint          unusable: " + ex.Message); }
    if (target is { } t)
    {
        Out(atSpot != null ? $"Target (given with --at)  ({t.X:F1}, {t.Y:F1})" : $"Waypoint          ({t.X:F1}, {t.Y:F1}, {t.Z:F1})");
        var grid = ElevationGrid.Read(ue, WorldChain.WorldSettings(ue));
        top = grid?.TopAt(t.X, t.Y);
        ground = grid?.GroundReference(t.X, t.Y, SafeArrival.GroundRadiusCells);
        if (grid == null) Out("Elevation grid    not readable; the option should refuse");
        else Out($"Top surface       {Height(top)}{(top == null ? "  (outside the mapped area; the option should refuse)" : "")}");
        Out($"Ground reference  {Height(ground)}");
    }
    else if (gotoSpot == null) Out("Waypoint          none found for the local player; the option should refuse.");

    string[] modeNames = ["None", "Walking", "NavWalk", "Falling", "Swimming", "Flying", "Custom"];
    // One sample of the player: capsule RelativeLocation (as --teleport-trace), half height, movement and floor, fall damage.
    TraceSample? Sample()
    {
        try
        {
            ulong pawn = ue.LocalPawn;
            ulong capsule = ue.ReadObject(pawn, "Character", "CapsuleComponent");
            if (!Mem.IsUserPtr(capsule)) return null;
            var p = ue.Read<Vec3>(capsule, "SceneComponent", "RelativeLocation");
            double half = ue.Read<float>(capsule, "CapsuleComponent", "CapsuleHalfHeight");
            string mode = "-";
            bool? walkable = null, penetrating = null;
            double impactZ = double.NaN;
            ulong cmc = WorldChain.Movement(ue, pawn);
            if (cmc != 0)
            {
                byte m = ue.Read<byte>(cmc, "CharacterMovementComponent", "MovementMode");
                mode = m < modeNames.Length ? modeNames[m] : m.ToString();
                ulong floor = cmc + (ulong)ue.Offset("CharacterMovementComponent", "CurrentFloor");
                ulong hit = floor + (ulong)ue.Offset("FindFloorResult", "HitResult");
                walkable = ue.ReadBool(floor, "FindFloorResult", "bWalkableFloor");
                penetrating = ue.ReadBool(hit, "HitResult", "bStartPenetrating");
                impactZ = ue.Memory.Read<Vec3>(hit + (ulong)ue.CheckedOffset<Vec3>("HitResult", "ImpactPoint")).Z;
            }
            bool? fallDamage = ue.IsA(pawn, "SurvivalCharacter") ? ue.ReadBool(pawn, "SurvivalCharacter", "bTakeFallDamage") : null;
            return new TraceSample(p, half, mode, walkable, penetrating, impactZ, fallDamage);
        }
        catch { return null; }
    }
    static string YesNo(bool? b) => b is { } v ? (v ? "yes" : "no") : "-";

    var start = Sample();
    if (start == null)
    {
        Out("Cannot read the player (capsule, movement or fall damage); nothing was triggered.");
        return Finish(1);
    }
    Out($"Start             ({start.P.X:F1}, {start.P.Y:F1}, {start.P.Z:F1}), {start.Mode}, bTakeFallDamage {YesNo(start.FallDamage)}");
    Out("");
    Out($"{"t (s)",6} {"X",10} {"Y",10} {"Z",9} {"mode",-8} {"walk",4} {"pen",3} {"floor Z",9} {"fallDmg",7}");

    var clock = Stopwatch.StartNew();
    TeleportToWaypoint.TargetOverride = atSpot; // after attaching, which resets it; used up by this trigger
    host.Trigger(actionId);
    var messages = new List<string>();
    (CheatStatus Status, string? Message)? shown = null;
    double? busyEnded = null;
    bool stillBusy = false;
    double cap = gotoSpot != null ? knownSpotCap : SafeArrival.Timeout + SafeArrival.ReturnTimeout + 5; // the arrival and a way back always end before this
    TraceSample? last = start;
    long nextMs = 0;
    while (true)
    {
        double now = clock.Elapsed.TotalSeconds;
        var state = (entry.Status, entry.Message);
        var s = Sample();
        if (s != null) last = s;
        Out(s == null
            ? $"{now,6:F2}  (player not readable)"
            : $"{now,6:F2} {s.P.X,10:F1} {s.P.Y,10:F1} {s.P.Z,9:F1} {s.Mode,-8} {YesNo(s.Walkable),4} {YesNo(s.Penetrating),3} {s.ImpactZ,9:F1} {YesNo(s.FallDamage),7}");
        if (shown == null || state.Message != shown.Value.Message || state.Status != shown.Value.Status)
        {
            Out($"{"",6}   [{state.Status}] {state.Message}");
            if (state.Message != null) messages.Add(state.Message);
            shown = state;
        }
        if (busyEnded == null && state.Status != CheatStatus.On) busyEnded = now;
        if (busyEnded == null && now >= cap)
        {
            Out($"{"",6}   still busy after {cap:0} s; the trace stops here (closing the self-test cancels it and goes back to the start).");
            busyEnded = now;
            stillBusy = true;
        }
        if (busyEnded != null && now >= busyEnded.Value + 1) break;
        nextMs += 50;
        Thread.Sleep((int)Math.Max(0, nextMs - clock.ElapsedMilliseconds));
    }

    Out("");
    Out($"Result            [{entry.Status}] {entry.Message}");
    Out($"Total time        {busyEnded:F2} s from the trigger until the option was no longer busy{(stillBusy ? " (cap reached)" : "")}");
    Out($"Fall-throughs     {messages.Count(m => m.Contains("holding again (retry"))} (pushed away or ground not loaded yet), " +
        $"floor retries {messages.Count(m => m.Contains("retrying from higher up"))}");
    if (gotoSpot is { } aim && last != null)
    {
        double dx = last.P.X - aim.X, dy = last.P.Y - aim.Y;
        Out($"From the spot     X/Y {Math.Sqrt(dx * dx + dy * dy):F1}, Z {last.P.Z - aim.Z:+0.0;-0.0;0.0}; {last.Mode} on floor Z {last.ImpactZ:F1}, capsule bottom {last.P.Z - last.HalfHeight:F1}");
    }
    int layersSearched = messages.Where(m => m.StartsWith("Looking for ground under cover", StringComparison.Ordinal)).Distinct().Count();
    string finalMessage = entry.Message ?? "";
    bool triedReturn = messages.Any(m => m.Contains("Returning to the start"));
    string stage = triedReturn ? $"failed in stage {(layersSearched > 0 ? 2 : 1)}, went back to the start"
        : layersSearched > 0 ? "stage 2 (under cover)"
        : messages.Any(m => m.StartsWith("Holding above", StringComparison.Ordinal)) ? "stage 1 (top landing)"
        : "none (refused, or ended before the first sample)";
    if (gotoSpot == null)
    {
        Out($"Top surface       {Height(top)}");
        Out($"Ground reference  {Height(ground)}");
        var peeled = System.Text.RegularExpressions.Regex.Match(finalMessage, @"(\d+) layers? below the top");
        Out($"Stage reached     {stage}; searched below {layersSearched} floor(s), ended {(peeled.Success ? peeled.Groups[1].Value : "0")} layer(s) below the first landing");
    }
    if (target is { } tg && ground is { } g && last != null)
    {
        double dxy = Math.Sqrt((last.P.X - tg.X) * (last.P.X - tg.X) + (last.P.Y - tg.Y) * (last.P.Y - tg.Y));
        Out($"Distance (X/Y)    {dxy:F1} from the {(atSpot != null ? "target" : "waypoint")}");
        Out($"Above ground      capsule bottom {last.P.Z - last.HalfHeight - g:F1} above the ground reference" +
            (double.IsFinite(last.ImpactZ) ? $"; floor Z {last.ImpactZ - g:F1} above it" : ""));
    }
    Out($"bTakeFallDamage   start {YesNo(start.FallDamage)}, end {YesNo(last?.FallDamage)}: " +
        (start.FallDamage == last?.FallDamage ? "unchanged" : "CHANGED"));

    // Undo only after a landing: a failed or cancelled arrival already went back to the start and leaves the undo point
    // at whatever an earlier teleport set, so Undo Teleport would go somewhere else.
    bool arrived = entry.Status == CheatStatus.Off
        && entry.Message?.StartsWith(gotoSpot != null ? "Teleported to slot" : "Arrived at waypoint", StringComparison.Ordinal) == true;
    bool undone = true;
    if (gotoSpot != null) { } // stays there
    else if (args.Contains("--stay")) Out("Undo              skipped (--stay)");
    else if (!arrived) Out("Undo              skipped: the option did not land (it returns to the start by itself)");
    else
    {
        host.Trigger("undo_teleport");
        bool finished = WaitUntilIdle("undo_teleport", knownSpotCap);
        var undo = host.Entries.First(e => e.Definition.Id == "undo_teleport");
        undone = finished && undo.Status == CheatStatus.Off;
        Out($"Undo              [{undo.Status}] {undo.Message}{(finished ? "" : $"  (still busy after {knownSpotCap:0} s)")}");
        Thread.Sleep(500);
        if (Sample() is { } u) Out($"Undo landed       {u.Mode} on floor Z {u.ImpactZ:F1} (floor at the start {start.ImpactZ:F1})");
    }
    if (Sample() is { } end)
    {
        double dx = end.P.X - start.P.X, dy = end.P.Y - start.P.Y, dz = end.P.Z - start.P.Z;
        Out($"Final position    ({end.P.X:F1}, {end.P.Y:F1}, {end.P.Z:F1}), {Math.Sqrt(dx * dx + dy * dy + dz * dz):F1} from the start " +
            $"(X/Y {Math.Sqrt(dx * dx + dy * dy):F1}, Z {dz:+0.0;-0.0;0.0})");
    }
    else Out("Final position    player not readable");
    return Finish(arrived && undone ? 0 : 3);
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

var report = new StringBuilder();
int pass = 0, noChange = 0, bad = 0, skipped = 0;

foreach (var entry in host.Entries)
{
    var def = entry.Definition;
    if (only.Count > 0 && !only.Contains(def.Id)) continue;
    string verdict;
    var lines = new List<string>();

    if (traceOnly.TryGetValue(def.Id, out string? reason))
    {
        verdict = $"SKIPPED ({reason})";
        skipped++;
    }
    else if (entry.Status is CheatStatus.Unavailable or CheatStatus.Waiting)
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
        if (def.Kind == CheatKind.Action) WaitUntilIdle(def.Id, knownSpotCap);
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

string summary = $"{pass} passed, {noChange} showed no change, {bad} failed{(skipped > 0 ? $", {skipped} skipped" : "")}{(paused ? " (game was PAUSED: writes and restores checked, holding against the game not checked)" : "")}";
Console.WriteLine(summary);
report.AppendLine(summary);
Directory.CreateDirectory(Path.GetDirectoryName(reportPath)!);
File.WriteAllText(reportPath, report.ToString());
Console.WriteLine("Report: " + reportPath);
return 0;

/// <summary>One --waypoint-trace sample. P is the capsule's RelativeLocation; nulls/NaN mean not readable (no movement component).</summary>
sealed record TraceSample(Vec3 P, double HalfHeight, string Mode, bool? Walkable, bool? Penetrating, double ImpactZ, bool? FallDamage);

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
