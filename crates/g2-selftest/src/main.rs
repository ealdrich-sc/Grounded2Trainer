//! Self-test (port of `tools/G2.SelfTest`): runs every trainer option against the live game and reports what each
//! one changed in game memory, whether the change held, and whether it was put back when the option was switched
//! off.
//!
//! It watches the reflected properties of the player, its components, the controller, game state,
//! game-mode settings, world settings, global item data, a few creatures and analyzers. For each option:
//!   two "before" snapshots (differences = values the game changes on its own; ignored)
//!   -> option on (or APPLY) -> wait -> "during" snapshot -> option off -> wait -> "after" snapshot.
//! It proves the memory side only; whether the game honours a value still needs a look in game.
//!
//! Options whose effect is meant to persist (currencies, item count) are written back to their
//! original values by the test afterwards. Only that set is written back: restoring every changed value
//! (positions included) once left the player in the wrong place.

mod watcher;

use std::collections::HashSet;
use std::process::ExitCode;
use std::sync::Arc;
use std::thread::sleep;
use std::time::Duration;

use anyhow::Result;
use g2_cheats::{CheatHost, CheatKind, CheatStatus, HostOptions};
use g2_memory::{Memory, MemoryExt, ProcessMemory, SharedMemory};
use g2_unreal::UnrealEngine;

use crate::watcher::{diff, dotnet_fixed, Change, Watcher};

const USAGE: &str = "\
g2-selftest: switches each trainer option on and off against the running game and reports what changed
in game memory and whether it was restored. WRITES TO THE GAME. Report: dist\\selftest.txt

  g2-selftest [option ids...] [--allow-paused] [--hold <ms>]
  g2-selftest --teleport-trace

  option ids        test only these options (default: all)
  --allow-paused    run even though the game clock is not advancing (checks writes and restores only)
  --hold <ms>       how long each option stays on before the \"during\" snapshot (default 1800, analyzer 5000)
  --teleport-trace  follow the player's height after Teleport and Undo Teleport instead of testing options
  --help            show this text";

/// Options whose effect is meant to stick: the test writes the original values back afterwards.
/// Only these: everything else is put back by switching the option off.
const PERSISTENT: [&str; 4] = ["edit_raw_science", "edit_milk_molar", "edit_mega_milk_molar", "edit_item_amount"];

/// Options that top a value up; leaving it topped up after switching off is the intended result.
const REFILLS: [&str; 9] = [
    "infinite_health",
    "infinite_food",
    "infinite_water",
    "infinite_oxygen",
    "stable_body_temperature",
    "infinite_equipment_durability",
    "infinite_torch_duration",
    "infinite_analyzer_charges",
    "instant_item_cooldown",
];

/// Parsed command line.
#[derive(Debug, Default, PartialEq, Eq)]
struct Options {
    /// Option ids to test (empty = all).
    only: HashSet<String>,
    hold_ms: Option<u64>,
    allow_paused: bool,
    teleport_trace: bool,
    up: bool,
    help: bool,
}

/// Same rules as the C#: `--hold` takes the next argument; every other argument not starting with `--` (and not
/// the value after a `--hold`) is an option id; flags may appear anywhere.
fn parse_args(args: &[String]) -> Result<Options, String> {
    let has = |flag: &str| args.iter().any(|a| a == flag);
    let hold_ms = match args.iter().position(|a| a == "--hold") {
        None => None,
        Some(i) => {
            let v = args.get(i + 1).ok_or("--hold needs a number of milliseconds.")?;
            Some(v.parse::<u64>().map_err(|_| format!("--hold needs a number of milliseconds, not '{v}'."))?)
        }
    };
    let only = args
        .iter()
        .enumerate()
        .filter(|&(i, a)| !a.starts_with("--") && (i == 0 || args[i - 1] != "--hold"))
        .map(|(_, a)| a.clone())
        .collect();
    Ok(Options {
        only,
        hold_ms,
        allow_paused: has("--allow-paused"),
        teleport_trace: has("--teleport-trace"),
        up: has("--up"),
        help: has("--help"),
    })
}

