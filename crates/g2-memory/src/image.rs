//! Snapshot of the game's main module.

use crate::memory::{le, Memory};
use crate::Pattern;

/// One PE section of a [`ModuleImage`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImageSection {
    pub name: String,
    pub rva: usize,
    pub size: usize,
    pub executable: bool,
    pub writable: bool,
}

/// Snapshot of the game's main module as mapped in memory. The exe cannot be read from disk
/// (GDK protection), so this snapshot is what signatures and disassembly run against.
/// Offsets into [`ModuleImage::data`] are RVAs.
#[derive(Debug, Clone)]
pub struct ModuleImage {
    pub base: u64,
    pub data: Vec<u8>,
    pub sections: Vec<ImageSection>,
}

impl ModuleImage {
    pub fn new(base: u64, data: Vec<u8>) -> Self {
        let sections = parse_sections(&data);
        ModuleImage { base, data, sections }
    }

    /// Reads the module page by page; unreadable pages stay zero.
    pub fn capture(memory: &(impl Memory + ?Sized), base: u64, size: usize) -> Self {
        const CHUNK: usize = 0x10000;
        const PAGE: usize = 0x1000;
        let mut data = vec![0u8; size];
        let mut off = 0;
        while off < size {
            let len = CHUNK.min(size - off);
            if !memory.try_read(base + off as u64, &mut data[off..off + len]) {
                let mut p = off;
                while p < off + len {
                    let n = PAGE.min(size - p);
                    if !memory.try_read(base + p as u64, &mut data[p..p + n]) {
                        data[p..p + n].fill(0);
                    }
                    p += PAGE;
                }
            }
            off += CHUNK;
        }
        ModuleImage::new(base, data)
    }

    pub fn contains(&self, address: u64) -> bool {
        address >= self.base && address < self.base + self.data.len() as u64
    }

    pub fn to_address(&self, rva: usize) -> u64 {
        self.base + rva as u64
    }

    /// True when the address lies inside an executable section of the module.
    pub fn is_code(&self, address: u64) -> bool {
        if !self.contains(address) {
            return false;
        }
        let rva = (address - self.base) as usize;
        self.sections
            .iter()
            .any(|s| s.executable && rva >= s.rva && rva < s.rva + s.size)
    }

    /// Absolute addresses of up to `max` matches, optionally limited to executable sections
    /// (C# defaults: `executable_only = true`, `max = 64`).
    pub fn scan(&self, pattern: &Pattern, executable_only: bool, max: usize) -> Vec<u64> {
        let mut hits = Vec::new();
        for s in &self.sections {
            if executable_only && !s.executable {
                continue;
            }
            if s.rva >= self.data.len() {
                continue;
            }
            let len = s.size.min(self.data.len() - s.rva);
            if len == 0 {
                continue;
            }
            for i in pattern.find_all(&self.data[s.rva..s.rva + len], max - hits.len()) {
                hits.push(self.to_address(s.rva + i));
            }
            if hits.len() >= max {
                break;
            }
        }
        hits
    }

    /// Resolves a RIP-relative operand: the rel32 at `instruction + operand_offset`, relative to the instruction end.
    /// `None` when the instruction is outside the image.
    pub fn resolve_rip(&self, instruction: u64, operand_offset: usize, instruction_length: usize) -> Option<u64> {
        if !self.contains(instruction) {
            return None;
        }
        let at = (instruction - self.base) as usize + operand_offset;
        let bytes = self.data.get(at..at + 4)?;
        let rel = i32::from_le_bytes(bytes.try_into().ok()?);
        Some(
            instruction
                .wrapping_add(instruction_length as u64)
                .wrapping_add(rel as i64 as u64),
        )
    }
}

fn parse_sections(d: &[u8]) -> Vec<ImageSection> {
    let mut list = Vec::new();
    if d.len() < 0x400 || d[0] != b'M' || d[1] != b'Z' {
        return list;
    }
    let pe = le::i32_at(d, 0x3C);
    if pe <= 0 || pe as usize + 0x108 > d.len() || le::u32_at(d, pe as usize) != 0x4550 {
        return list;
    }
    let pe = pe as usize;
    let count = le::u16_at(d, pe + 6) as usize;
    let opt_size = le::u16_at(d, pe + 20) as usize;
    let mut table = pe + 24 + opt_size;
    let mut i = 0;
    while i < count && table + 40 <= d.len() {
        let name: String = d[table..table + 8]
            .iter()
            .map(|&b| b as char)
            .collect::<String>()
            .trim_end_matches('\0')
            .to_string();
        let vsize = le::i32_at(d, table + 8).max(0) as usize;
        let rva = le::i32_at(d, table + 12).max(0) as usize;
        let ch = le::u32_at(d, table + 36);
        list.push(ImageSection {
            name,
            rva,
            size: vsize,
            executable: ch & 0x2000_0000 != 0,
            writable: ch & 0x8000_0000 != 0,
        });
        i += 1;
        table += 40;
    }
    list
}
