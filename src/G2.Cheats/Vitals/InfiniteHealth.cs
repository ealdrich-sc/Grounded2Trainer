namespace G2.Cheats.Vitals;

/// <summary>Tier 1: holds HealthComponent.CurrentDamage at 0 (current health = effective max - CurrentDamage) while alive.</summary>
public sealed class InfiniteHealth : Cheat
{
    public override string Id => "infinite_health";

    public override void Initialize()
    {
        VitalsChain.Require(Unreal, "SurvivalCharacter", "HealthComponent");
        VitalsChain.Require(Unreal, "HealthComponent", "CurrentDamage", "HealthState");
    }

    public override void Reset() => VitalsChain.Reset();

    public override void Tick()
    {
        ulong health = VitalsChain.Component(Unreal, "HealthComponent");
        if (health == 0 || Unreal.Read<byte>(health, "HealthComponent", "HealthState") != 0) return; // 0 = EHealthState::Alive
        if (Unreal.Read<float>(health, "HealthComponent", "CurrentDamage") > 0)
            Unreal.Write(health, "HealthComponent", "CurrentDamage", 0f);
    }
}
