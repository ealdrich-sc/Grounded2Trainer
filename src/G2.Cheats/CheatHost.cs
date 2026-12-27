using System.Reflection;
using G2.Memory;
using G2.Unreal;

namespace G2.Cheats;

public enum CheatStatus
{
    /// <summary>Game not attached yet.</summary>
    Waiting,
    /// <summary>Toggle off, or Action idle (Message holds the last action's result, if it reported one).</summary>
    Off,
    /// <summary>Toggle on, or a multi-step Action still running (<see cref="Cheat.Busy"/>; Message holds its progress).</summary>
    On,
    /// <summary>Not implemented, or what it needs was not found in this game version. See Message.</summary>
    Unavailable,
    /// <summary>Failed while running and was switched off. See Message.</summary>
    Error,
}

/// <summary>One row of the trainer: the catalog definition plus live state. Read from any thread.</summary>
public sealed class CheatEntry
{
    public CheatDefinition Definition { get; }
    public CheatStatus Status { get; internal set; } = CheatStatus.Waiting;
    public string? Message { get; internal set; }
    public double Value { get; internal set; }
    internal Cheat? Implementation;

    internal CheatEntry(CheatDefinition definition)
    {
        Definition = definition;
        Value = definition.DefaultValue ?? 0;
    }
}

/// <summary>
/// Owns the game connection and runs the cheats. The UI talks only to this class:
/// read <see cref="Entries"/>, call <see cref="Toggle"/>/<see cref="Trigger"/>/<see cref="SetValue"/>, listen to <see cref="Changed"/>.
/// </summary>
public sealed class CheatHost : IDisposable
{
    private readonly object _gate = new();
    private readonly Thread _worker;
    private readonly Dictionary<string, CheatEntry> _byId;
    private volatile bool _stop;
    private CheatContext? _context;

    public IReadOnlyList<CheatEntry> Entries { get; }

    /// <summary>Raised (on the worker or caller thread) whenever any entry or the attach state changes.</summary>
    public event Action? Changed;

    /// <summary>Open the game without write access: cheats initialize (resolve offsets) but cannot change anything. For diagnostics.</summary>
    public bool ReadOnly { get; init; }

    public bool IsAttached => _context != null;
    public string? ProcessName { get; private set; }
    public int ProcessId { get; private set; }
    /// <summary>Human-readable connection state, e.g. "Waiting for game" or an attach error.</summary>
    public string StatusText { get; private set; } = "Waiting for game";

    public CheatHost(params Assembly[] cheatAssemblies)
    {
        Entries = CheatCatalog.All.Select(d => new CheatEntry(d)).ToList();
        _byId = Entries.ToDictionary(e => e.Definition.Id);

        if (cheatAssemblies.Length == 0) cheatAssemblies = new[] { typeof(Cheat).Assembly };
        foreach (var type in cheatAssemblies.SelectMany(a => a.GetTypes()).Where(t => !t.IsAbstract && typeof(Cheat).IsAssignableFrom(t)))
        {
            var cheat = (Cheat)Activator.CreateInstance(type)!;
            if (_byId.TryGetValue(cheat.Id, out var entry)) entry.Implementation = cheat;
        }
        _worker = new Thread(Run) { IsBackground = true, Name = "G2 cheat host" };
    }

    public void Start() => _worker.Start();

    /// <summary>Switches a toggle option; ignored when unavailable or not attached.</summary>
    public void Toggle(string id) => SetEnabled(id, null);

    public void SetEnabled(string id, bool? on)
    {
        lock (_gate)
        {
            if (_context == null || !_byId.TryGetValue(id, out var e) || e.Implementation == null) return;
            if (e.Definition.Kind != CheatKind.Toggle || e.Status is CheatStatus.Unavailable or CheatStatus.Waiting) return;
            bool want = on ?? e.Status != CheatStatus.On;
            if (want == (e.Status == CheatStatus.On)) return;
            Guard(e, () =>
            {
                e.Implementation.Value = e.Value;
                if (want) e.Implementation.Enable(); else e.Implementation.Disable();
                e.Status = want ? CheatStatus.On : CheatStatus.Off;
                e.Message = null;
            });
        }
        Changed?.Invoke();
    }

    /// <summary>
    /// Runs an Action option once. A multi-step action (<see cref="Cheat.Busy"/>) then shows as On with its progress in
    /// Message until it finishes; triggering it again meanwhile is ignored with an "already in progress" message.
    /// </summary>
    public void Trigger(string id)
    {
        lock (_gate)
        {
            if (_context == null || !_byId.TryGetValue(id, out var e) || e.Implementation == null) return;
            if (e.Definition.Kind != CheatKind.Action || e.Status is CheatStatus.Unavailable or CheatStatus.Waiting) return;
            TriggerEntry(e);
        }
        Changed?.Invoke();
    }

    /// <summary>Trigger for one action entry (attached, available). Separate from <see cref="Trigger"/> for tests.</summary>
    internal static void TriggerEntry(CheatEntry e)
    {
        var cheat = e.Implementation!;
        if (e.Status == CheatStatus.On)
        {
            e.Message = "Already in progress" + (cheat.Progress is { } p ? ": " + p : ".");
            return;
        }
        Guard(e, () =>
        {
            cheat.Value = e.Value;
            cheat.ClearProgress();
            cheat.Apply();
            AfterActionStep(e);
        });
    }

