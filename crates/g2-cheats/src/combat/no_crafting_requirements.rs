use std::sync::LazyLock;

use anyhow::{bail, Result};
use g2_memory::{Memory, MemoryExt, ModuleImage, PatchManager, Pattern};

use super::settings_override;
use crate::{Cheat, CheatContext};

const PROPERTY: &str = "bRecipesRequireIngredients";

// mov rdx,[rax] ; call GetTierUpgradeItemCost ; xor ebp,ebp ; mov rcx,rdi ; test eax,eax ; cmovg ebp,eax ; call ... ; lea rdx,[rsp+..] ; mov rcx,rdi ; lea ebx,[rax+1]
const UPGRADE_COST_SIG: &str =
    "48 8B 10 E8 ?? ?? ?? ?? 33 ED 48 8B CF 85 C0 0F 4F E8 E8 ?? ?? ?? ?? 48 8D 54 24 ?? 48 8B CF 8D 58 01";
// Same site with our patch already applied.
const PATCHED_SIG: &str =
    "48 8B 10 E8 ?? ?? ?? ?? 33 ED 48 8B CF 85 C0 0F 1F 00 E8 ?? ?? ?? ?? 48 8D 54 24 ?? 48 8B CF 8D 58 01";
const CMOV_OFFSET: u64 = 15;
const CMOV_BYTES: [u8; 3] = [0x0F, 0x4F, 0xE8];
const NOP3: [u8; 3] = [0x0F, 0x1F, 0x00]; // nop dword ptr [rax]

static UPGRADE_COST_PATTERN: LazyLock<Pattern> =
    LazyLock::new(|| Pattern::parse(UPGRADE_COST_SIG).expect("valid upgrade cost signature"));
static PATCHED_PATTERN: LazyLock<Pattern> =
    LazyLock::new(|| Pattern::parse(PATCHED_SIG).expect("valid patched upgrade cost signature"));

/// no_crafting_requirements, two parts:
/// 1. Crafting: forces SurvivalGameModeSettings.bRecipesRequireIngredients = false (the Creative preset's value).
///    SurvivalModeManagerComponent::DoRecipesRequireIngredients returns it; the crafting UI (CanCraft) and about 15
///    native crafting paths check it before requiring/consuming ingredients.
/// 2. Item tier upgrades (workbench "upgrade") do not consult that flag. In the server handler
///    (SurvivalPlayerController::ServerUpgradeItemTier_Implementation) the cost is computed as
///    `xor ebp,ebp ; mov rcx,rdi ; test eax,eax ; cmovg ebp,eax      ; ebp = max(cost, 0)`
///    then "owned >= ebp" is checked and ebp items are removed one by one. Replacing the cmovg with a 3-byte NOP
///    leaves the cost at 0, so the check passes and nothing is consumed. Optional: if the signature is missing only
///    part 1 is used. If the NOP is already there when we attach (left by a trainer that was killed), that is
///    recognised; disable then writes the original cmovg back.
#[derive(Default)]
pub struct NoCraftingRequirements {
    upgrade: UpgradePatch,
}

/// Part 2 (the code patch), kept apart from the context so it can be tested against fake memory.
#[derive(Default)]
struct UpgradePatch {
    /// Address of the cmovg, or 0 when the signature was not found (exactly once).
    site: u64,
    /// The NOP was at the site before we patched anything; disable must put the cmovg back itself.
    foreign_patch: bool,
}

impl UpgradePatch {
    fn locate(image: &ModuleImage) -> u64 {
        let mut hits = image.scan(&UPGRADE_COST_PATTERN, true, 2);
        if hits.is_empty() {
            hits = image.scan(&PATCHED_PATTERN, true, 2);
        }
        if hits.len() == 1 {
            hits[0] + CMOV_OFFSET
        } else {
            0
        }
    }

    fn enable(&mut self, memory: &dyn Memory, patches: &mut PatchManager) -> Result<()> {
        if self.site == 0 || patches.is_applied(self.site) {
            return Ok(());
        }
        if memory.read_bytes(self.site, 3).is_some_and(|live| live == NOP3) {
            self.foreign_patch = true;
            return Ok(());
        }
        if !patches.apply(self.site, &NOP3, &CMOV_BYTES) {
            bail!("Could not patch the item-upgrade cost check (code differs from the expected bytes or is not writable).");
        }
        Ok(())
    }

