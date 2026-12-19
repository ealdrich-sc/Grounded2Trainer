//! Snapshots of the reflected properties of the watched objects, and the diff between two snapshots
//! (port of the `Sample` record and `Watcher` class of `tools/G2.SelfTest/Program.cs`).

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use anyhow::Result;
use g2_memory::{le, MemoryExt};
use g2_unreal::{PropertyInfo, UnrealEngine};

/// One watched value: where it lives, its bytes, and a readable rendering.
/// `address` is 0 for values that cannot be written back as plain bytes (bool bits, container contents).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sample {
    pub address: u64,
    pub raw: Vec<u8>,
    pub text: String,
}

impl Sample {
    pub fn new(address: u64, raw: Vec<u8>, text: impl Into<String>) -> Self {
        Sample { address, raw, text: text.into() }
    }
}

/// Key -> sample, iterated in insertion order (as the C# `Dictionary` was; re-setting a key keeps its place).
#[derive(Debug, Clone, Default)]
pub struct Snapshot {
    entries: Vec<(String, Sample)>,
    index: HashMap<String, usize>,
}

impl Snapshot {
    pub fn insert(&mut self, key: String, sample: Sample) {
        match self.index.get(&key) {
            Some(&i) => self.entries[i].1 = sample,
            None => {
                self.index.insert(key.clone(), self.entries.len());
                self.entries.push((key, sample));
            }
        }
    }

    pub fn get(&self, key: &str) -> Option<&Sample> {
        self.index.get(key).map(|&i| &self.entries[i].1)
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn iter(&self) -> impl Iterator<Item = (&str, &Sample)> {
        self.entries.iter().map(|(k, s)| (k.as_str(), s))
    }
}

/// One value that differs between two snapshots.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    pub key: String,
    pub before: Sample,
    pub after: Sample,
}

/// Values present in both snapshots whose bytes differ, in the order of `x`.
pub fn diff(x: &Snapshot, y: &Snapshot) -> Vec<Change> {
    let mut list = Vec::new();
    for (key, before) in x.iter() {
        if let Some(after) = y.get(key) {
            if after.raw != before.raw {
                list.push(Change { key: key.to_string(), before: before.clone(), after: after.clone() });
            }
        }
    }
    list
}

const MAX_OBJECTS: usize = 500;

/// Objects to watch, labelled by how they were reached.
struct Roots<'a> {
    ue: &'a UnrealEngine,
    roots: Vec<(String, u64)>,
    seen: HashSet<u64>,
}

impl Roots<'_> {
    fn add(&mut self, label: String, address: u64) {
        // Same short-circuit order as the C#: an address is marked seen before its header is checked.
        if address != 0
            && self.roots.len() < MAX_OBJECTS
            && self.seen.insert(address)
            && self.ue.objects().read_header(address).is_some()
        {
            self.roots.push((label, address));
        }
    }

    fn add_with_components(&mut self, label: &str, address: u64, follow_arrays: bool) {
        if address == 0 {
            return;
        }
        let ue = self.ue;
        self.add(label.to_string(), address);
        for p in all_properties(ue, address) {
            if p.type_name != "ObjectProperty" {
                continue;
            }
            let target = ue.memory().read_ptr(address.wrapping_add(p.offset as i64 as u64));
            if !ue.is_a(target, "ActorComponent") {
                continue;
            }
            self.add(format!("{label}.{}", p.name), target);
            for cp in all_properties(ue, target) {
                let at = target.wrapping_add(cp.offset as i64 as u64);
                if cp.type_name == "ObjectProperty" && ue.class_name_of(ue.memory().read_ptr(at)).contains("Settings") {
                    self.add(format!("{label}.{}.{}", p.name, cp.name), ue.memory().read_ptr(at));
                }
                if follow_arrays
                    && cp.type_name == "ArrayProperty"
                    && cp.detail.as_deref().is_some_and(|d| d.starts_with("ObjectProperty"))
                {
                    let mut i = 0;
                    for element in ue.read_object_array(at, 80) {
                        if ue.is_a(element, "Item") {
                            self.add(format!("{label}.{}.{}[{i}]", p.name, cp.name), element);
                            i += 1;
                        }
                    }
                }
            }
        }
    }
}

/// Every reflected property of the object, own class first, then its parents.
fn all_properties(ue: &UnrealEngine, obj: u64) -> Vec<Arc<PropertyInfo>> {
    let mut list = Vec::new();
    let Some(h) = ue.objects().read_header(obj) else { return list };
    let mut s = ue.get_struct(h.class);
    while let Some(st) = s {
        list.extend(st.properties.iter().cloned());
        s = ue.get_struct(st.super_struct);
    }
    list
}

