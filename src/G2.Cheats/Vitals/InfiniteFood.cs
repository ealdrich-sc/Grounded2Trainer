using G2.Memory;

namespace G2.Cheats.Vitals;

/// <summary>Tier 1: holds SurvivalComponent.CurrentFood at HungerSettings.MaxValue (what GetMaxHunger returns).</summary>
public sealed class InfiniteFood : Cheat
{
    public override string Id => "infinite_food";
    private int _max;

    public override void Initialize()
    {
        VitalsChain.Require(Unreal, "SurvivalCharacter", "SurvivalComponent");
        VitalsChain.Require(Unreal, "SurvivalComponent", "CurrentFood");
        _max = VitalsChain.NestedOffset<float>(Unreal, "SurvivalComponent", "HungerSettings", "MaxValue");
    }

    public override void Reset() => VitalsChain.Reset();

    public override void Tick()
    {
        ulong survival = VitalsChain.Component(Unreal, "SurvivalComponent");
        if (survival == 0) return;
        float max = Process.Read<float>(survival + (ulong)_max);
        if (max > 0 && Unreal.Read<float>(survival, "SurvivalComponent", "CurrentFood") < max)
            Unreal.Write(survival, "SurvivalComponent", "CurrentFood", max);
    }
}
