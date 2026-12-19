//! Byte patterns with wildcards.

use anyhow::{bail, Result};

/// Byte pattern with wildcards, e.g. `"48 8B 05 ?? ?? ?? ?? 48 85 C0"`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pattern {
    bytes: Vec<u8>,
    wild: Vec<bool>,
    /// Index of the first non-wildcard byte.
    anchor: usize,
}

impl Pattern {
    /// Parses space-separated hex bytes; `?` or `??` is a wildcard. Fails on an empty pattern,
    /// a pattern with no fixed bytes, or a token that is not two hex digits.
    pub fn parse(text: &str) -> Result<Pattern> {
        let parts: Vec<&str> = text.split_whitespace().collect();
        if parts.is_empty() {
            bail!("Empty pattern.");
        }
        let mut bytes = vec![0u8; parts.len()];
        let mut wild = vec![false; parts.len()];
        for (i, part) in parts.iter().enumerate() {
            if *part == "?" || *part == "??" {
                wild[i] = true;
            } else if part.len() == 2 && part.chars().all(|c| c.is_ascii_hexdigit()) {
                bytes[i] = u8::from_str_radix(part, 16)?;
            } else {
                bail!("Bad pattern token '{part}'.");
            }
        }
        let Some(anchor) = wild.iter().position(|w| !w) else {
            bail!("Pattern has no fixed bytes.");
        };
        Ok(Pattern { bytes, wild, anchor })
    }

    pub fn len(&self) -> usize {
        self.bytes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.bytes.is_empty()
    }

    /// Index of the first match at or after `start`.
    pub fn find(&self, data: &[u8], start: usize) -> Option<usize> {
        if data.len() < self.bytes.len() {
            return None;
        }
        let last = data.len() - self.bytes.len();
        let first = self.bytes[self.anchor];
        let mut i = start;
        while i <= last {
            let window = &data[i + self.anchor..=last + self.anchor];
            let hit = window.iter().position(|&b| b == first)?;
            i += hit;
            if self.matches_at(data, i) {
                return Some(i);
            }
            i += 1;
        }
        None
    }

    /// Indices of up to `max` matches, in order.
    pub fn find_all(&self, data: &[u8], max: usize) -> Vec<usize> {
        let mut hits = Vec::new();
        let mut next = self.find(data, 0);
        while let Some(i) = next {
            if hits.len() >= max {
                break;
            }
            hits.push(i);
            next = self.find(data, i + 1);
        }
        hits
    }

    fn matches_at(&self, data: &[u8], at: usize) -> bool {
        self.bytes
            .iter()
            .zip(&self.wild)
            .enumerate()
            .all(|(k, (&b, &w))| w || data[at + k] == b)
    }
}

impl std::str::FromStr for Pattern {
    type Err = anyhow::Error;
    fn from_str(s: &str) -> Result<Self> {
        Pattern::parse(s)
    }
}
