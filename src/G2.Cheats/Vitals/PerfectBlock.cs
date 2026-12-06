namespace G2.Cheats.Vitals;

/// <summary>Tier 1: widens BlockComponent.PerfectBlockWindow(/Mounted) so IsInPerfectBlockWindow (window > now - block start) is always true while blocking.</summary>
public sealed class PerfectBlock : Cheat
{
    public override string Id => "perfect_block";
    private const float Window = 1_000_000f; // seconds
    private readonly FloatHold _window = new("BlockComponent", "PerfectBlockWindow");
    private readonly FloatHold _mounted = new("BlockComponent", "PerfectBlockWindowMounted");

    public override void Initialize()
    {
        VitalsChain.Require(Unreal, "SurvivalCharacter", "BlockComponent");
        VitalsChain.Require(Unreal, "BlockComponent", "PerfectBlockWindow", "PerfectBlockWindowMounted");
    }

    public override void Reset()
    {
        _window.Forget();
        _mounted.Forget();
        VitalsChain.Reset();
    }

    public override void Tick()
    {
        ulong block = VitalsChain.Component(Unreal, "BlockComponent");
        _window.Set(Unreal, block, Window);
        _mounted.Set(Unreal, block, Window);
    }

    public override void Disable()
    {
        ulong block = VitalsChain.Component(Unreal, "BlockComponent");
        _window.Restore(Unreal, block);
        _mounted.Restore(Unreal, block);
    }
}