    fn disable(&mut self, memory: &dyn Memory, patches: &mut PatchManager) -> Result<()> {
        if self.site == 0 {
            return Ok(());
        }
        if patches.is_applied(self.site) {
            if !patches.restore(self.site) {
                bail!("Could not restore the item-upgrade cost check.");
            }
        } else if self.foreign_patch {
            if memory.read_bytes(self.site, 3).is_some_and(|live| live == NOP3)
                && !memory.try_write_protected(self.site, &CMOV_BYTES)
            {
                bail!("Could not restore the item-upgrade cost check.");
            }
            self.foreign_patch = false;
        }
        Ok(())
    }
}

impl Cheat for NoCraftingRequirements {
    fn id(&self) -> &'static str {
        "no_crafting_requirements"
    }

    fn initialize(&mut self, ctx: &mut CheatContext) -> Result<()> {
        settings_override::validate(&ctx.unreal, PROPERTY)?;
        self.upgrade.site = UpgradePatch::locate(&ctx.image);
        Ok(())
    }

    fn reset(&mut self) {
        self.upgrade = UpgradePatch::default();
        settings_override::reset(self.id());
    }

    fn enable(&mut self, ctx: &mut CheatContext) -> Result<()> {
        self.upgrade.enable(&*ctx.process, &mut ctx.patches)
    }

    fn tick(&mut self, ctx: &mut CheatContext) -> Result<()> {
        settings_override::set_flag(&ctx.unreal, PROPERTY, self.id(), Some(false))
    }

    fn disable(&mut self, ctx: &mut CheatContext) -> Result<()> {
        settings_override::set_flag(&ctx.unreal, PROPERTY, self.id(), None)?;
        self.upgrade.disable(&*ctx.process, &mut ctx.patches)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use g2_memory::fake::FakeMemory;
    use g2_memory::{ImageSection, SharedMemory};

    use super::*;

    const BASE: u64 = 0x1_4000_0000;
    const SITE_RVA: usize = 0x1000;

    fn site_bytes(sig: &str) -> Vec<u8> {
        sig.split_whitespace().map(|t| if t == "??" { 0x90 } else { u8::from_str_radix(t, 16).unwrap() }).collect()
    }

    fn image_with(sites: &[(usize, &str)], executable: bool) -> ModuleImage {
        let mut data = vec![0xCCu8; 0x4000];
        for &(rva, sig) in sites {
            let b = site_bytes(sig);
            data[rva..rva + b.len()].copy_from_slice(&b);
        }
        let size = data.len();
        ModuleImage {
            base: BASE,
            data,
            sections: vec![ImageSection { name: ".text".into(), rva: 0, size, executable, writable: false }],
        }
    }

    fn fake_with_site(code: &[u8]) -> (Arc<FakeMemory>, PatchManager, u64) {
        let fake = Arc::new(FakeMemory::new());
        let mut bytes = vec![0xCCu8; 0x100];
        bytes[0x20..0x20 + code.len()].copy_from_slice(code);
        fake.map_bytes(BASE, bytes);
        let patches = PatchManager::new(fake.clone() as SharedMemory);
        (fake, patches, BASE + 0x20)
    }

    #[test]
    fn signatures_parse_and_point_at_the_cmov() {
        assert_eq!(UPGRADE_COST_PATTERN.len(), 34);
        assert_eq!(PATCHED_PATTERN.len(), 34);
        let original = site_bytes(UPGRADE_COST_SIG);
        let patched = site_bytes(PATCHED_SIG);
        assert_eq!(original[CMOV_OFFSET as usize..CMOV_OFFSET as usize + 3], CMOV_BYTES);
        assert_eq!(patched[CMOV_OFFSET as usize..CMOV_OFFSET as usize + 3], NOP3);
        assert_eq!(UPGRADE_COST_PATTERN.find(&original, 0), Some(0));
        assert_eq!(UPGRADE_COST_PATTERN.find(&patched, 0), None);
        assert_eq!(PATCHED_PATTERN.find(&patched, 0), Some(0));
    }

    #[test]
    fn locate_requires_a_unique_match() {
        let one = image_with(&[(SITE_RVA, UPGRADE_COST_SIG)], true);
        assert_eq!(UpgradePatch::locate(&one), BASE + SITE_RVA as u64 + CMOV_OFFSET);

        let already_patched = image_with(&[(SITE_RVA, PATCHED_SIG)], true);
        assert_eq!(UpgradePatch::locate(&already_patched), BASE + SITE_RVA as u64 + CMOV_OFFSET);

        let two = image_with(&[(SITE_RVA, UPGRADE_COST_SIG), (0x2000, UPGRADE_COST_SIG)], true);
        assert_eq!(UpgradePatch::locate(&two), 0);

        // An unpatched hit takes precedence: the patched signature is only a fallback when there is none.
        let mixed = image_with(&[(SITE_RVA, UPGRADE_COST_SIG), (0x2000, PATCHED_SIG)], true);
        assert_eq!(UpgradePatch::locate(&mixed), BASE + SITE_RVA as u64 + CMOV_OFFSET);

        assert_eq!(UpgradePatch::locate(&image_with(&[], true)), 0);
        assert_eq!(UpgradePatch::locate(&image_with(&[(SITE_RVA, UPGRADE_COST_SIG)], false)), 0);
    }

    #[test]
    fn missing_signature_does_nothing() {
        let (fake, mut patches, _) = fake_with_site(&CMOV_BYTES);
        let mut p = UpgradePatch::default();
        p.enable(&*fake, &mut patches).unwrap();
        p.disable(&*fake, &mut patches).unwrap();
        assert_eq!(fake.protected_writes(), 0);
    }

    #[test]
    fn enable_patches_and_disable_restores() {
        let (fake, mut patches, site) = fake_with_site(&CMOV_BYTES);
        let mut p = UpgradePatch { site, foreign_patch: false };
        p.enable(&*fake, &mut patches).unwrap();
        assert_eq!(fake.peek(site, 3), NOP3);
        assert!(patches.is_applied(site));
        p.enable(&*fake, &mut patches).unwrap(); // already applied: no-op
        assert_eq!(fake.protected_writes(), 1);
        p.disable(&*fake, &mut patches).unwrap();
        assert_eq!(fake.peek(site, 3), CMOV_BYTES);
        assert!(!patches.is_applied(site));
    }

    #[test]
    fn unexpected_bytes_are_refused() {
        let (fake, mut patches, site) = fake_with_site(&[0x0F, 0x4C, 0xE8]); // cmovl: not our code
        let mut p = UpgradePatch { site, foreign_patch: false };
        let err = p.enable(&*fake, &mut patches).unwrap_err();
        assert_eq!(
            err.to_string(),
            "Could not patch the item-upgrade cost check (code differs from the expected bytes or is not writable)."
        );
        assert_eq!(fake.peek(site, 3), [0x0F, 0x4C, 0xE8]);
    }

    #[test]
    fn foreign_nop_is_recognised_and_undone_on_disable() {
        let (fake, mut patches, site) = fake_with_site(&NOP3);
        let mut p = UpgradePatch { site, foreign_patch: false };
        p.enable(&*fake, &mut patches).unwrap();
        assert!(p.foreign_patch);
        assert!(!patches.is_applied(site));
        assert_eq!(fake.protected_writes(), 0);
        p.disable(&*fake, &mut patches).unwrap();
        assert_eq!(fake.peek(site, 3), CMOV_BYTES);
        assert!(!p.foreign_patch);
    }

    #[test]
    fn foreign_patch_disable_leaves_changed_code_alone() {
        let (fake, mut patches, site) = fake_with_site(&NOP3);
        let mut p = UpgradePatch { site, foreign_patch: false };
        p.enable(&*fake, &mut patches).unwrap();
        fake.poke(site, &[0x0F, 0x4C, 0xE8]); // something else rewrote it meanwhile
        p.disable(&*fake, &mut patches).unwrap();
        assert_eq!(fake.peek(site, 3), [0x0F, 0x4C, 0xE8]);
        assert!(!p.foreign_patch);
    }
}
