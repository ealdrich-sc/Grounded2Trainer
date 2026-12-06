using G2.Memory;

namespace G2.Cheats.Vitals;

/// <summary>Tier 1: holds SurvivalComponent.CurrentWater at ThirstSettings.MaxValue (what GetMaxThirst returns).</summary>
public sealed class InfiniteWater : Cheat
{
    public override string Id => "infinite_water";
    private int _max;

    public override void Initialize()
    {
        VitalsChain.Require(Unreal, "SurvivalCharacter", "SurvivalComponent");
        VitalsChain.Require(Unreal, "SurvivalComponent", "CurrentWater");
        _max = VitalsChain.NestedOffset<float>(Unreal, "SurvivalComponent", "ThirstSettings", "MaxValue");
    }

    public override void Reset() => VitalsChain.Reset();

    public override void Tick()
    {
        ulong survival = VitalsChain.Component(Unreal, "SurvivalComponent");
        if (survival == 0) return;
        float max = Process.Read<float>(survival + (ulong)_max);
        if (max > 0 && Unreal.Read<float>(survival, "SurvivalComponent", "CurrentWater") < max)
            Unreal.Write(survival, "SurvivalComponent", "CurrentWater", max);
    }
}
