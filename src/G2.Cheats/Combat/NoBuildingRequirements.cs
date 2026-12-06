namespace G2.Cheats.Combat;

/// <summary>
/// no_building_requirements: forces SurvivalGameModeSettings.bAutoCompleteBuildings = true, the flag the Creative
/// preset uses. SurvivalModeManagerComponent::ShouldAutoCompleteBuildings returns it, and Building actors query it
/// (through their cached GameModeManagerComponent) when deciding whether a blueprint still needs materials.
/// </summary>
public sealed class NoBuildingRequirements : Cheat
{
    private const string Property = "bAutoCompleteBuildings";

    public override string Id => "no_building_requirements";

    public override void Initialize() => GameModeSettingsOverride.Validate(Unreal, Property);

    public override void Reset() => GameModeSettingsOverride.Reset(Id);

    public override void Tick() => GameModeSettingsOverride.SetFlag(Unreal, Property, Id, true);

    public override void Disable() => GameModeSettingsOverride.SetFlag(Unreal, Property, Id, null);
}
