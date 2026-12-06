namespace G2.Cheats.World;

/// <summary>Tier 1: Character.JumpMaxCount raised so CanJumpInternal (JumpCurrentCount &lt; JumpMaxCount) allows air jumps.</summary>
public sealed class InfiniteJumps : Cheat
{
    private const int Many = 10000;
    private ulong _pawn;
    private int _original;

    public override string Id => "infinite_jumps";

    public override void Initialize()
    {
        Unreal.CheckedOffset<int>("Character", "JumpMaxCount");
        Unreal.CheckedOffset<int>("Character", "JumpCurrentCount");
    }

    public override void Reset() => _pawn = 0;

    public override void Tick()
    {
        ulong pawn = CharacterPawn();
        if (pawn == 0) return;
        int current = Unreal.Read<int>(pawn, "Character", "JumpMaxCount");
        if (pawn != _pawn || current != Many) { _pawn = pawn; _original = current; }
        if (current != Many) Unreal.Write(pawn, "Character", "JumpMaxCount", Many);
        // Keep the counter far from the limit even during very long air time.
        if (Unreal.Read<int>(pawn, "Character", "JumpCurrentCount") > Many / 2) Unreal.Write(pawn, "Character", "JumpCurrentCount", 1);
    }

    public override void Disable()
    {
        ulong pawn = CharacterPawn();
        if (pawn != 0 && pawn == _pawn && Unreal.Read<int>(pawn, "Character", "JumpMaxCount") == Many)
            Unreal.Write(pawn, "Character", "JumpMaxCount", _original);
        _pawn = 0;
    }

    /// <summary>The local pawn when it is a Character (the jump fields live there), else 0.</summary>
    private ulong CharacterPawn()
    {
        ulong pawn = Unreal.LocalPawn;
        return pawn != 0 && Unreal.IsA(pawn, "Character") ? pawn : 0;
    }
}
