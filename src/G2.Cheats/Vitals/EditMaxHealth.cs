namespace G2.Cheats.Vitals;

/// <summary>Tier 1: sets HealthComponent.MaxHealth (the base; GetMaxHealth adds stat bonuses and multipliers on top) to Value,
/// never below CurrentDamage + 1 so current health (max - CurrentDamage) cannot go to zero or negative.</summary>
public sealed class EditMaxHealth : Cheat
{
    public override string Id => "edit_max_health";
    private readonly FloatHold _max = new("HealthComponent", "MaxHealth");

    public override void Initialize()
    {
        VitalsChain.Require(Unreal, "SurvivalCharacter", "HealthComponent");
        Unreal.CheckedOffset<float>("HealthComponent", "MaxHealth");
        Unreal.CheckedOffset<float>("HealthComponent", "CurrentDamage");
    }

    public override void Reset()
    {
        _max.Forget();
        VitalsChain.Reset();
    }

    public override void Tick()
    {
        if (Value <= 0) return;
        ulong health = VitalsChain.Component(Unreal, "HealthComponent");
        if (health == 0) return;
        float damage = Unreal.Read<float>(health, "HealthComponent", "CurrentDamage");
        float floor = float.IsFinite(damage) && damage > 0 ? damage + 1f : 1f;
        _max.Set(Unreal, health, Math.Max((float)Value, floor));
    }

    public override void Disable() => _max.Restore(Unreal, VitalsChain.Component(Unreal, "HealthComponent"));
}
