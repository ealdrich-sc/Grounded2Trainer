namespace G2.Cheats.Combat;

/// <summary>
/// defense_multiplier: divides SurvivalGameModeSettings.EnemyDamageMultiplier (the game-mode "enemy damage"
/// setting, 0.5 on Relaxed) by Value. The HealthComponent damage pipeline applies that field (times the NG+ scale)
/// to every hit whose instigator is NOT a SurvivalPlayerController - creatures, and instigator-less damage such as
/// falls. Side effect: it is not limited to the player as victim, so creature-vs-creature, creature-vs-building and
/// pet/mount damage (AI controllers) are reduced by the same factor.
/// </summary>
public sealed class DefenseMultiplier : Cheat
{
    private const string Property = "EnemyDamageMultiplier";

    public override string Id => "defense_multiplier";

    public override void Initialize() => GameModeSettingsOverride.Validate(Unreal, Property);

    public override void Reset() => GameModeSettingsOverride.Reset(Id);

    public override void Tick() => GameModeSettingsOverride.SetFactor(Unreal, Property, Id, 1.0 / Math.Max(1.0, Value));

    public override void Disable() => GameModeSettingsOverride.SetFactor(Unreal, Property, Id, null);
}
