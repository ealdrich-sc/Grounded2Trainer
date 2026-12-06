using G2.Memory;
using G2.Unreal;

namespace G2.Cheats;

/// <summary>Everything a cheat needs to reach the game. Valid from Initialize until the game exits.</summary>
public sealed class CheatContext
{
    public required ProcessMemory Process { get; init; }
    public required ModuleImage Image { get; init; }
    public required UnrealEngine Unreal { get; init; }
    public required PatchManager Patches { get; init; }
}

/// <summary>
/// Base class for one trainer option. Subclasses are discovered by reflection (no registry to edit):
/// give the class a public parameterless constructor and return a <see cref="CheatCatalog"/> id from <see cref="Id"/>.
/// All members are called on the host's worker thread, never concurrently.
/// </summary>
public abstract class Cheat
{
    /// <summary>Id of the catalog entry this class implements, e.g. "infinite_health".</summary>
    public abstract string Id { get; }

    protected CheatContext Context { get; private set; } = null!;
    protected ProcessMemory Process => Context.Process;
    protected UnrealEngine Unreal => Context.Unreal;
    protected PatchManager Patches => Context.Patches;

    /// <summary>Current value of the option's number box (unused for plain toggles).</summary>
    public double Value { get; set; }

    internal void Bind(CheatContext context) => Context = context;

    /// <summary>
    /// Resolve offsets and signatures once after attach. Throw (with a message a user can read)
    /// when something this cheat needs is missing; the option then shows as unavailable.
    /// </summary>
    public virtual void Initialize() { }

    /// <summary>
    /// Forget everything learned from the game: cached addresses, captured originals, shared static state.
    /// Called when the game goes away and before each Initialize, so nothing from an old process is reused.
    /// Must not touch game memory.
    /// </summary>
    public virtual void Reset() { }

    /// <summary>Toggle switched on. Apply patches or capture original values here.</summary>
    public virtual void Enable() { }

    /// <summary>Toggle switched off. Must undo everything Enable and Tick changed that would otherwise persist.</summary>
    public virtual void Disable() { }

    /// <summary>Called about every 50 ms while the toggle is on. Keep it cheap; the player may be absent (menus, loading).</summary>
    public virtual void Tick() { }

    /// <summary>For Action-kind options: the APPLY button or hotkey was pressed.</summary>
    public virtual void Apply() { }
}