/// How one tested option came out, before the persistent write-back.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Outcome {
    Error(String),
    NoChange,
    /// Meant to stick; the originals must be written back.
    Persistent,
    Action,
    Refill,
    Restored,
    NotRestored(usize),
}

/// The C# verdict chain, in its order. `on` / `after`: status and message while on and after switching off.
fn classify(
    id: &str,
    kind: CheatKind,
    (status_on, message_on): (CheatStatus, Option<&str>),
    (status_after, message_after): (CheatStatus, Option<&str>),
    changed: usize,
    not_restored: usize,
) -> Outcome {
    if status_on == CheatStatus::Error || status_after == CheatStatus::Error {
        Outcome::Error(message_on.or(message_after).unwrap_or("").to_string())
    } else if changed == 0 {
        Outcome::NoChange
    } else if PERSISTENT.contains(&id) {
        Outcome::Persistent
    } else if kind == CheatKind::Action {
        Outcome::Action
    } else if REFILLS.contains(&id) {
        Outcome::Refill
    } else if not_restored == 0 {
        Outcome::Restored
    } else {
        Outcome::NotRestored(not_restored)
    }
}

/// Values a persistent option changed that can be written back as plain bytes: real addresses (not bool bits or
/// container contents, which have address 0) of at most 64 bytes.
fn write_back_targets(changed: &[Change]) -> impl Iterator<Item = (u64, &[u8])> {
    changed
        .iter()
        .filter(|d| d.before.address != 0 && d.before.raw.len() <= 64)
        .map(|d| (d.before.address, d.before.raw.as_slice()))
}

