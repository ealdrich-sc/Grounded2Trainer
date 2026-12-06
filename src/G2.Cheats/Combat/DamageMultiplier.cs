namespace G2.Cheats.Combat;

/// <summary>
/// damage_multiplier: scales SurvivalGameModeSettings.PlayerDamageMultiplier (the game-mode "player damage"
/// setting, 1.25 on Relaxed) by Value. The HealthComponent damage pipeline applies it to every hit instigated by a
/// SurvivalPlayerController, after armour/resistances. Combines multiplicatively with one_hit_kills.
/// </summary>
public sealed class DamageMultiplier : Cheat
{
    private const string Property = "PlayerDamageMultiplier";

    public override string Id => "damage_multiplier";

    public override void Initialize() => GameModeSettingsOverride.Validate(Unreal, Property);

    public override void Reset() => GameModeSettingsOverride.Reset(Id);

    public override void Tick() => GameModeSettingsOverride.SetFactor(Unreal, Property, Id, Math.Max(1.0, Value));

    public override void Disable() => GameModeSettingsOverride.SetFactor(Unreal, Property, Id, null);
}
