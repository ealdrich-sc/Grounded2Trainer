namespace G2.Cheats.World;

/// <summary>Tier 1: the player's CharacterMovementComponent.GravityScale = original × Value
/// (Maine's GetGravityZ = CurrentGravityScaleOverride × GravityScale × world gravity, so glider/water overrides still stack).</summary>
public sealed class Gravity : Cheat
{
    private readonly FloatOverride _scale = new("CharacterMovementComponent", "GravityScale");

    public override string Id => "gravity";

    public override void Initialize()
    {
        Unreal.Offset("Character", "CharacterMovement");
        Unreal.Offset("CharacterMovementComponent", "GravityScale");
    }

    public override void Reset() => _scale.Forget();

    public override void Tick() => _scale.Apply(Unreal, WorldChain.Movement(Unreal, Unreal.LocalPawn), original => original * (float)Value);

    public override void Disable() => _scale.Restore(Unreal, WorldChain.Movement(Unreal, Unreal.LocalPawn));
}
