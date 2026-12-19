//! Research tool for the running game (port of `tools/G2.Dump`). Read-only: the process is opened without write
//! access.
//!
//!   g2-dump dump [dir]                 full reflection dump + module image into dir (default ./dump)
//!   g2-dump player                     local player chain addresses
//!   g2-dump instances <Class> [max]    live objects of a class (or subclasses)
//!   g2-dump obj <address> [filter]     an object's reflected properties with current values
//!   g2-dump struct <address> <Struct>  decode raw memory as a named struct
//!   g2-dump hex <address> <length>     raw bytes (address and length in hex)
//!   g2-dump disasm <rva> [count]       disassemble game code (live)
//!   g2-dump xref <rva> [max]           code references to an RVA
//!   g2-dump scan "<pattern>" [max]     byte-pattern matches in code, e.g. "48 8B ?? 05"
//!   g2-dump init-check                 initialize every cheat read-only and list which are available
//!   g2-dump diag-objects               object-table finder diagnostics

mod diag;
mod dump;
mod fmt;
mod probe;

use std::io::{self, Write};
use std::process::ExitCode;
use std::sync::Arc;
use std::time::{Duration, Instant};

use g2_cheats::{CheatHost, CheatStatus, HostOptions};
use g2_memory::{MemoryExt, ProcessMemory, SharedMemory};
use g2_unreal::UnrealEngine;

use crate::fmt::{hex_upper, parse_count, parse_hex};

const USAGE: &str = "\
g2-dump: read-only research tool for Grounded 2 (the game is opened without write access)

  g2-dump dump [dir]                 full reflection dump + module image into dir (default ./dump)
  g2-dump player                     local player chain addresses
  g2-dump instances <Class> [max]    live objects of a class (or subclasses)
  g2-dump obj <address> [filter]     an object's reflected properties with current values
  g2-dump struct <address> <Struct>  decode raw memory as a named struct
  g2-dump hex <address> <length>     raw bytes (address and length in hex)
  g2-dump disasm <rva> [count]       disassemble game code (live)
  g2-dump xref <rva> [max]           code references to an RVA
  g2-dump scan \"<pattern>\" [max]     byte-pattern matches in code, e.g. \"48 8B ?? 05\"
  g2-dump init-check                 initialize every cheat read-only and list which are available
  g2-dump diag-objects               object-table finder diagnostics";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    ExitCode::from(run(&args))
}

/// Argument `i`, or `fallback` when absent.
fn arg<'a>(args: &'a [String], i: usize, fallback: &'a str) -> &'a str {
    args.get(i).map_or(fallback, String::as_str)
}

/// Prints an argument error the way the tool reports problems (stderr) and yields exit code 6.
fn bad_argument(message: String) -> u8 {
    eprintln!("{message}");
    6
}

macro_rules! parse_or_exit {
    ($e:expr) => {
        match $e {
            Ok(v) => v,
            Err(m) => return bad_argument(m),
        }
    };
}

