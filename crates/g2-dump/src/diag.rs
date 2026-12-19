//! Developer diagnostics for calibrating the Unreal finders against a new game build (port of `Diag.cs`).

use std::io::Write;

use anyhow::Result;
use g2_memory::{is_user_ptr, le, Memory, MemoryExt, ModuleImage};

use crate::fmt::hex_upper;

/// Prints loosely matching object-table candidates with what their first chunk holds.
pub fn objects(memory: &dyn Memory, image: &ModuleImage, out: &mut dyn Write) -> Result<()> {
    let d = &image.data;
    let mut shown = 0;
    for s in &image.sections {
        if !s.writable {
            continue;
        }
        let end = (s.rva + s.size).min(d.len()) as i64 - 0x20;
        let mut off = (s.rva + 7) & !7;
        while (off as i64) < end && shown < 40 {
            let at = off;
            off += 8;
            let objects = le::u64_at(d, at);
            let max = le::i32_at(d, at + 0x10);
            let num = le::i32_at(d, at + 0x14);
            let max_chunks = le::i32_at(d, at + 0x18);
            let num_chunks = le::i32_at(d, at + 0x1C);
            if !is_user_ptr(objects) || image.contains(objects) {
                continue;
            }
            if num < 1000 || num > max || max > 0x0400_0000 {
                continue;
            }
            if !(1..=4096).contains(&num_chunks) || max_chunks < num_chunks || max_chunks > 0x10000 {
                continue;
            }
            shown += 1;
            let chunk0 = memory.read_ptr(objects);
            writeln!(
                out,
                "rva 0x{at:X} [{}] objects=0x{objects:X} max={max} num={num} maxChunks={max_chunks} numChunks={num_chunks} chunk0=0x{chunk0:X}",
                s.name
            )?;
            let Some(items) = memory.read_bytes(chunk0, 0x60) else {
                writeln!(out, "   chunk0 unreadable")?;
                continue;
            };
            writeln!(out, "   items: {}", hex_upper(&items))?;
            let first = le::u64_at(&items, 0);
            if let Some(obj) = memory.read_bytes(first, 0x30) {
                writeln!(out, "   obj0:  {}", hex_upper(&obj))?;
            }
        }
    }
    writeln!(out, "{shown} candidate(s)")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use g2_memory::fake::FakeMemory;
    use g2_memory::ImageSection;

    #[test]
    fn lists_plausible_object_tables() {
        let mut data = vec![0u8; 0x200];
        // candidate at rva 0x108: Objects**, PreAllocated, Max, Num, MaxChunks, NumChunks
        let t = 0x108;
        data[t..t + 8].copy_from_slice(&0x2000_0000u64.to_le_bytes());
        data[t + 0x10..t + 0x14].copy_from_slice(&200_000i32.to_le_bytes());
        data[t + 0x14..t + 0x18].copy_from_slice(&150_000i32.to_le_bytes());
        data[t + 0x18..t + 0x1C].copy_from_slice(&4i32.to_le_bytes());
        data[t + 0x1C..t + 0x20].copy_from_slice(&3i32.to_le_bytes());
        let image = ModuleImage {
            base: 0x7FF0_0000_0000,
            data,
            sections: vec![ImageSection { name: ".data".into(), rva: 0x100, size: 0x100, executable: false, writable: true }],
        };
        let mem = FakeMemory::new();
        mem.map_bytes(0x2000_0000, 0x3000_0000u64.to_le_bytes().to_vec());
        let mut items = vec![0u8; 0x60];
        items[..8].copy_from_slice(&0x4000_0000u64.to_le_bytes());
        mem.map_bytes(0x3000_0000, items);
        mem.map(0x4000_0000, 0x30);

        let mut out = Vec::new();
        objects(&mem, &image, &mut out).unwrap();
        let s = String::from_utf8(out).unwrap();
        let lines: Vec<&str> = s.lines().collect();
        assert_eq!(
            lines[0],
            "rva 0x108 [.data] objects=0x20000000 max=200000 num=150000 maxChunks=4 numChunks=3 chunk0=0x30000000"
        );
        assert_eq!(lines[1], format!("   items: 0000004000000000{}", "0".repeat(0x58 * 2)));
        assert_eq!(lines[2], format!("   obj0:  {}", "0".repeat(0x60)));
        assert_eq!(lines[3], "1 candidate(s)");
        assert_eq!(lines.len(), 4);
    }
}
