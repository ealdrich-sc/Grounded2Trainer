//! Port of tests/G2.Tests/CatalogTests.cs, plus host checks that need no game.

use std::collections::HashSet;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use g2_cheats::{registry, Cheat, CheatHost, CheatKind, CheatStatus, HostOptions, CATALOG};

#[test]
#[cfg(all(feature = "vitals", feature = "world", feature = "inventory", feature = "combat"))]
fn every_catalog_entry_has_exactly_one_implementation() {
    let ids: Vec<&str> = registry::all().iter().map(|c| c.id()).collect();
    let unique: HashSet<&str> = ids.iter().copied().collect();
    assert_eq!(ids.len(), unique.len(), "duplicate implementations: {ids:?}");
    let catalog: HashSet<&str> = CATALOG.iter().map(|d| d.id).collect();
    let missing: Vec<_> = catalog.difference(&unique).collect();
    let extra: Vec<_> = unique.difference(&catalog).collect();
    assert!(missing.is_empty(), "no implementation for {missing:?}");
    assert!(extra.is_empty(), "not in the catalog: {extra:?}");
}

#[test]
fn catalog_has_thirty_eight_unique_ids() {
    assert_eq!(38, CATALOG.len());
    let ids: HashSet<&str> = CATALOG.iter().map(|d| d.id).collect();
    assert_eq!(38, ids.len());
}

#[test]
fn catalog_values_match_the_csharp_definitions() {
    let dmg = g2_cheats::find_definition("damage_multiplier").unwrap();
    assert_eq!((Some(2.0), Some(0.5), 1.0, 100.0), (dmg.default_value, dmg.step, dmg.min, dmg.max));
    let tp = g2_cheats::find_definition("teleport").unwrap();
    assert_eq!(CheatKind::Action, tp.kind);
    assert_eq!(1, tp.column);
    let god = g2_cheats::find_definition("god_mode").unwrap();
    assert_eq!((None, 0.0, 999_999_999.0, CheatKind::Toggle), (god.default_value, god.min, god.max, god.kind));
}

struct Dummy;
impl Cheat for Dummy {
    fn id(&self) -> &'static str {
        "god_mode"
    }
}

#[test]
fn unstarted_host_has_waiting_entries_and_clamps_values() {
    let notified = Arc::new(AtomicUsize::new(0));
    let n = notified.clone();
    let host = CheatHost::new(HostOptions {
        read_only: true,
        on_change: Some(Arc::new(move || {
            n.fetch_add(1, Ordering::SeqCst);
        })),
        cheats: Some(vec![Box::new(Dummy) as Box<dyn Cheat>]),
    });
    let entries = host.entries();
    assert_eq!(38, entries.len());
    assert!(entries.iter().all(|e| e.status == CheatStatus::Waiting && e.message.is_none()));
    assert_eq!(Some(500000.0), host.entry("edit_raw_science").map(|e| e.value));
    assert_eq!(Some(0.0), host.entry("god_mode").map(|e| e.value));
    assert!(!host.is_attached());
    assert_eq!("Waiting for game", host.status_text());
    assert_eq!(None, host.process_name());
    assert_eq!(0, host.process_id());

    host.set_value("damage_multiplier", 1000.0);
    assert_eq!(100.0, host.entry("damage_multiplier").unwrap().value);
    host.set_value("damage_multiplier", -5.0);
    assert_eq!(1.0, host.entry("damage_multiplier").unwrap().value);
    assert_eq!(2, notified.load(Ordering::SeqCst));
    assert_eq!(2, host.change_count());

    host.set_value("no_such_id", 1.0); // ignored, no notification
    host.toggle("god_mode"); // not attached: ignored, no notification
    host.trigger("teleport");
    assert_eq!(2, notified.load(Ordering::SeqCst));
    assert_eq!(CheatStatus::Waiting, host.entry("god_mode").unwrap().status);

    host.stop();
    host.stop(); // idempotent
}
