//! `dump [dir]`: full reflection dump + module image (the tail of the C# `Program.cs`).

use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::Path;
use std::time::Instant;

use anyhow::Result;
use g2_memory::{ModuleImage, ProcessMemory};
use g2_unreal::{PropertyInfo, UnrealEngine};

use crate::fmt::hex4;

/// The C# wrote these files with `StreamWriter.WriteLine`, i.e. Windows line ends.
const NL: &str = "\r\n";

/// Writes image.bin, image.txt, classes.txt, enums.txt and objects.txt into `out_dir` and prints a summary.
pub fn dump(
    process: &ProcessMemory,
    image: &ModuleImage,
    ue: &UnrealEngine,
    out_dir: &Path,
    started: Instant,
    out: &mut dyn Write,
) -> Result<()> {
    std::fs::create_dir_all(out_dir)?;
    writeln!(
        out,
        "Attached to {} (pid {}), base 0x{:X}, size 0x{:X}",
        process.process_name(),
        process.process_id(),
        process.base_address(),
        process.module_size()
    )?;
    std::fs::write(out_dir.join("image.bin"), &image.data)?;
    std::fs::write(out_dir.join("image.txt"), image_info(image))?;

    let names = ue.names().address();
    let objs = ue.objects().address();
    writeln!(out, "FNamePool      0x{names:X} (rva 0x{:X})", names.wrapping_sub(image.base))?;
    writeln!(
        out,
        "ObjObjects     0x{objs:X} (rva 0x{:X}), item size 0x{:X}, {} objects",
        objs.wrapping_sub(image.base),
        ue.objects().item_size(),
        ue.snapshot().len()
    )?;
    writeln!(out, "Layout         {}", ue.layout())?;

    // classes.txt: every class/struct with its own properties and functions.
    let mut struct_count = 0;
    {
        let mut w = BufWriter::new(File::create(out_dir.join("classes.txt"))?);
        let mut enums = BufWriter::new(File::create(out_dir.join("enums.txt"))?);
        let mut objects = BufWriter::new(File::create(out_dir.join("objects.txt"))?);
        write!(w, "# {}  {}{NL}", process.process_name(), ue.layout())?;
        write!(w, "# <Kind> <path> : <Super>  size  |  +offset[:boolmask] Type Name  |  fn rva=<native exec rva> Name(params){NL}")?;
        for h in ue.snapshot().iter() {
            let kind = ue.name_of(h.class);
            let path = ue.path_of(h.address);
            write!(objects, "{}\t0x{:X}\t{kind}\t{path}{NL}", h.index, h.address)?;

            if kind.ends_with("Enum") {
                write!(enums, "Enum {path}{NL}")?;
                for (name, value) in ue.get_enum_names(h.address) {
                    write!(enums, "  {value:>4} {name}{NL}")?;
                }
                continue;
            }
            if !(kind.ends_with("Class") || kind.ends_with("Struct")) {
                continue;
            }
            let Some(info) = ue.get_struct(h.address) else { continue };
            struct_count += 1;

            let sup = if info.super_struct != 0 { ue.name_of(info.super_struct) } else { "-".to_string() };
            write!(w, "{NL}")?;
            write!(w, "{kind} {path} : {sup}  size=0x{:X}{NL}", info.size as u32)?;
            for p in &info.properties {
                write!(w, "  {}{NL}", format_property(p))?;
            }
            for f in ue.get_functions(h.address) {
                let rva = if image.contains(f.native) { format!("0x{:X}", f.native - image.base) } else { "?".to_string() };
                let params: Vec<String> = f.params.iter().map(|p| format!("{} {}", p.type_text(), p.name)).collect();
                write!(w, "  fn rva={rva} {}({}){NL}", f.name, params.join(", "))?;
            }
        }
        w.flush()?;
        enums.flush()?;
        objects.flush()?;
    }
    writeln!(
        out,
        "Wrote {struct_count} classes/structs to {} ({} ms)",
        out_dir.display(),
        started.elapsed().as_millis()
    )?;
    Ok(())
}

/// image.txt: base, size and the section table (`\n` line ends, as the C# StringBuilder wrote them).
pub fn image_info(image: &ModuleImage) -> String {
    let mut s = format!("base=0x{:X} size=0x{:X}\n", image.base, image.data.len());
    for sec in &image.sections {
        s.push_str(&format!(
            "{:<10} rva=0x{:08X} size=0x{:08X} {}{}\n",
            sec.name,
            sec.rva,
            sec.size,
            if sec.executable { "X" } else { "-" },
            if sec.writable { "W" } else { "-" }
        ));
    }
    s
}

/// One property line of classes.txt: `+0x0028[:mask] Type<Detail> Name[dim]`.
pub fn format_property(p: &PropertyInfo) -> String {
    let at = if p.type_name == "BoolProperty" && p.bool_mask != 0xFF {
        format!("+0x{}:{:02X}", hex4(p.offset), p.bool_mask)
    } else {
        format!("+0x{}", hex4(p.offset))
    };
    let dim = if p.array_dim > 1 { format!("[{}]", p.array_dim) } else { String::new() };
    format!("{at} {} {}{dim}", p.type_text(), p.name)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn prop(type_name: &str, detail: Option<&str>, offset: i32, mask: u8, dim: i32) -> PropertyInfo {
        PropertyInfo {
            name: "Value".into(),
            type_name: type_name.into(),
            offset,
            element_size: 4,
            array_dim: dim,
            detail: detail.map(Into::into),
            bool_mask: mask,
            flags: 0,
        }
    }

    #[test]
    fn property_lines_match_classes_txt() {
        assert_eq!(format_property(&prop("IntProperty", None, 0x28, 0, 1)), "+0x0028 IntProperty Value");
        assert_eq!(
            format_property(&prop("ObjectProperty", Some("EdGraphNode"), 0x30, 0, 1)),
            "+0x0030 ObjectProperty<EdGraphNode> Value"
        );
        assert_eq!(format_property(&prop("BoolProperty", None, 0x1A0, 0x04, 1)), "+0x01A0:04 BoolProperty Value");
        assert_eq!(format_property(&prop("BoolProperty", None, 0x1A0, 0xFF, 1)), "+0x01A0 BoolProperty Value");
        assert_eq!(format_property(&prop("FloatProperty", None, 0x10, 0, 3)), "+0x0010 FloatProperty Value[3]");
        assert_eq!(format_property(&prop("IntProperty", None, 0x12345, 0, 1)), "+0x12345 IntProperty Value");
    }

    #[test]
    fn image_info_matches_csharp() {
        let image = crate::probe::tests::tiny_image(&[0xC3]);
        assert_eq!(
            image_info(&image),
            "base=0x7FF000000000 size=0x2000\n.text      rva=0x00001000 size=0x00001000 X-\n"
        );
    }
}