/// Watches the reflected properties of the player, its components, the controller, game state, world settings,
/// global item data, a few creatures and analyzers.
pub struct Watcher<'a> {
    ue: &'a UnrealEngine,
}

impl<'a> Watcher<'a> {
    pub fn new(ue: &'a UnrealEngine) -> Self {
        Watcher { ue }
    }

    /// Objects to watch, labelled by how they were reached. Re-resolved on every snapshot.
    pub fn roots(&self) -> Result<Vec<(String, u64)>> {
        let ue = self.ue;
        let mut r = Roots { ue, roots: Vec::new(), seen: HashSet::new() };

        let pawn = ue.local_pawn()?;
        let controller = ue.player_controller()?;
        let world = ue.world()?;
        r.add_with_components("Pawn", pawn, true);
        r.add_with_components("Controller", controller, false);
        if ue.find_property("Controller", "PlayerState").is_some() {
            r.add("PlayerState".into(), ue.read_object(controller, "Controller", "PlayerState")?);
        }
        r.add_with_components("GameState", ue.read_object(world, "World", "GameState")?, false);
        let level = ue.read_object(world, "World", "PersistentLevel")?;
        if ue.find_property("Level", "WorldSettings").is_some() {
            r.add("WorldSettings".into(), ue.read_object(level, "Level", "WorldSettings")?);
        }

        for (n, o) in ue.find_instances("GlobalItemData").into_iter().take(2).enumerate() {
            r.add(format!("GlobalItemData{n}"), o);
        }
        let analyzers = ue.find_instances("ResourceAnalyzerBuilding");
        for (n, o) in analyzers.into_iter().filter(|&o| ue.is_a(o, "ResourceAnalyzerBuilding")).take(3).enumerate() {
            r.add(format!("Analyzer{n}"), o);
        }
        let creatures = ue.find_instances("SurvivalCharacter");
        let creatures = creatures
            .into_iter()
            .filter(|&o| o != pawn && ue.is_a(o, "SurvivalCharacter") && !ue.is_a(o, "SurvivalPlayerCharacter"));
        for (n, o) in creatures.take(4).enumerate() {
            r.add(format!("Creature{n}"), o);
        }
        Ok(r.roots)
    }

    pub fn snapshot(&self) -> Result<Snapshot> {
        let ue = self.ue;
        let m = ue.memory();
        let mut result = Snapshot::default();
        for (label, address) in self.roots()? {
            let Some(h) = ue.objects().read_header(address) else { continue };
            let Some(top) = ue.get_struct(h.class) else { continue };
            if top.size <= 0 || top.size > 0x20000 {
                continue;
            }
            let Some(bytes) = m.read_bytes(address, top.size as usize) else { continue };

            let mut s = Some(top);
            while let Some(st) = s {
                for p in &st.properties {
                    sample_property(&mut result, ue, &label, &st.name, p, address, &bytes);
                }
                s = ue.get_struct(st.super_struct);
            }
        }
        Ok(result)
    }
}

/// Adds the property's sample (and, for containers, a hash of the start of their buffer) to the snapshot.
fn sample_property(
    result: &mut Snapshot,
    ue: &UnrealEngine,
    label: &str,
    struct_name: &str,
    p: &PropertyInfo,
    address: u64,
    bytes: &[u8],
) {
    if p.type_name.contains("Delegate") {
        return;
    }
    let is_bool = p.type_name == "BoolProperty";
    let size: i64 = if is_bool { 1 } else { p.element_size.max(0) as i64 * p.array_dim.max(1) as i64 };
    if size == 0 || p.offset < 0 || p.offset as i64 + size > bytes.len() as i64 {
        return;
    }
    let off = p.offset as usize;
    let mut raw = bytes[off..off + size as usize].to_vec();
    if is_bool {
        raw[0] &= p.bool_mask;
    }
    let at = address + off as u64;
    let key = format!("{label}.{struct_name}.{}", p.name);

    if (p.type_name == "MapProperty" || p.type_name == "ArrayProperty") && size >= 16 {
        // Also watch the container's contents (the first part of its buffer), not just its header.
        let num = le::i32_at(&raw, 8);
        let data = le::u64_at(&raw, 0);
        if num > 0 && num < 100000 {
            let m = ue.memory();
            if let Some(content) = m.read_bytes(data, 0x400).or_else(|| m.read_bytes(data, 0x80)) {
                let text = format!("#{:08X}", hash(&content));
                result.insert(format!("{key}(contents)"), Sample::new(0, content, text));
            }
        }
    }
    let text = render(p, &raw);
    result.insert(key, Sample::new(if is_bool { 0 } else { at }, raw, text));
}

