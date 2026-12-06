namespace G2.Cheats.World;

/// <summary>Tier 1: MaineCharMovementComponent.Custom{Ground,Swim,Fly}SpeedMultiplier = original × Value
/// (the game's GetMaxSpeed multiplies CurrentMaxGroundSpeed / swim / fly speeds by these).</summary>
public sealed class MovementSpeed : Cheat
{
    private const string Cmc = "MaineCharMovementComponent";
    private static readonly string[] Props = { "CustomGroundSpeedMultiplier", "CustomSwimSpeedMultiplier", "CustomFlySpeedMultiplier" };
    private readonly FloatOverride[] _overrides = Props.Select(p => new FloatOverride(Cmc, p)).ToArray();
    private ulong _checkedCmc;
    private bool _isMaine;

    public override string Id => "movement_speed";

    public override void Initialize()
    {
        Unreal.Offset("Character", "CharacterMovement");
        foreach (var p in Props) Unreal.Offset(Cmc, p);
    }

    public override void Reset()
    {
        foreach (var o in _overrides) o.Forget();
        _checkedCmc = 0;
        _isMaine = false;
    }

    public override void Tick()
    {
        ulong cmc = CurrentCmc();
        foreach (var o in _overrides) o.Apply(Unreal, cmc, original => original * (float)Value);
    }

    public override void Disable()
    {
        ulong cmc = CurrentCmc();
        foreach (var o in _overrides) o.Restore(Unreal, cmc);
    }

    private ulong CurrentCmc()
    {
        ulong cmc = WorldChain.Movement(Unreal, Unreal.LocalPawn);
        if (cmc == 0) return 0;
        if (cmc != _checkedCmc) { _checkedCmc = cmc; _isMaine = Unreal.IsA(cmc, Cmc); }
        return _isMaine ? cmc : 0;
    }
}