fn run(args: &[String]) -> u8 {
    let command = arg(args, 0, "dump");
    if matches!(command, "--help" | "-h" | "help") {
        println!("{USAGE}");
        return 0;
    }

    if command == "init-check" {
        return init_check();
    }

    let process = match ProcessMemory::attach(true, &[]) {
        Ok(Some(p)) => Arc::new(p),
        Ok(None) => {
            eprintln!("Grounded 2 is not running. Start the game and load a save first.");
            return 1;
        }
        Err(e) => {
            eprintln!("{e}");
            return 1;
        }
    };
    let stdout = io::stdout();
    let mut out = stdout.lock();

    if command == "hex" {
        let at = parse_or_exit!(parse_hex(arg(args, 1, "")));
        let len = parse_or_exit!(parse_hex(arg(args, 2, "40")));
        let Some(bytes) = usize::try_from(len).ok().and_then(|n| process.read_bytes(at, n)) else {
            eprintln!("unreadable");
            return 4;
        };
        for (i, row) in bytes.chunks(16).enumerate() {
            let _ = writeln!(out, "{:X}  {}", at.wrapping_add(i as u64 * 16), hex_upper(row));
        }
        return 0;
    }

    let started = Instant::now();
    let image = Arc::new(process.capture_image());

    let research = match command {
        "disasm" => {
            let rva = parse_or_exit!(parse_hex(arg(args, 1, "")));
            let count = parse_or_exit!(parse_count(arg(args, 2, "40")));
            Some(probe::disasm(&image, rva as usize, count, &mut out))
        }
        "xref" => {
            let rva = parse_or_exit!(parse_hex(arg(args, 1, "")));
            let max = parse_or_exit!(parse_count(arg(args, 2, "50")));
            // (int) cast as in C#
            Some(probe::xref(&image, rva as i32, max, &mut out))
        }
        "scan" => {
            let max = parse_or_exit!(parse_count(arg(args, 2, "20")));
            Some(probe::scan(&image, arg(args, 1, ""), max, &mut out))
        }
        "diag-objects" => Some(diag::objects(process.as_ref(), &image, &mut out)),
        _ => None,
    };
    if let Some(result) = research {
        return match result {
            Ok(()) => 0,
            Err(e) => bad_argument(e.to_string()),
        };
    }

    let ue = match UnrealEngine::attach(process.clone() as SharedMemory, image.clone()) {
        Ok(ue) => ue,
        Err(e) => {
            eprintln!("Unreal attach failed: {e}");
            return 2;
        }
    };

    // Missing classes/properties (C# KeyNotFoundException) exit with 3.
    let result = match command {
        "player" => probe::player(&ue, &mut out),
        "instances" => {
            let max = parse_or_exit!(parse_count(arg(args, 2, "40")));
            probe::instances(&ue, arg(args, 1, ""), max, &mut out)
        }
        "obj" => {
            let at = parse_or_exit!(parse_hex(arg(args, 1, "")));
            probe::object(&ue, at, args.get(2).map(String::as_str), &mut out)
        }
        "struct" => {
            let at = parse_or_exit!(parse_hex(arg(args, 1, "")));
            probe::struct_at(&ue, at, arg(args, 2, ""), &mut out)
        }
        "dump" => {
            let out_dir = match std::path::absolute(arg(args, 1, "dump")) {
                Ok(p) => p,
                Err(e) => return bad_argument(e.to_string()),
            };
            dump::dump(&process, &image, &ue, &out_dir, started, &mut out).and_then(|()| {
                probe::player(&ue, &mut out)?;
                if ue.local_pawn()? == 0 {
                    writeln!(out, "No pawn: load into a save, then run again.")?;
                }
                Ok(())
            })
        }
        _ => {
            eprintln!("Unknown command '{command}'. Run g2-dump --help for the list.");
            return 5;
        }
    };
    match result {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("{e}");
            3
        }
    }
}

/// init-check: a read-only host initializes every registered cheat (without enabling any) and lists which are
/// available and why not.
fn init_check() -> u8 {
    let host = CheatHost::new(HostOptions { read_only: true, ..Default::default() });
    host.start();
    for _ in 0..300 {
        if host.is_attached() {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    println!("{}", host.status_text());
    let entries = host.entries();
    for e in &entries {
        println!("{:<12} {:<32} {}", format!("{:?}", e.status), e.definition.id, e.message.as_deref().unwrap_or(""));
    }
    let available = entries.iter().filter(|e| e.status == CheatStatus::Off).count();
    println!("{available} of {} available", entries.len());
    if host.is_attached() {
        0
    } else {
        1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arg_falls_back() {
        let args: Vec<String> = vec!["hex".into(), "1000".into()];
        assert_eq!(arg(&args, 0, "dump"), "hex");
        assert_eq!(arg(&args, 1, ""), "1000");
        assert_eq!(arg(&args, 2, "40"), "40");
        assert_eq!(arg(&[], 0, "dump"), "dump");
    }

    #[test]
    fn help_needs_no_game() {
        assert_eq!(run(&["--help".to_string()]), 0);
    }
}
