namespace G2.Cheats.Vitals;

/// <summary>Tier 2: clears Actor.bCanBeDamaged on the pawn; HealthComponent damage code zeroes every hit when it is false (same as UE's "God" cheat).</summary>
public sealed class GodMode : Cheat
{
    public override string Id => "god_mode";
    private readonly BoolHold _canBeDamaged = new("Actor", "bCanBeDamaged");

    public override void Initialize() => VitalsChain.Require(Unreal, "Actor", "bCanBeDamaged");

    public override void Reset() => _canBeDamaged.Forget();

    public override void Tick() => _canBeDamaged.Set(Unreal, Unreal.LocalPawn, false);

    public override void Disable() => _canBeDamaged.Restore(Unreal, Unreal.LocalPawn);
}
