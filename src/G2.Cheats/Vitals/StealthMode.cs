namespace G2.Cheats.Vitals;

/// <summary>Tier 2: sets GameModeSettings.bCreaturesIgnorePlayers (the custom-game "creatures ignore players" rule, read live by AI code).</summary>
public sealed class StealthMode : Cheat
{
    public override string Id => "stealth_mode";
    private readonly BoolHold _ignore = new("SurvivalGameModeSettings", "bCreaturesIgnorePlayers");

    public override void Initialize()
    {
        VitalsChain.Require(Unreal, "World", "GameState");
        VitalsChain.Require(Unreal, "InGameGameState", "SurvivalModeManagerComponent");
        VitalsChain.Require(Unreal, "SurvivalModeManagerComponent", "GameModeSettings");
        VitalsChain.Require(Unreal, "SurvivalGameModeSettings", "bCreaturesIgnorePlayers");
    }

    public override void Reset() => _ignore.Forget();

    public override void Tick() => _ignore.Set(Unreal, VitalsChain.GameModeSettings(Unreal), true);

    public override void Disable() => _ignore.Restore(Unreal, VitalsChain.GameModeSettings(Unreal));
}
