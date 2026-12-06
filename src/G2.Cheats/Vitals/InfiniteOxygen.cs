using G2.Memory;

namespace G2.Cheats.Vitals;

/// <summary>Tier 1: holds SurvivalComponent.CurrentBreath at BreathSettings.MaxValue (GetBreathRatio = CurrentBreath / MaxValue).</summary>
public sealed class InfiniteOxygen : Cheat
{
    public override string Id => "infinite_oxygen";
    private int _max;

    public override void Initialize()
    {
        VitalsChain.Require(Unreal, "SurvivalCharacter", "SurvivalComponent");
        VitalsChain.Require(Unreal, "SurvivalComponent", "CurrentBreath");
        _max = VitalsChain.NestedOffset<float>(Unreal, "SurvivalComponent", "BreathSettings", "MaxValue");
    }

    public override void Reset() => VitalsChain.Reset();

    public override void Tick()
    {
        ulong survival = VitalsChain.Component(Unreal, "SurvivalComponent");
        if (survival == 0) return;
        float max = Process.Read<float>(survival + (ulong)_max);
        if (max > 0 && Unreal.Read<float>(survival, "SurvivalComponent", "CurrentBreath") < max)
            Unreal.Write(survival, "SurvivalComponent", "CurrentBreath", max);
    }
}
