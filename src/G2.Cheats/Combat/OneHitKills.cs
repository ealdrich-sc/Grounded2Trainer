namespace G2.Cheats.Combat;

/// <summary>
/// one_hit_kills: scales SurvivalGameModeSettings.PlayerDamageMultiplier by 100000.
/// The HealthComponent damage pipeline multiplies every hit whose DamageInfo.InstigatorController is a
/// SurvivalPlayerController by that field (see <see cref="GameModeSettingsOverride"/>), so anything the player
/// damages takes its whole health in one hit. Hits with no instigator (fall damage) use the enemy multiplier
/// and are unaffected. Components with HealthComponent.MaxHits > 0 use a fixed hits-to-kill rule instead.
/// </summary>
public sealed class OneHitKills : Cheat
{
    private const string Property = "PlayerDamageMultiplier";
    private const double Factor = 100_000;

    public override string Id => "one_hit_kills";

    public override void Initialize() => GameModeSettingsOverride.Validate(Unreal, Property);

    public override void Reset() => GameModeSettingsOverride.Reset(Id);

    public override void Tick() => GameModeSettingsOverride.SetFactor(Unreal, Property, Id, Factor);

    public override void Disable() => GameModeSettingsOverride.SetFactor(Unreal, Property, Id, null);
}
