//! Read-only inspection commands used while researching cheats (port of `Probe.cs`).
//! Each command writes its text to `out`, so the logic can be tested against an in-memory image.

use std::io::{self, Write};

use anyhow::Result;
use g2_memory::{le, MemoryExt, ModuleImage, Pattern};
use g2_unreal::{PropertyInfo, UnrealEngine};
use iced_x86::{Decoder, DecoderOptions, Formatter, Instruction, IntelFormatter};

use crate::fmt::{f32_r, f64_r, hex4, hex_upper};

/// player: addresses of the local player chain.
pub fn player(ue: &UnrealEngine, out: &mut dyn Write) -> Result<()> {
    let mut line = |label: &str, a: u64| -> io::Result<()> {
        writeln!(out, "{label:<17}0x{a:X}  {}  {}", ue.class_name_of(a), ue.name_of(a))
    };
    // Each getter is evaluated just before its line, as the C# properties were: a missing property
    // stops the output at the line that needs it.
    line("GameEngine", ue.game_engine())?;
    line("GameInstance", ue.game_instance()?)?;
    line("World", ue.world()?)?;
    line("LocalPlayer", ue.local_player()?)?;
    line("PlayerController", ue.player_controller()?)?;
    line("LocalPawn", ue.local_pawn()?)?;
    Ok(())
}

/// instances &lt;Class&gt; [max]: live objects of the class or subclasses.
pub fn instances(ue: &UnrealEngine, class_name: &str, max: usize, out: &mut dyn Write) -> Result<()> {
    let found = ue.find_instances(class_name);
    writeln!(out, "{} instance(s) of {class_name}", found.len())?;
    for &a in found.iter().take(max) {
        writeln!(out, "0x{a:X}  {}  {}", ue.class_name_of(a), ue.path_of(a))?;
    }
    Ok(())
}

/// obj &lt;address&gt; [filter]: every reflected property of the object with its current value.
pub fn object(ue: &UnrealEngine, address: u64, filter: Option<&str>, out: &mut dyn Write) -> Result<()> {
    let Some(header) = ue.objects().read_header(address) else {
        writeln!(out, "unreadable")?;
        return Ok(());
    };
    writeln!(out, "0x{address:X}  {}  {}", ue.class_name_of(address), ue.path_of(address))?;
    let filter = filter.map(str::to_lowercase);
    let mut s = ue.get_struct(header.class);
    while let Some(st) = s {
        let props: Vec<_> = st
            .properties
            .iter()
            .filter(|p| filter.as_ref().is_none_or(|f| p.name.to_lowercase().contains(f.as_str())))
            .collect();
        if !props.is_empty() {
            writeln!(out, "-- {}", st.name)?;
            for p in props {
                writeln!(out, "{}", property_line(ue, address, p))?;
            }
        }
        s = ue.get_struct(st.super_struct);
    }
    Ok(())
}

/// struct &lt;address&gt; &lt;StructName&gt;: decode raw memory as the named struct (for struct/array elements).
pub fn struct_at(ue: &UnrealEngine, address: u64, struct_name: &str, out: &mut dyn Write) -> Result<()> {
    let mut s = ue.get_struct_by_name(struct_name);
    while let Some(st) = s {
        for p in &st.properties {
            writeln!(out, "{}", property_line(ue, address, p))?;
        }
        s = ue.get_struct(st.super_struct);
    }
    Ok(())
}

fn property_line(ue: &UnrealEngine, address: u64, p: &PropertyInfo) -> String {
    format!(
        "  +0x{} {} {}{} = {}",
        hex4(p.offset),
        p.type_text(),
        p.name,
        if p.is_save_game() { " [SaveGame]" } else { "" },
        value(ue, address.wrapping_add(p.offset as i64 as u64), p)
    )
}

