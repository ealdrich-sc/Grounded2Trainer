//! All cheat implementations (C# discovered them by reflection; Rust lists them here).

use crate::Cheat;

/// One fresh instance of every implemented cheat, from the four group modules.
#[allow(unused_mut)]
pub fn all() -> Vec<Box<dyn Cheat>> {
    let mut all: Vec<Box<dyn Cheat>> = Vec::new();
    #[cfg(feature = "vitals")]
    all.extend(crate::vitals::cheats());
    #[cfg(feature = "world")]
    all.extend(crate::world::cheats());
    #[cfg(feature = "inventory")]
    all.extend(crate::inventory::cheats());
    #[cfg(feature = "combat")]
    all.extend(crate::combat::cheats());
    all
}