    /// <summary>One worker tick of an entry that is On (toggle enabled or action busy). True when its status or message changed.</summary>
    internal static bool TickEntry(CheatEntry e)
    {
        var before = (e.Status, e.Message);
        if (e.Definition.Kind == CheatKind.Action)
            Guard(e, () =>
            {
                e.Implementation!.Tick();
                AfterActionStep(e);
            });
        else Guard(e, e.Implementation!.Tick);
        return (e.Status, e.Message) != before;
    }

    /// <summary>After Apply/Tick of an action: still busy shows On with its progress; finished shows Off with its last report (null for plain actions).</summary>
    private static void AfterActionStep(CheatEntry e)
    {
        var cheat = e.Implementation!;
        if (cheat.Busy)
        {
            e.Status = CheatStatus.On;
            e.Message = cheat.Progress ?? "In progress.";
        }
        else
        {
            e.Status = CheatStatus.Off;
            e.Message = cheat.Progress;
        }
    }

    /// <summary>Changes an option's number; clamped to the definition's range. Live cheats see it on their next tick.</summary>
    public void SetValue(string id, double value)
    {
        lock (_gate)
        {
            if (!_byId.TryGetValue(id, out var e)) return;
            e.Value = Math.Clamp(value, e.Definition.Min, e.Definition.Max);
            if (e.Implementation != null) e.Implementation.Value = e.Value;
        }
        Changed?.Invoke();
    }

    private static void Guard(CheatEntry e, Action action)
    {
        try { action(); }
        catch (Exception ex)
        {
            try { e.Implementation?.Disable(); } catch { /* already failing */ }
            e.Status = CheatStatus.Error;
            e.Message = ex.Message;
        }
    }

    private void Run()
    {
        var lastAttachAttempt = DateTime.MinValue;
        while (!_stop)
        {
            bool changed = false;
            // Attaching takes seconds (image capture, object table); it runs outside the lock so UI calls never block on it.
            // Only this thread assigns _context, so the unlocked null check is safe.
            if (_context == null && DateTime.UtcNow - lastAttachAttempt > TimeSpan.FromSeconds(3))
            {
                lastAttachAttempt = DateTime.UtcNow;
                changed = TryAttach();
            }
            lock (_gate)
            {
                if (_context == null)
                {
                }
                else if (_context.Process.HasExited)
                {
                    Detach(restore: false);
                    changed = true;
                }
                else
                {
                    foreach (var e in Entries)
                        if (e.Status == CheatStatus.On)
                            changed |= TickEntry(e);
                }
            }
            if (changed) Changed?.Invoke();
            Thread.Sleep(50);
        }
    }

    private bool TryAttach()
    {
        string previous = StatusText;
        ProcessMemory? process = null;
        try
        {
            process = ProcessMemory.Attach(readOnly: ReadOnly);
            if (process == null) { StatusText = "Waiting for game"; return previous != StatusText; }

            var image = process.CaptureImage();
            var unreal = UnrealEngine.Attach(process, image);
            var context = new CheatContext { Process = process, Image = image, Unreal = unreal, Patches = new PatchManager(process) };
            ProcessName = process.ProcessName;
            ProcessId = process.ProcessId;

            foreach (var e in Entries)
            {
                if (e.Implementation == null) { e.Status = CheatStatus.Unavailable; e.Message = "Not implemented yet."; continue; }
                try
                {
                    e.Implementation.Reset();
                    e.Implementation.Bind(context);
                    e.Implementation.Value = e.Value;
                    e.Implementation.Initialize();
                    e.Status = CheatStatus.Off;
                    e.Message = null;
                }
                catch (Exception ex) { e.Status = CheatStatus.Unavailable; e.Message = ex.Message; }
            }
            lock (_gate) { _context = context; StatusText = "Attached"; }
            return true;
        }
        catch (Exception ex)
        {
            // Typically: game still starting up (Unreal tables not built yet) or access denied.
            process?.Dispose();
            StatusText = "Attach failed: " + ex.Message;
            return previous != StatusText;
        }
    }

    private void Detach(bool restore)
    {
        if (_context == null) return;
        ShutDownEntries(Entries, restore);
        if (restore) _context.Patches.RestoreAll();
        _context.Process.Dispose();
        _context = null;
        ProcessName = null;
        ProcessId = 0;
        StatusText = "Waiting for game";
    }

    /// <summary>
    /// Disable (when restoring) then Reset every entry. A busy action is always cancelled through Disable, even when the
    /// game has exited (restore == false): its cancel hook must cope with unreadable memory.
    /// </summary>
    internal static void ShutDownEntries(IEnumerable<CheatEntry> entries, bool restore)
    {
        // Disable everything before any Reset: cheats that share a field need the others' state to restore it.
        foreach (var e in entries)
            if (e.Status == CheatStatus.On && (restore || e.Definition.Kind == CheatKind.Action))
                try { e.Implementation!.Disable(); } catch { /* best effort on shutdown */ }
        foreach (var e in entries)
        {
            try { e.Implementation?.Reset(); } catch { /* reset must not block detach */ }
            e.Status = CheatStatus.Waiting;
            e.Message = null;
        }
    }

    /// <summary>Switches every cheat off, restores all code patches and releases the game.</summary>
    public void Dispose()
    {
        _stop = true;
        if (_worker.IsAlive) _worker.Join(2000);
        lock (_gate) Detach(restore: true);
    }
}
