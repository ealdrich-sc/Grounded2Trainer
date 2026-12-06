namespace G2.Cheats.Vitals;

/// <summary>Tier 1: sets StaminaComponent.MaxStamina (the base; GetMaxStamina adds a stat bonus on top) to Value.</summary>
public sealed class EditMaxStamina : Cheat
{
    public override string Id => "edit_max_stamina";
    private readonly FloatHold _max = new("StaminaComponent", "MaxStamina");

    public override void Initialize()
    {
        VitalsChain.Require(Unreal, "SurvivalCharacter", "StaminaComponent");
        VitalsChain.Require(Unreal, "StaminaComponent", "MaxStamina");
    }

    public override void Reset()
    {
        _max.Forget();
        VitalsChain.Reset();
    }

    public override void Tick()
    {
        if (Value > 0) _max.Set(Unreal, VitalsChain.Component(Unreal, "StaminaComponent"), (float)Value);
    }

    public override void Disable() => _max.Restore(Unreal, VitalsChain.Component(Unreal, "StaminaComponent"));
}
