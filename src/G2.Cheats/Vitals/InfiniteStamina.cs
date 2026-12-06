namespace G2.Cheats.Vitals;

/// <summary>Tier 2: clears GameModeSettings.bStaminaEnabled (what the dev "Stamina" cheat does); StaminaComponent::ConsumeStamina skips when it is off.</summary>
public sealed class InfiniteStamina : Cheat
{
    public override string Id => "infinite_stamina";
    private readonly BoolHold _enabled = new("SurvivalGameModeSettings", "bStaminaEnabled");

    public override void Initialize()
    {
        VitalsChain.Require(Unreal, "World", "GameState");
        VitalsChain.Require(Unreal, "InGameGameState", "SurvivalModeManagerComponent");
        VitalsChain.Require(Unreal, "SurvivalModeManagerComponent", "GameModeSettings");
        VitalsChain.Require(Unreal, "SurvivalGameModeSettings", "bStaminaEnabled");
    }

    public override void Reset() => _enabled.Forget();

    public override void Tick() => _enabled.Set(Unreal, VitalsChain.GameModeSettings(Unreal), false);

    public override void Disable() => _enabled.Restore(Unreal, VitalsChain.GameModeSettings(Unreal));
}