fn value(ue: &UnrealEngine, at: u64, p: &PropertyInfo) -> String {
    let m = ue.memory();
    match p.type_name.as_str() {
        "FloatProperty" => f32_r(m.read::<f32>(at)),
        "DoubleProperty" => f64_r(m.read::<f64>(at)),
        "IntProperty" => m.read::<i32>(at).to_string(),
        "UInt32Property" => m.read::<u32>(at).to_string(),
        "Int64Property" => m.read::<i64>(at).to_string(),
        "UInt64Property" => m.read::<u64>(at).to_string(),
        "Int16Property" => m.read::<i16>(at).to_string(),
        "UInt16Property" => m.read::<u16>(at).to_string(),
        "Int8Property" => m.read::<i8>(at).to_string(),
        "ByteProperty" => m.read::<u8>(at).to_string(),
        "EnumProperty" => match p.element_size {
            1 => m.read::<u8>(at).to_string(),
            2 => m.read::<u16>(at).to_string(),
            _ => m.read::<i32>(at).to_string(),
        },
        "BoolProperty" => bool_text(m.read::<u8>(at) & p.bool_mask != 0).into(),
        "NameProperty" => ue.names().get_numbered(m.read::<i32>(at), m.read::<i32>(at + 4)),
        "StrProperty" => {
            let num = m.read::<i32>(at + 8);
            let raw = if num > 0 && num < 512 { m.read_bytes(m.read_ptr(at), num as usize * 2) } else { None };
            match raw {
                None => "\"\"".into(),
                Some(raw) => format!("\"{}\"", utf16_text(&raw).trim_end_matches('\0')),
            }
        }
        "ArrayProperty" => format!("[num={} max={} data=0x{:X}]", m.read::<i32>(at + 8), m.read::<i32>(at + 12), m.read_ptr(at)),
        "StructProperty" => {
            let n = p.element_size.clamp(0, 48) as usize;
            format!(
                "{{{}{}}}",
                hex_upper(&m.read_bytes(at, n).unwrap_or_default()),
                if p.element_size > 48 { "..." } else { "" }
            )
        }
        "ObjectProperty" | "ClassProperty" | "ObjectPtrProperty" => {
            let o = m.read_ptr(at);
            if o == 0 {
                "null".into()
            } else {
                format!("0x{o:X} ({} {})", ue.class_name_of(o), ue.name_of(o))
            }
        }
        _ => {
            let n = p.element_size.clamp(0, 16) as usize;
            format!("raw {}", hex_upper(&m.read_bytes(at, n).unwrap_or_default()))
        }
    }
}

/// `bool.ToString()`.
pub fn bool_text(b: bool) -> &'static str {
    if b {
        "True"
    } else {
        "False"
    }
}

/// `Encoding.Unicode.GetString`: UTF-16LE, invalid sequences replaced.
fn utf16_text(raw: &[u8]) -> String {
    let units: Vec<u16> = raw.as_chunks::<2>().0.iter().map(|&c| u16::from_le_bytes(c)).collect();
    String::from_utf16_lossy(&units)
}

/// disasm &lt;rva&gt; [count]: disassemble from the captured image.
pub fn disasm(image: &ModuleImage, rva: usize, count: usize, out: &mut dyn Write) -> Result<()> {
    let data = &image.data;
    if rva > data.len() {
        anyhow::bail!("RVA 0x{rva:X} is outside the module image (size 0x{:X}).", data.len());
    }
    let len = count.saturating_mul(15).min(data.len() - rva);
    let mut decoder = Decoder::with_ip(64, &data[rva..rva + len], rva as u64, DecoderOptions::NONE);
    // decoder IP = RVA: show RVAs, so branch targets are RVAs too
    let mut formatter = IntelFormatter::new();
    formatter.options_mut().set_rip_relative_addresses(false);
    let mut text = String::new();
    let mut ins = Instruction::default();
    let mut i = 0;
    while i < count && decoder.ip() < data.len() as u64 {
        decoder.decode_out(&mut ins);
        text.clear();
        formatter.format(&ins, &mut text);
        let start = ins.ip() as usize;
        let bytes = hex_upper(data.get(start..start + ins.len()).unwrap_or_default());
        writeln!(out, "{:08X}  {bytes:<30} {text}", ins.ip())?;
        i += 1;
    }
    Ok(())
}

