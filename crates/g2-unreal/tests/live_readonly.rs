//! Manual check against the running game. Opens the process READ-ONLY (no write/operation rights), calibrates
//! and prints the local player chain. Run with:
//!     cargo test -p g2-unreal --test live_readonly -- --ignored --nocapture

use std::sync::Arc;

use g2_memory::{ProcessMemory, SharedMemory};
use g2_unreal::UnrealEngine;

#[test]
#[ignore = "needs Grounded 2 running; attaches read-only"]
fn live_local_player_chain() {
    let Some(process) = ProcessMemory::attach(true, &[]).expect("open process") else {
        println!("Grounded 2 is not running; nothing checked.");
        return;
    };
    assert!(!process.can_write());
    let process = Arc::new(process);
    println!("{} pid {} base {:#x} size {:#x}", process.process_name(), process.process_id(), process.base_address(), process.module_size());
    let image = Arc::new(process.capture_image());
    let started = std::time::Instant::now();
    let ue = UnrealEngine::attach(process.clone() as SharedMemory, image).expect("attach");
    println!("attached in {:?}: {} objects, names at {:#x}, objects at {:#x} (item {:#x}, +{})",
        started.elapsed(), ue.snapshot().len(), ue.names().address(), ue.objects().address(),
        ue.objects().item_size(), ue.objects().item_object_offset());
    println!("layout: {}", ue.layout());
    let ge = ue.game_engine();
    println!("GameEngine       {ge:#x} {}", ue.path_of(ge));
    for (label, value) in [
        ("GameInstance", ue.game_instance()),
        ("World", ue.world()),
        ("LocalPlayer", ue.local_player()),
        ("PlayerController", ue.player_controller()),
        ("LocalPawn", ue.local_pawn()),
    ] {
        match value {
            Ok(a) => println!("{label:<16} {a:#x} {} ({})", ue.name_of(a), ue.class_name_of(a)),
            Err(e) => println!("{label:<16} error: {e}"),
        }
    }
}
