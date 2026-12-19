//! Combat and game-mode cheats (port of src/G2.Cheats/Combat): one hit kills, damage/defense multipliers,
//! crafting/building requirements. All of them work through `settings_override`, the shared reversible override
//! of the live SurvivalGameModeSettings object; no_crafting_requirements also carries the trainer's only code patch.

mod damage_multiplier;
mod defense_multiplier;
mod no_building_requirements;
mod no_crafting_requirements;
mod one_hit_kills;
mod settings_override;

pub use damage_multiplier::DamageMultiplier;
pub use defense_multiplier::DefenseMultiplier;
pub use no_building_requirements::NoBuildingRequirements;
pub use no_crafting_requirements::NoCraftingRequirements;
pub use one_hit_kills::OneHitKills;

use crate::Cheat;

/// Every cheat implemented in this group.
pub fn cheats() -> Vec<Box<dyn Cheat>> {
    vec![
        Box::new(OneHitKills),
        Box::new(DamageMultiplier::default()),
        Box::new(DefenseMultiplier::default()),
        Box::new(NoCraftingRequirements::default()),
        Box::new(NoBuildingRequirements),
    ]
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    #[test]
    fn cheats_are_distinct_catalog_entries() {
        let list = cheats();
        assert_eq!(list.len(), 5);
        let ids: HashSet<&str> = list.iter().map(|c| c.id()).collect();
        assert_eq!(ids.len(), 5);
        for id in ids {
            assert!(crate::find_definition(id).is_some(), "{id} is not in the catalog");
        }
    }

    #[test]
    fn cheats_are_send() {
        fn assert_send<T: Send>() {}
        assert_send::<OneHitKills>();
        assert_send::<DamageMultiplier>();
        assert_send::<DefenseMultiplier>();
        assert_send::<NoCraftingRequirements>();
        assert_send::<NoBuildingRequirements>();
    }
}
