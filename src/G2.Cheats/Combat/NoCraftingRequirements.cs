using G2.Memory;

namespace G2.Cheats.Combat;

/// <summary>
/// no_crafting_requirements, two parts:
/// 1. Crafting: forces SurvivalGameModeSettings.bRecipesRequireIngredients = false (the Creative preset's value).
///    SurvivalModeManagerComponent::DoRecipesRequireIngredients returns it; the crafting UI (CanCraft) and about 15
///    native crafting paths check it before requiring/consuming ingredients.
/// 2. Item tier upgrades (workbench "upgrade") do not consult that flag. In the server handler
///    (SurvivalPlayerController::ServerUpgradeItemTier_Implementation) the cost is computed as
///        xor ebp,ebp ; mov rcx,rdi ; test eax,eax ; cmovg ebp,eax      ; ebp = max(cost, 0)
///    then "owned >= ebp" is checked and ebp items are removed one by one. Replacing the cmovg with a 3-byte NOP
///    leaves the cost at 0, so the check passes and nothing is consumed. Optional: if the signature is missing only
///    part 1 is used. If the NOP is already there when we attach (left by a trainer that was killed), that is
///    recognised; Disable then writes the original cmovg back.
/// </summary>
public sealed class NoCraftingRequirements : Cheat
{
    private const string Property = "bRecipesRequireIngredients";

    // mov rdx,[rax] ; call GetTierUpgradeItemCost ; xor ebp,ebp ; mov rcx,rdi ; test eax,eax ; cmovg ebp,eax ; call ... ; lea rdx,[rsp+..] ; mov rcx,rdi ; lea ebx,[rax+1]
    private static readonly Pattern UpgradeCostSig = Pattern.Parse("48 8B 10 E8 ?? ?? ?? ?? 33 ED 48 8B CF 85 C0 0F 4F E8 E8 ?? ?? ?? ?? 48 8D 54 24 ?? 48 8B CF 8D 58 01");
    // Same site with our patch already applied.
    private static readonly Pattern PatchedSig = Pattern.Parse("48 8B 10 E8 ?? ?? ?? ?? 33 ED 48 8B CF 85 C0 0F 1F 00 E8 ?? ?? ?? ?? 48 8D 54 24 ?? 48 8B CF 8D 58 01");
    private const int CmovOffset = 15;
    private static readonly byte[] CmovBytes = { 0x0F, 0x4F, 0xE8 };
    private static readonly byte[] Nop3 = { 0x0F, 0x1F, 0x00 }; // nop dword ptr [rax]

    private ulong _upgradeSite;
    /// <summary>The NOP was at the site before we patched anything; Disable must put the cmovg back itself.</summary>
    private bool _foreignPatch;

    public override string Id => "no_crafting_requirements";

    public override void Initialize()
    {
        GameModeSettingsOverride.Validate(Unreal, Property);
        var hits = Context.Image.Scan(UpgradeCostSig, max: 2);
        if (hits.Count == 0) hits = Context.Image.Scan(PatchedSig, max: 2);
        _upgradeSite = hits.Count == 1 ? hits[0] + CmovOffset : 0;
    }

    public override void Reset()
    {
        _upgradeSite = 0;
        _foreignPatch = false;
        GameModeSettingsOverride.Reset(Id);
    }

    public override void Enable()
    {
        if (_upgradeSite == 0 || Patches.IsApplied(_upgradeSite)) return;
        var live = Process.ReadBytes(_upgradeSite, 3);
        if (live != null && live.AsSpan().SequenceEqual(Nop3)) { _foreignPatch = true; return; }
        if (!Patches.Apply(_upgradeSite, Nop3, CmovBytes))
            throw new InvalidOperationException("Could not patch the item-upgrade cost check (code differs from the expected bytes or is not writable).");
    }

    public override void Tick() => GameModeSettingsOverride.SetFlag(Unreal, Property, Id, false);

    public override void Disable()
    {
        GameModeSettingsOverride.SetFlag(Unreal, Property, Id, null);
        if (_upgradeSite == 0) return;
        if (Patches.IsApplied(_upgradeSite))
        {
            if (!Patches.Restore(_upgradeSite)) throw new InvalidOperationException("Could not restore the item-upgrade cost check.");
        }
        else if (_foreignPatch)
        {
            var live = Process.ReadBytes(_upgradeSite, 3);
            if (live != null && live.AsSpan().SequenceEqual(Nop3) && !Process.TryWriteProtected(_upgradeSite, CmovBytes))
                throw new InvalidOperationException("Could not restore the item-upgrade cost check.");
            _foreignPatch = false;
        }
    }
}
