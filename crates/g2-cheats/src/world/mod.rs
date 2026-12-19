//! World and movement cheats (port of src/G2.Cheats/World): speeds, gravity, jumps, fall damage, day clock, save location / teleport.

mod ai_speed;
mod freeze_daytime;
mod game_speed;
mod gravity;
mod infinite_jumps;
mod movement_speed;
mod no_fall_damage;
mod player_speed;
mod save_location;
mod shared;
mod teleport;
mod time_pass_speed;
mod undo_teleport;

pub use ai_speed::AiSpeed;
pub use freeze_daytime::FreezeDaytime;
pub use game_speed::GameSpeed;
pub use gravity::Gravity;
pub use infinite_jumps::InfiniteJumps;
pub use movement_speed::MovementSpeed;
pub use no_fall_damage::NoFallDamage;
pub use player_speed::PlayerSpeed;
pub use save_location::SaveLocation;
pub use teleport::Teleport;
pub use time_pass_speed::TimePassSpeed;
pub use undo_teleport::UndoTeleport;

use crate::Cheat;

/// Moves a saved location slot straight up by `dz` units (used by the self-test's `--teleport-trace --up`
/// so the teleport is a real displacement). Fails with the usual message when the slot is empty.
pub fn raise_saved_slot(slot: i32, dz: f64) -> anyhow::Result<()> {
    let mut location = shared::PlayerLocation::shared();
    let p = location.slot_target(slot)?;
    location.save(slot, shared::Vec3 { z: p.z + dz, ..p });
    Ok(())
}

/// Every cheat implemented in this group.
pub fn cheats() -> Vec<Box<dyn Cheat>> {
    vec![
        Box::new(MovementSpeed::default()),
        Box::new(PlayerSpeed::default()),
        Box::new(AiSpeed::default()),
        Box::new(GameSpeed::default()),
        Box::new(InfiniteJumps::default()),
        Box::new(NoFallDamage::default()),
        Box::new(Gravity::default()),
        Box::new(FreezeDaytime),
        Box::new(TimePassSpeed::default()),
        Box::new(SaveLocation::default()),
        Box::new(Teleport::default()),
        Box::new(UndoTeleport),
    ]
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    #[test]
    fn registers_twelve_distinct_catalog_cheats() {
        let cheats = super::cheats();
        assert_eq!(cheats.len(), 12);
        let ids: HashSet<&str> = cheats.iter().map(|c| c.id()).collect();
        assert_eq!(ids.len(), 12, "duplicate ids");
        for id in ids {
            assert!(crate::find_definition(id).is_some(), "{id} not in the catalog");
        }
    }

    #[test]
    fn cheats_are_send() {
        fn assert_send<T: Send>() {}
        assert_send::<super::AiSpeed>();
        assert_send::<super::MovementSpeed>();
        assert_send::<super::Teleport>();
    }
}
