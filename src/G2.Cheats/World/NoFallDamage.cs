namespace G2.Cheats.World;

/// <summary>Tier 2: clears SurvivalCharacter.bTakeFallDamage on the player; the game's fall-damage check
/// returns this byte (unless its own unreflected override flag is set). Shares the flag with the waypoint
/// arrival through <see cref="FallDamage"/>, which keeps the original and restores it when the last holder lets go.</summary>
public sealed class NoFallDamage : Cheat
{
    private ulong _pawn; // last pawn checked to be a SurvivalCharacter

    public override string Id => "no_fall_damage";

    public override void Initialize() => Unreal.Offset("SurvivalCharacter", "bTakeFallDamage");

    public override void Reset()
    {
        _pawn = 0;
        FallDamage.Forget(FallDamage.NoFallDamage);
    }

    public override void Tick()
    {
        ulong pawn = Unreal.LocalPawn;
        if (pawn == 0) return;
        if (pawn != _pawn)
        {
            if (!Unreal.IsA(pawn, "SurvivalCharacter")) return;
            _pawn = pawn;
        }
        FallDamage.Hold(Unreal, pawn, FallDamage.NoFallDamage);
    }

    public override void Disable()
    {
        FallDamage.Release(Unreal, Unreal.LocalPawn, FallDamage.NoFallDamage);
        _pawn = 0;
    }
}
