namespace G2.Cheats.World;

/// <summary>Tier 1: World.PersistentLevel.WorldSettings.TimeDilation = original × Value
/// (the engine clamps the result to WorldSettings Min/MaxGlobalTimeDilation, 0.0001 to 20).</summary>
public sealed class GameSpeed : Cheat
{
    private readonly FloatOverride _dilation = new("WorldSettings", "TimeDilation");

    public override string Id => "game_speed";

    public override void Initialize()
    {
        Unreal.Offset("World", "PersistentLevel");
        Unreal.Offset("Level", "WorldSettings");
        Unreal.Offset("WorldSettings", "TimeDilation");
    }

    public override void Reset() => _dilation.Forget();

    public override void Tick() => _dilation.Apply(Unreal, WorldChain.WorldSettings(Unreal), original => original * (float)Value);

    public override void Disable() => _dilation.Restore(Unreal, WorldChain.WorldSettings(Unreal));
}
