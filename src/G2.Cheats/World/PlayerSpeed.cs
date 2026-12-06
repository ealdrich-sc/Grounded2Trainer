namespace G2.Cheats.World;

/// <summary>Tier 1: the player pawn's Actor.CustomTimeDilation = original × Value.</summary>
public sealed class PlayerSpeed : Cheat
{
    private readonly FloatOverride _dilation = new("Actor", "CustomTimeDilation");

    public override string Id => "player_speed";

    public override void Initialize() => Unreal.Offset("Actor", "CustomTimeDilation");

    public override void Reset() => _dilation.Forget();

    public override void Tick() => _dilation.Apply(Unreal, Unreal.LocalPawn, original => original * (float)Value);

    public override void Disable() => _dilation.Restore(Unreal, Unreal.LocalPawn);
}