/// FNV-1a.
pub fn hash(data: &[u8]) -> u32 {
    let mut h: u32 = 2166136261;
    for &b in data {
        h = (h ^ b as u32).wrapping_mul(16777619);
    }
    h
}

/// Readable rendering of a sampled value.
pub fn render(p: &PropertyInfo, raw: &[u8]) -> String {
    match p.type_name.as_str() {
        "FloatProperty" if raw.len() == 4 => dotnet_fixed(f32::from_le_bytes(raw.try_into().unwrap()) as f64, 7, 3),
        "DoubleProperty" if raw.len() == 8 => dotnet_fixed(f64::from_le_bytes(raw.try_into().unwrap()), 15, 3),
        "IntProperty" if raw.len() == 4 => i32::from_le_bytes(raw.try_into().unwrap()).to_string(),
        "BoolProperty" => bool_text(raw[0] != 0).to_string(),
        "ByteProperty" | "EnumProperty" if raw.len() == 1 => raw[0].to_string(),
        "StructProperty" if raw.len() == 24 => {
            let d = |i: usize| dotnet_fixed(f64::from_le_bytes(raw[i..i + 8].try_into().unwrap()), 15, 1);
            format!("({}, {}, {})", d(0), d(8), d(16))
        }
        _ if raw.len() <= 16 => raw.iter().map(|b| format!("{b:02X}")).collect(),
        _ => format!("#{:08X}", hash(raw)),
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

/// .NET custom numeric format `"0.#"` / `"0.###"` (`decimals` = number of `#`), as .NET Core 3.0+ formats it:
/// the value is first taken to `significant` digits (15 for double, 7 for float), then rounded half away from
/// zero; trailing fractional zeros are dropped; negative values that round to zero keep their sign ("-0").
pub fn dotnet_fixed(v: f64, significant: usize, decimals: usize) -> String {
    if v.is_nan() {
        return "NaN".into();
    }
    let sign = if v.is_sign_negative() { "-" } else { "" };
    if v.is_infinite() {
        return format!("{sign}\u{221E}");
    }
    let sci = format!("{:.*e}", significant.saturating_sub(1), v.abs());
    let (mantissa, exp) = sci.split_once('e').unwrap_or((&sci, "0"));
    let exp: i64 = exp.parse().unwrap_or(0);
    let mut digits: Vec<u8> = mantissa.bytes().filter(u8::is_ascii_digit).map(|b| b - b'0').collect();
    let mut point = exp + 1; // digits before the decimal point
    if digits.iter().all(|&d| d == 0) {
        return format!("{sign}0");
    }
    let keep = point + decimals as i64;
    if keep < 0 {
        return format!("{sign}0");
    }
    let keep = keep as usize;
    if keep < digits.len() {
        let round_up = digits[keep] >= 5;
        digits.truncate(keep);
        if round_up {
            let mut i = digits.len();
            loop {
                if i == 0 {
                    digits.insert(0, 1);
                    point += 1;
                    break;
                }
                i -= 1;
                if digits[i] == 9 {
                    digits[i] = 0;
                } else {
                    digits[i] += 1;
                    break;
                }
            }
        }
    }
    let digit_at = |i: i64| -> u8 {
        if i >= 0 && (i as usize) < digits.len() {
            digits[i as usize]
        } else {
            0
        }
    };
    let mut int_part = String::new();
    for i in 0..point.max(0) {
        int_part.push((b'0' + digit_at(i)) as char);
    }
    let int_part = int_part.trim_start_matches('0');
    let int_part = if int_part.is_empty() { "0" } else { int_part };
    let mut frac = String::new();
    for k in 0..decimals as i64 {
        frac.push((b'0' + digit_at(point + k)) as char);
    }
    let frac = frac.trim_end_matches('0');
    if frac.is_empty() {
        format!("{sign}{int_part}")
    } else {
        format!("{sign}{int_part}.{frac}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(raw: &[u8], text: &str) -> Sample {
        Sample::new(0x1000, raw.to_vec(), text)
    }

    fn prop(type_name: &str) -> PropertyInfo {
        PropertyInfo {
            name: "P".into(),
            type_name: type_name.into(),
            offset: 0,
            element_size: 4,
            array_dim: 1,
            detail: None,
            bool_mask: 0xFF,
            flags: 0,
        }
    }

    #[test]
    fn snapshot_keeps_insertion_order_and_overwrites_in_place() {
        let mut snap = Snapshot::default();
        snap.insert("b".into(), s(&[1], "1"));
        snap.insert("a".into(), s(&[2], "2"));
        snap.insert("b".into(), s(&[3], "3"));
        let keys: Vec<&str> = snap.iter().map(|(k, _)| k).collect();
        assert_eq!(keys, ["b", "a"]);
        assert_eq!(snap.get("b").unwrap().raw, [3]);
        assert_eq!(snap.len(), 2);
        assert!(snap.get("c").is_none());
    }

    #[test]
    fn diff_reports_changed_bytes_only_for_keys_in_both() {
        let mut x = Snapshot::default();
        x.insert("same".into(), s(&[1, 2], "a"));
        x.insert("changed".into(), s(&[1], "1"));
        x.insert("gone".into(), s(&[9], "9"));
        x.insert("text-only".into(), s(&[5], "old"));
        let mut y = Snapshot::default();
        y.insert("changed".into(), s(&[2], "2"));
        y.insert("same".into(), s(&[1, 2], "a"));
        y.insert("new".into(), s(&[7], "7"));
        y.insert("text-only".into(), s(&[5], "new"));
        let d = diff(&x, &y);
        assert_eq!(d.len(), 1);
        assert_eq!(d[0].key, "changed");
        assert_eq!(d[0].before.text, "1");
        assert_eq!(d[0].after.text, "2");
        assert!(diff(&x, &x).is_empty());
    }

    #[test]
    fn fnv1a() {
        assert_eq!(hash(&[]), 0x811C9DC5);
        assert_eq!(hash(b"a"), 0xE40C292C);
        assert_eq!(hash(b"foobar"), 0xBF9CF968);
    }

    #[test]
    fn dotnet_fixed_formats() {
        assert_eq!(dotnet_fixed(0.0, 15, 3), "0");
        assert_eq!(dotnet_fixed(100.0, 15, 3), "100");
        assert_eq!(dotnet_fixed(1234.5678, 15, 3), "1234.568");
        assert_eq!(dotnet_fixed(0.1, 15, 3), "0.1");
        assert_eq!(dotnet_fixed(0.25, 15, 1), "0.3"); // half away from zero
        assert_eq!(dotnet_fixed(-0.25, 15, 1), "-0.3");
        assert_eq!(dotnet_fixed(0.0005, 15, 3), "0.001");
        assert_eq!(dotnet_fixed(0.9999, 15, 3), "1");
        assert_eq!(dotnet_fixed(99.96, 15, 1), "100");
        assert_eq!(dotnet_fixed(-0.0001, 15, 3), "-0");
        assert_eq!(dotnet_fixed(0.00001, 15, 3), "0");
        assert_eq!(dotnet_fixed(-12.5, 15, 1), "-12.5");
        assert_eq!(dotnet_fixed(1e20, 15, 1), "100000000000000000000");
        assert_eq!(dotnet_fixed(f64::NAN, 15, 1), "NaN");
        assert_eq!(dotnet_fixed(f64::NEG_INFINITY, 15, 1), "-\u{221E}");
        // float: 7 significant digits first
        assert_eq!(dotnet_fixed(0.1f32 as f64, 7, 3), "0.1");
        assert_eq!(dotnet_fixed(12345678.0f32 as f64, 7, 3), "12345680");
    }

    #[test]
    fn render_by_type() {
        assert_eq!(render(&prop("FloatProperty"), &1.5f32.to_le_bytes()), "1.5");
        assert_eq!(render(&prop("DoubleProperty"), &(2.0f64 / 3.0).to_le_bytes()), "0.667");
        assert_eq!(render(&prop("IntProperty"), &(-7i32).to_le_bytes()), "-7");
        assert_eq!(render(&prop("BoolProperty"), &[0x04]), "True");
        assert_eq!(render(&prop("BoolProperty"), &[0]), "False");
        assert_eq!(render(&prop("ByteProperty"), &[200]), "200");
        assert_eq!(render(&prop("EnumProperty"), &[3]), "3");
        assert_eq!(render(&prop("EnumProperty"), &[3, 0, 0, 0]), "03000000");
        let mut v = Vec::new();
        for d in [1.26f64, -2.0, 300.04] {
            v.extend_from_slice(&d.to_le_bytes());
        }
        assert_eq!(render(&prop("StructProperty"), &v), "(1.3, -2, 300)");
        assert_eq!(render(&prop("NameProperty"), &[0xAB, 0x01]), "AB01");
        let big = [0u8; 17];
        assert_eq!(render(&prop("StrProperty"), &big), format!("#{:08X}", hash(&big)));
    }
}
