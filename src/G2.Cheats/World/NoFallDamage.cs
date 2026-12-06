namespace G2.Cheats.World;

/// <summary>Tier 2: clears SurvivalCharacter.bTakeFallDamage on the player; the game's fall-damage check
/// returns this byte (unless its own unreflected override flag is set).</summary>
public sealed class NoFallDamage : Cheat
{
    private ulong _pawn;
    private bool _original;

    public override string Id => "no_fall_damage";

    public override void Initialize() => Unreal.Offset("SurvivalCharacter", "bTakeFallDamage");

    public override void Reset() => _pawn = 0;

    public override void Tick()
    {
        ulong pawn = Unreal.LocalPawn;
        if (pawn == 0) return;
        if (pawn != _pawn)
        {
            if (!Unreal.IsA(pawn, "SurvivalCharacter")) return;
            _pawn = pawn;
            _original = Unreal.ReadBool(pawn, "SurvivalCharacter", "bTakeFallDamage");
        }
        if (Unreal.ReadBool(pawn, "SurvivalCharacter", "bTakeFallDamage"))
            Unreal.WriteBool(pawn, "SurvivalCharacter", "bTakeFallDamage", false);
    }

    public override void Disable()
    {
        ulong pawn = Unreal.LocalPawn;
        if (pawn != 0 && pawn == _pawn && _original)
            Unreal.WriteBool(pawn, "SurvivalCharacter", "bTakeFallDamage", true);
        _pawn = 0;
    }
}