/// Report line for one changed value: before -> during -> after, flagged when not restored.
fn change_line(d: &Change, after_text: Option<&str>, restored: bool) -> String {
    format!(
        "    {}: {} -> {} -> {}{}",
        d.key,
        d.before.text,
        d.after.text,
        after_text.unwrap_or("?"),
        if restored { "" } else { "  (not restored)" }
    )
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let opts = match parse_args(&args) {
        Ok(o) => o,
        Err(m) => {
            eprintln!("{m}");
            return ExitCode::from(1);
        }
    };
    if opts.help {
        println!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    if opts.teleport_trace && opts.up && !cfg!(feature = "all-cheats") {
        eprintln!("--up needs a build with the cheat implementations (the default features).");
        return ExitCode::from(1);
    }
    match run(&opts) {
        Ok(code) => ExitCode::from(code),
        Err(e) => {
            // Returning drops the cheat host, which switches every option off and restores its patches.
            eprintln!("{e}");
            ExitCode::from(1)
        }
    }
}

fn run(opts: &Options) -> Result<u8> {
    let report_path = std::path::absolute("dist/selftest.txt")?;

    let process = match ProcessMemory::attach(false, &[]) {
        Ok(Some(p)) => Arc::new(p),
        Ok(None) => {
            eprintln!("Grounded 2 is not running.");
            return Ok(1);
        }
        Err(e) => {
            eprintln!("{e}");
            return Ok(1);
        }
    };
    let image = Arc::new(process.capture_image());
    let ue = UnrealEngine::attach(process.clone() as SharedMemory, image)?;
    if ue.local_pawn()? == 0 {
        eprintln!("No player pawn: load into a save first.");
        return Ok(1);
    }

    let host = CheatHost::new(HostOptions::default());
    host.start();
    for _ in 0..300 {
        if host.is_attached() {
            break;
        }
        sleep(Duration::from_millis(100));
    }
    if !host.is_attached() {
        eprintln!("Trainer host could not attach: {}", host.status_text());
        return Ok(1);
    }

    if opts.teleport_trace {
        return teleport_trace(&ue, &host, opts.up);
    }

    let watcher = Watcher::new(&ue);
    println!("Watching {} objects. Measuring background changes...", watcher.roots()?.len());
    let mut noise: HashSet<String> = HashSet::new();
    let mut previous = watcher.snapshot()?;
    for _ in 0..4 {
        sleep(Duration::from_millis(700));
        let next = watcher.snapshot()?;
        noise.extend(diff(&previous, &next).into_iter().map(|d| d.key));
        previous = next;
    }
    println!("{} values watched, {} change on their own and are ignored.", previous.len(), noise.len());

    // The game must be ticking, or "the value held" proves nothing and nothing re-syncs after a write.
    let clock = || -> Result<f64> {
        let state = ue.read_object(ue.world()?, "World", "GameState")?;
        let calendar = ue.read_object(state, "SurvivalGameState", "CalendarComponent")?;
        ue.read::<f64>(calendar, "CalendarComponent", "CurrentTime")
    };
    let clock0 = clock()?;
    sleep(Duration::from_millis(1500));
    let paused = clock()? == clock0;
    if paused && !opts.allow_paused {
        eprintln!("The game clock is not advancing: the game is paused (menu open, or it pauses without focus).");
        eprintln!("Unpause it and run again, or pass --allow-paused to test writes and restores only.");
        return Ok(2);
    }

    let mut report = String::new();
    let (mut pass, mut no_change, mut bad) = (0, 0, 0);

    let definitions: Vec<_> = host.entries().iter().map(|e| e.definition).collect();
    for def in definitions {
        if !opts.only.is_empty() && !opts.only.contains(def.id) {
            continue;
        }
        let Some(entry) = host.entry(def.id) else { continue };
        let verdict;
        let mut lines: Vec<String> = Vec::new();

        if matches!(entry.status, CheatStatus::Unavailable | CheatStatus::Waiting) {
            verdict = format!("UNAVAILABLE: {}", entry.message.as_deref().unwrap_or(""));
            bad += 1;
        } else {
            let a = watcher.snapshot()?;
            sleep(Duration::from_millis(500));
            let b = watcher.snapshot()?;
            let mut local = noise.clone();
            local.extend(diff(&a, &b).into_iter().map(|d| d.key));

            if let Some(v) = def.default_value {
                host.set_value(def.id, v);
            }
            if def.kind == CheatKind::Toggle {
                host.set_enabled(def.id, Some(true));
            } else {
                host.trigger(def.id);
            }
            let hold = opts.hold_ms.unwrap_or(if def.id == "infinite_analyzer_charges" { 5000 } else { 1800 });
            sleep(Duration::from_millis(hold));
            let during = watcher.snapshot()?;
            let on = host.entry(def.id).unwrap_or(entry);

            if def.kind == CheatKind::Toggle {
                host.set_enabled(def.id, Some(false));
            }
            sleep(Duration::from_millis(1200));
            let after = watcher.snapshot()?;
            let off = host.entry(def.id).unwrap_or_else(|| on.clone());

            let changed: Vec<Change> = diff(&b, &during).into_iter().filter(|d| !local.contains(&d.key)).collect();
            let mut not_restored = 0;
            for d in &changed {
                let end = after.get(&d.key);
                let restored = end.is_some_and(|e| e.raw == d.before.raw);
                lines.push(change_line(d, end.map(|e| e.text.as_str()), restored));
                if !restored {
                    not_restored += 1;
                }
            }

            let outcome = classify(
                def.id,
                def.kind,
                (on.status, on.message.as_deref()),
                (off.status, off.message.as_deref()),
                changed.len(),
                not_restored,
            );
            verdict = match outcome {
                Outcome::Error(message) => {
                    bad += 1;
                    format!("ERROR: {message}")
                }
                Outcome::NoChange => {
                    no_change += 1;
                    "NO CHANGE SEEN (nothing to do in the current state, or its target is outside the watched set)"
                        .to_string()
                }
                Outcome::Persistent => {
                    // Meant to stick. Put the originals back so the save is left as it was found.
                    let undone = write_back_targets(&changed).filter(|&(at, raw)| process.try_write(at, raw)).count();
                    pass += 1;
                    format!("PASS (change stuck as intended; test wrote {undone} original value(s) back)")
                }
                Outcome::Action => {
                    pass += 1;
                    "PASS (action changed the game)".to_string()
                }
                Outcome::Refill => {
                    pass += 1;
                    "PASS (topped up; staying topped up after off is intended)".to_string()
                }
                Outcome::Restored => {
                    pass += 1;
                    "PASS (changed while on, restored when off)".to_string()
                }
                Outcome::NotRestored(n) => {
                    bad += 1;
                    format!("NOT RESTORED: {n} value(s) left changed after switching off")
                }
            };
        }

        let head = format!("{:<30} {verdict}", def.id);
        println!("{head}");
        for l in lines.iter().take(12) {
            println!("{l}");
        }
        if lines.len() > 12 {
            println!("    ... and {} more", lines.len() - 12);
        }
        // The C# StringBuilder.AppendLine wrote Windows line ends.
        report.push_str(&head);
        report.push_str("\r\n");
        for l in &lines {
            report.push_str(l);
            report.push_str("\r\n");
        }
    }

    let summary = format!(
        "{pass} passed, {no_change} showed no change, {bad} failed{}",
        if paused { " (game was PAUSED: writes and restores checked, holding against the game not checked)" } else { "" }
    );
    println!("{summary}");
    report.push_str(&summary);
    report.push_str("\r\n");
    if let Some(dir) = report_path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(&report_path, report)?;
    println!("Report: {}", report_path.display());
    Ok(0)
}

/// Follows the player's height for two seconds after Teleport and after Undo Teleport.
/// A +20 jump followed by a smooth fall back means the game's movement code accepted the new position.
fn teleport_trace(ue: &UnrealEngine, host: &CheatHost, up: bool) -> Result<u8> {
    let position = || -> Result<(f64, f64, f64)> {
        let capsule = ue.read_object(ue.local_pawn()?, "Character", "CapsuleComponent")?;
        let at = capsule.wrapping_add(ue.offset("SceneComponent", "RelativeLocation")?);
        let m = ue.memory();
        Ok((m.read::<f64>(at), m.read::<f64>(at + 8), m.read::<f64>(at + 16)))
    };
    let trace = |id: &str| -> Result<()> {
        let start = position()?;
        host.trigger(id);
        let mut zs: Vec<f64> = Vec::new();
        let mut max_drift: f64 = 0.0;
        for _ in 0..66 {
            let p = position()?;
            zs.push(p.2 - start.2);
            max_drift = max_drift.max((p.0 - start.0).abs().max((p.1 - start.1).abs()));
            sleep(Duration::from_millis(30));
        }
        let entry = host.entry(id);
        println!(
            "{id}: status {} {}",
            entry.as_ref().map_or(String::new(), |e| format!("{:?}", e.status)),
            entry.as_ref().and_then(|e| e.message.as_deref()).unwrap_or("")
        );
        println!("{}", trace_lines(&zs, max_drift));
        Ok(())
    };
    host.set_value("save_location", 1.0);
    host.set_value("teleport", 1.0);
    host.trigger("save_location");
    if up {
        // Move the saved slot 250 units straight up so the teleport is a real displacement.
        #[cfg(feature = "all-cheats")]
        g2_cheats::world::raise_saved_slot(1, 250.0)?;
        host.set_enabled("no_fall_damage", Some(true));
    }
    trace("teleport")?;
    sleep(Duration::from_millis(1500));
    trace("undo_teleport")?;
    host.set_enabled("no_fall_damage", Some(false));
    Ok(0)
}

/// The two summary lines of a teleport trace.
fn trace_lines(zs: &[f64], max_drift: f64) -> String {
    let z = |v: f64| dotnet_fixed(v, 15, 1);
    let peak = zs.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    format!(
        "  height above start, every 30 ms: {}\n  peak +{}, final {}, sideways drift {}",
        zs.iter().map(|&v| z(v)).collect::<Vec<_>>().join(" "),
        z(peak),
        z(*zs.last().unwrap_or(&0.0)),
        z(max_drift)
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::watcher::Sample;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn parses_ids_and_flags_like_csharp() {
        let o = parse_args(&args(&["god_mode", "--hold", "2500", "--allow-paused", "infinite_health"])).unwrap();
        assert_eq!(o.hold_ms, Some(2500));
        assert!(o.allow_paused && !o.teleport_trace && !o.up && !o.help);
        assert_eq!(o.only, ["god_mode", "infinite_health"].iter().map(|s| s.to_string()).collect());

        let o = parse_args(&args(&[])).unwrap();
        assert_eq!(o, Options::default());

        let o = parse_args(&args(&["--teleport-trace", "--up"])).unwrap();
        assert!(o.teleport_trace && o.up && o.only.is_empty());

        // "--hold" value is not an option id; a first argument is always a candidate id
        let o = parse_args(&args(&["--hold", "10"])).unwrap();
        assert!(o.only.is_empty());
        assert_eq!(o.hold_ms, Some(10));

        assert!(parse_args(&args(&["--help", "god_mode"])).unwrap().help);
    }

    #[test]
    fn hold_needs_a_number() {
        assert!(parse_args(&args(&["--hold"])).is_err());
        assert!(parse_args(&args(&["--hold", "abc"])).is_err());
        assert!(parse_args(&args(&["--hold", "-5"])).is_err());
    }

    #[test]
    fn only_currencies_and_item_count_are_written_back() {
        assert_eq!(PERSISTENT, ["edit_raw_science", "edit_milk_molar", "edit_mega_milk_molar", "edit_item_amount"]);
        let off = CheatStatus::Off;
        // Position-changing actions must not be "restored" by the test (that once left the player in the wrong place).
        for id in ["teleport", "undo_teleport", "save_location", "god_mode"] {
            let kind = if id == "god_mode" { CheatKind::Toggle } else { CheatKind::Action };
            assert_ne!(classify(id, kind, (off, None), (off, None), 3, 3), Outcome::Persistent, "{id}");
        }
        for id in PERSISTENT {
            assert_eq!(classify(id, CheatKind::Action, (off, None), (off, None), 1, 1), Outcome::Persistent);
        }
    }

    #[test]
    fn verdict_chain_order() {
        use CheatKind::*;
        use CheatStatus::*;
        // Error wins, with the message seen while on preferred
        assert_eq!(classify("x", Toggle, (Error, Some("on")), (Error, Some("off")), 1, 0), Outcome::Error("on".into()));
        assert_eq!(classify("x", Toggle, (On, None), (Error, Some("off")), 0, 0), Outcome::Error("off".into()));
        assert_eq!(classify("x", Toggle, (On, None), (Error, None), 0, 0), Outcome::Error(String::new()));
        // then no change, even for persistent options
        assert_eq!(classify("edit_item_amount", Action, (Off, None), (Off, None), 0, 0), Outcome::NoChange);
        assert_eq!(classify("teleport", Action, (Off, None), (Off, None), 2, 2), Outcome::Action);
        assert_eq!(classify("infinite_health", Toggle, (On, None), (Off, None), 2, 2), Outcome::Refill);
        assert_eq!(classify("god_mode", Toggle, (On, None), (Off, None), 2, 0), Outcome::Restored);
        assert_eq!(classify("god_mode", Toggle, (On, None), (Off, None), 2, 1), Outcome::NotRestored(1));
        assert_eq!(REFILLS.len(), 9);
    }

    #[test]
    fn write_back_skips_bits_contents_and_large_values() {
        let change = |key: &str, address: u64, len: usize| Change {
            key: key.into(),
            before: Sample::new(address, vec![1; len], "b"),
            after: Sample::new(address, vec![2; len], "a"),
        };
        let changed = vec![
            change("value", 0x1000, 4),
            change("bool", 0, 1),
            change("contents", 0, 0x400),
            change("big", 0x2000, 65),
            change("edge", 0x3000, 64),
        ];
        let targets: Vec<(u64, usize)> = write_back_targets(&changed).map(|(a, r)| (a, r.len())).collect();
        assert_eq!(targets, [(0x1000, 4), (0x3000, 64)]);
    }

    #[test]
    fn report_lines() {
        let d = Change {
            key: "Pawn.SurvivalCharacter.Health".into(),
            before: Sample::new(1, vec![1], "100"),
            after: Sample::new(1, vec![2], "50"),
        };
        assert_eq!(change_line(&d, Some("100"), true), "    Pawn.SurvivalCharacter.Health: 100 -> 50 -> 100");
        assert_eq!(change_line(&d, None, false), "    Pawn.SurvivalCharacter.Health: 100 -> 50 -> ?  (not restored)");
        assert_eq!(
            trace_lines(&[0.0, 20.04, 12.25], 0.5),
            "  height above start, every 30 ms: 0 20 12.3\n  peak +20, final 12.3, sideways drift 0.5"
        );
    }
}