/// xref &lt;rva&gt; [max]: code locations whose rel32 operand resolves to the target (calls, jumps, RIP-relative data).
pub fn xref(image: &ModuleImage, target_rva: i32, max: usize, out: &mut dyn Write) -> Result<()> {
    let d = &image.data;
    let mut shown = 0;
    for s in &image.sections {
        if !s.executable {
            continue;
        }
        let end = (s.rva + s.size).min(d.len()) as i64 - 4;
        let mut i = s.rva;
        while (i as i64) < end && shown < max {
            // rel32 followed directly by the next instruction (no trailing immediate); C# int arithmetic wraps
            if (i as i32).wrapping_add(4).wrapping_add(le::i32_at(d, i)) == target_rva {
                shown += 1;
                let from = i.saturating_sub(3);
                writeln!(out, "rel32 at {i:08X}  (preceding bytes {})", hex_upper(&d[from..from + i.min(3)]))?;
            }
            i += 1;
        }
    }
    writeln!(out, "{shown} reference(s){}", if shown >= max { " (limit reached)" } else { "" })?;
    Ok(())
}

/// scan "&lt;pattern&gt;" [max]: RVAs of pattern matches in executable sections.
pub fn scan(image: &ModuleImage, pattern: &str, max: usize, out: &mut dyn Write) -> Result<()> {
    let hits = image.scan(&Pattern::parse(pattern)?, true, max);
    for h in &hits {
        writeln!(out, "{:08X}", h - image.base)?;
    }
    writeln!(out, "{} match(es){}", hits.len(), if hits.len() >= max { " (limit reached)" } else { "" })?;
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A small PE image: headers in the first 0x1000 bytes, one executable section at 0x1000.
    pub(crate) fn tiny_image(code: &[u8]) -> ModuleImage {
        let mut d = vec![0u8; 0x2000];
        d[0] = b'M';
        d[1] = b'Z';
        let pe = 0x80usize;
        d[0x3C..0x40].copy_from_slice(&(pe as i32).to_le_bytes());
        d[pe..pe + 4].copy_from_slice(&0x4550u32.to_le_bytes());
        d[pe + 6..pe + 8].copy_from_slice(&1u16.to_le_bytes()); // one section
        d[pe + 20..pe + 22].copy_from_slice(&0xF0u16.to_le_bytes()); // optional header size
        let t = pe + 24 + 0xF0;
        d[t..t + 5].copy_from_slice(b".text");
        d[t + 8..t + 12].copy_from_slice(&0x1000i32.to_le_bytes()); // virtual size
        d[t + 12..t + 16].copy_from_slice(&0x1000i32.to_le_bytes()); // rva
        d[t + 36..t + 40].copy_from_slice(&0x6000_0020u32.to_le_bytes()); // code | execute | read
        d[0x1000..0x1000 + code.len()].copy_from_slice(code);
        ModuleImage::new(0x7FF0_0000_0000, d)
    }

    fn text(f: impl FnOnce(&mut dyn Write) -> Result<()>) -> String {
        let mut out = Vec::new();
        f(&mut out).unwrap();
        String::from_utf8(out).unwrap()
    }

    #[test]
    fn disasm_shows_rvas_and_iced_intel_syntax() {
        // mov rax,[rip+0x10]; call rel32 -> 0x1000+5+5+0x20; ret
        let code = [0x48, 0x8B, 0x05, 0x10, 0, 0, 0, 0xE8, 0x20, 0, 0, 0, 0xC3];
        let image = tiny_image(&code);
        let s = text(|o| disasm(&image, 0x1000, 3, o));
        let lines: Vec<&str> = s.lines().collect();
        assert_eq!(lines.len(), 3);
        assert_eq!(lines[0], format!("00001000  {:<30} mov rax,[1017h]", "488B0510000000"));
        assert_eq!(lines[1], format!("00001007  {:<30} call 000000000000102Ch", "E820000000"));
        assert_eq!(lines[2], format!("0000100C  {:<30} ret", "C3"));
    }

    #[test]
    fn disasm_rejects_rva_outside_image() {
        let image = tiny_image(&[0xC3]);
        assert!(disasm(&image, 0x9000, 1, &mut Vec::new()).is_err());
    }

    #[test]
    fn xref_finds_rel32_operands() {
        // call at 0x1010 to 0x3000 (beyond the zero-filled rest of the section, whose zero rel32s hit i + 4)
        let mut code = vec![0x90u8; 0x20];
        code[0x10] = 0xE8;
        code[0x11..0x15].copy_from_slice(&(0x3000i32 - 0x1015).to_le_bytes());
        let image = tiny_image(&code);
        let s = text(|o| xref(&image, 0x3000, 50, o));
        assert_eq!(s, "rel32 at 00001011  (preceding bytes 9090E8)\n1 reference(s)\n");
        let s = text(|o| xref(&image, 0x3000, 1, o));
        assert!(s.ends_with("1 reference(s) (limit reached)\n"));
    }

    #[test]
    fn scan_prints_rvas() {
        let image = tiny_image(&[0x90, 0x48, 0x8B, 0x05, 0x11, 0x22, 0x48, 0x8B, 0x05]);
        let s = text(|o| scan(&image, "48 8B ?? ??", 20, o));
        assert_eq!(s, "00001001\n00001006\n2 match(es)\n");
        let s = text(|o| scan(&image, "48 8B", 1, o));
        assert_eq!(s, "00001001\n1 match(es) (limit reached)\n");
        assert!(scan(&image, "zz", 1, &mut Vec::new()).is_err());
    }

    #[test]
    fn utf16_and_bool_text() {
        assert_eq!(utf16_text(&[b'h', 0, b'i', 0, 0, 0]).trim_end_matches('\0'), "hi");
        assert_eq!(bool_text(true), "True");
        assert_eq!(bool_text(false), "False");
    }

    /// Runs against the module image the C# tool wrote into dump\image.bin, when it is present.
    #[test]
    fn on_disk_image_if_present() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dump");
        let (Ok(info), Ok(data)) = (std::fs::read_to_string(root.join("image.txt")), std::fs::read(root.join("image.bin")))
        else {
            eprintln!("dump\\image.bin not present; skipped");
            return;
        };
        let base = info
            .split_whitespace()
            .find_map(|w| w.strip_prefix("base=0x"))
            .and_then(|h| u64::from_str_radix(h, 16).ok())
            .expect("base in image.txt");
        let image = ModuleImage::new(base, data);
        assert!(image.sections.iter().any(|s| s.name == ".text" && s.executable));
        let entry = image.sections.iter().find(|s| s.executable).unwrap().rva;
        let s = text(|o| disasm(&image, entry, 5, o));
        assert_eq!(s.lines().count(), 5);
        let s = text(|o| scan(&image, "48 8B 05 ?? ?? ?? ??", 3, o));
        assert!(s.ends_with("3 match(es) (limit reached)\n"), "{s}");
        // The first scan hit is a RIP-relative load; xref of its target must find that very operand.
        let first = usize::from_str_radix(s.lines().next().unwrap(), 16).unwrap();
        let target = (first as i32) + 7 + le::i32_at(&image.data, first + 3);
        let s = text(|o| xref(&image, target, 1000, o));
        assert!(s.contains(&format!("rel32 at {:08X}", first + 3)), "{s}");
    }
}
