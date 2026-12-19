//! Inventory cheats (port of src/G2.Cheats/Inventory): currencies, item amount, carry capacity, cooldowns, durability, torch, analyzer, brain power.
//!
//! Persistent values (science, molars, item amounts, stacks filled above the normal maximum) are intentionally not
//! restored on Disable, as in the C# trainer. The shared helpers in [`shared`] are stateless (the C# helper class had
//! no static state); per-cheat caches live in the cheat structs and are cleared from `reset`.

mod edit_item_amount;
mod edit_max_carry_capacity;
mod edit_mega_milk_molar;
mod edit_milk_molar;
mod edit_raw_science;
mod fast_brain_power;
mod infinite_analyzer_charges;
mod infinite_equipment_durability;
mod infinite_torch_duration;
mod instant_item_cooldown;
mod shared;

pub use edit_item_amount::EditItemAmount;
pub use edit_max_carry_capacity::EditMaxCarryCapacity;
pub use edit_mega_milk_molar::EditMegaMilkMolar;
pub use edit_milk_molar::EditMilkMolar;
pub use edit_raw_science::EditRawScience;
pub use fast_brain_power::FastBrainPower;
pub use infinite_analyzer_charges::InfiniteAnalyzerCharges;
pub use infinite_equipment_durability::InfiniteEquipmentDurability;
pub use infinite_torch_duration::InfiniteTorchDuration;
pub use instant_item_cooldown::InstantItemCooldown;

use crate::Cheat;

/// Every cheat implemented in this group.
pub fn cheats() -> Vec<Box<dyn Cheat>> {
    vec![
        Box::new(EditRawScience::default()),
        Box::new(EditMilkMolar::default()),
        Box::new(EditMegaMilkMolar::default()),
        Box::new(EditItemAmount::default()),
        Box::new(EditMaxCarryCapacity::default()),
        Box::new(InstantItemCooldown::default()),
        Box::new(InfiniteEquipmentDurability::default()),
        Box::new(InfiniteTorchDuration::default()),
        Box::new(InfiniteAnalyzerCharges::default()),
        Box::new(FastBrainPower::default()),
    ]
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::edit_item_amount::stack_target;
    use super::edit_max_carry_capacity::carry_target;
    use super::edit_mega_milk_molar::mega_molars_spent;
    use super::edit_milk_molar::upgrade_spent;
    use super::fast_brain_power::is_plausible_research;
    use super::infinite_equipment_durability::{track_durability, Seen};
    use super::instant_item_cooldown::should_cut;
    use super::*;

    #[test]
    fn registers_ten_distinct_catalog_cheats() {
        let all = cheats();
        assert_eq!(10, all.len());
        let ids: HashSet<&str> = all.iter().map(|c| c.id()).collect();
        assert_eq!(10, ids.len(), "duplicate ids");
        for id in ids {
            assert!(crate::find_definition(id).is_some(), "{id} is not in the catalog");
        }
    }

    #[test]
    fn mega_molars_cost_is_triangular_and_rejects_bad_tiers() {
        assert_eq!(Some(0), mega_molars_spent([]));
        assert_eq!(Some(1 + 3 + 6), mega_molars_spent([1, 2, 3]));
        assert_eq!(Some(5050), mega_molars_spent([100, 0]));
        assert_eq!(None, mega_molars_spent([1, 101]));
        assert_eq!(None, mega_molars_spent([-1]));
    }

    #[test]
    fn milk_molar_tier_costs() {
        // No custom costs: base + t for each tier.
        assert_eq!((5 + 1) + (5 + 2) + (5 + 3), upgrade_spent(3, 3, 5, |_| None));
        // Custom cost on the second tier only.
        assert_eq!(6 + 20 + 8, upgrade_spent(3, 3, 5, |i| (i == 1).then_some(20)));
        // Tier array shorter than the tier: one tier past the end is charged base + t, further ones nothing.
        let mut asked = Vec::new();
        assert_eq!(6 + 7, upgrade_spent(4, 1, 5, |i| {
            asked.push(i);
            None
        }));
        assert_eq!(vec![0], asked); // custom costs are only read inside the array
        assert_eq!(0, upgrade_spent(0, 3, 5, |_| Some(99)));
    }

    #[test]
    fn item_amount_is_clamped_to_max_stack_and_9999() {
        assert_eq!(50, stack_target(50.0, 99));
        assert_eq!(99, stack_target(500.0, 99));
        assert_eq!(1, stack_target(0.0, 99));
        assert_eq!(9999, stack_target(1e9, 20000));
        assert_eq!(7, stack_target(7.9, 99));
    }

    #[test]
    fn carry_capacity_targets() {
        assert_eq!(None, carry_target(1, 500.0));
        assert_eq!(None, carry_target(0, 500.0));
        assert_eq!(Some(500), carry_target(20, 500.0));
        assert_eq!(Some(50), carry_target(50, 10.0)); // never below the original
        assert_eq!(Some(9999), carry_target(20, 1e9));
    }

    #[test]
    fn research_capture_range() {
        assert!(!is_plausible_research(0));
        assert!(is_plausible_research(1));
        assert!(is_plausible_research(99_999));
        assert!(!is_plausible_research(100_000));
        assert!(!is_plausible_research(-5));
    }

    #[test]
    fn durability_tracks_highest_seen_per_row() {
        let (s, w) = track_durability(None, 7, 80.0);
        assert_eq!((Seen { row: 7, max: 80.0 }, None), (s, w));
        let (s, w) = track_durability(Some(s), 7, 60.0);
        assert_eq!((Seen { row: 7, max: 80.0 }, Some(80.0)), (s, w));
        // Different row: the item object was reused, start over.
        let (s, w) = track_durability(Some(s), 8, 30.0);
        assert_eq!((Seen { row: 8, max: 30.0 }, None), (s, w));
        // Implausible values are not taken as the maximum.
        let (s, w) = track_durability(Some(s), 8, 2_000_000.0);
        assert_eq!((Seen { row: 8, max: 30.0 }, None), (s, w));
        // No durability at all: nothing written.
        assert_eq!((Seen { row: 9, max: 0.0 }, None), track_durability(None, 9, 0.0));
    }

    #[test]
    fn cooldown_cut_range() {
        assert!(!should_cut(0.0));
        assert!(!should_cut(0.001));
        assert!(should_cut(0.5));
        assert!(!should_cut(3600.0));
    }

    #[test]
    fn cheats_are_send() {
        fn assert_send<T: Send>() {}
        assert_send::<EditRawScience>();
        assert_send::<EditMilkMolar>();
        assert_send::<EditMegaMilkMolar>();
        assert_send::<EditItemAmount>();
        assert_send::<EditMaxCarryCapacity>();
        assert_send::<InstantItemCooldown>();
        assert_send::<InfiniteEquipmentDurability>();
        assert_send::<InfiniteTorchDuration>();
        assert_send::<InfiniteAnalyzerCharges>();
        assert_send::<FastBrainPower>();
    }
}
