//! Vitals cheats (port of src/G2.Cheats/Vitals): god mode, infinite health/stamina/food/water/oxygen, perfect block, body temperature, stealth, max health/stamina.

mod edit_max_health;
mod edit_max_stamina;
mod god_mode;
mod infinite_food;
mod infinite_health;
mod infinite_oxygen;
mod infinite_stamina;
mod infinite_water;
mod perfect_block;
mod shared;
mod stable_body_temperature;
mod stealth_mode;

pub use edit_max_health::EditMaxHealth;
pub use edit_max_stamina::EditMaxStamina;
pub use god_mode::GodMode;
pub use infinite_food::InfiniteFood;
pub use infinite_health::InfiniteHealth;
pub use infinite_oxygen::InfiniteOxygen;
pub use infinite_stamina::InfiniteStamina;
pub use infinite_water::InfiniteWater;
pub use perfect_block::PerfectBlock;
pub use stable_body_temperature::StableBodyTemperature;
pub use stealth_mode::StealthMode;

use crate::Cheat;

/// Every cheat implemented in this group.
pub fn cheats() -> Vec<Box<dyn Cheat>> {
    vec![
        Box::new(GodMode::default()),
        Box::new(InfiniteHealth),
        Box::new(InfiniteStamina::default()),
        Box::new(PerfectBlock::default()),
        Box::new(InfiniteFood::default()),
        Box::new(InfiniteWater::default()),
        Box::new(InfiniteOxygen::default()),
        Box::new(StableBodyTemperature),
        Box::new(StealthMode::default()),
        Box::new(EditMaxHealth::default()),
        Box::new(EditMaxStamina::default()),
    ]
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    #[test]
    fn cheats_are_eleven_distinct_catalog_ids() {
        let all = cheats();
        assert_eq!(all.len(), 11);
        let ids: HashSet<&str> = all.iter().map(|c| c.id()).collect();
        assert_eq!(ids.len(), all.len(), "duplicate ids");
        for id in ids {
            assert!(crate::find_definition(id).is_some(), "{id} is not in the catalog");
        }
    }

    #[test]
    fn cheats_are_send() {
        fn assert_send<T: Send>() {}
        assert_send::<GodMode>();
        assert_send::<InfiniteHealth>();
        assert_send::<InfiniteStamina>();
        assert_send::<PerfectBlock>();
        assert_send::<InfiniteFood>();
        assert_send::<InfiniteWater>();
        assert_send::<InfiniteOxygen>();
        assert_send::<StableBodyTemperature>();
        assert_send::<StealthMode>();
        assert_send::<EditMaxHealth>();
        assert_send::<EditMaxStamina>();
    }
}
