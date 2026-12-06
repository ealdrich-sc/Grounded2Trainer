namespace G2.Cheats.Vitals;

/// <summary>Tier 1: holds BodyTemperatureComponent.CurrentBodyTemperature at 0 (neutral; negative = chill toward MaxChill, positive = sizzle).</summary>
public sealed class StableBodyTemperature : Cheat
{
    public override string Id => "stable_body_temperature";

    public override void Initialize()
    {
        VitalsChain.Require(Unreal, "SurvivalCharacter", "BodyTemperatureComponent");
        VitalsChain.Require(Unreal, "BodyTemperatureComponent", "CurrentBodyTemperature", "CurrentBodyTemperaturePerSecond");
    }

    public override void Reset() => VitalsChain.Reset();

    public override void Tick()
    {
        ulong temperature = VitalsChain.Component(Unreal, "BodyTemperatureComponent");
        if (temperature == 0) return;
        if (Unreal.Read<float>(temperature, "BodyTemperatureComponent", "CurrentBodyTemperature") != 0f)
            Unreal.Write(temperature, "BodyTemperatureComponent", "CurrentBodyTemperature", 0f);
        if (Unreal.Read<float>(temperature, "BodyTemperatureComponent", "CurrentBodyTemperaturePerSecond") != 0f)
            Unreal.Write(temperature, "BodyTemperatureComponent", "CurrentBodyTemperaturePerSecond", 0f);
    }
}
