//! The IFF container and its tables.
//!
//! ```text
//!   "FOR1" <u32 size> "BEAM"  ( <4-byte tag> <u32 len> <len bytes> <pad to 4> )*
//! ```
//!
//! Every count here is compared with the bytes that must hold its entries, so
//! a short file cannot claim a huge table. No table is reserved from a count:
//! each grows as entries are read, and is charged as it grows.

use crate::error::{reject, unmodelled, LoadCode, LoadError};
use crate::limits::Budget;
use std::collections::{HashMap, HashSet};

/// A cursor over one chunk. `base` is its offset in the file, for errors.
pub(crate) struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
    base: usize,
}

impl<'a> Reader<'a> {
    pub(crate) fn new(bytes: &'a [u8], base: usize) -> Self {
        Reader { bytes, at: 0, base }
    }

    pub(crate) fn offset(&self) -> usize {
        self.base + self.at
    }

    pub(crate) fn left(&self) -> usize {
        self.bytes.len() - self.at
    }

    pub(crate) fn take(&mut self, n: usize) -> Result<&'a [u8], LoadError> {
        if n > self.left() {
            return reject(LoadCode::Format, self.offset(), "truncated");
        }
        let got = &self.bytes[self.at..self.at + n];
        self.at += n;
        Ok(got)
    }

    pub(crate) fn u8(&mut self) -> Result<u8, LoadError> {
        Ok(self.take(1)?[0])
    }

    pub(crate) fn u32(&mut self) -> Result<u32, LoadError> {
        let b = self.take(4)?;
        Ok(u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
    }

    /// A table count whose entries take at least `entry` bytes each.
    pub(crate) fn count(&mut self, entry: usize) -> Result<usize, LoadError> {
        let at = self.offset();
        let n = self.u32()? as usize;
        match n.checked_mul(entry) {
            Some(need) if need <= self.left() => Ok(n),
            _ => reject(LoadCode::Format, at, format!("count {n} does not fit the chunk")),
        }
    }

    pub(crate) fn finish(&self) -> Result<(), LoadError> {
        if self.left() != 0 {
            return reject(LoadCode::Format, self.offset(), "trailing bytes in a chunk");
        }
        Ok(())
    }
}

/// The chunks the machine knows, by name. Anything else is `Unmodelled`.
#[derive(Default)]
pub(crate) struct Chunks<'a> {
    found: Vec<(&'static str, &'a [u8], usize)>,
}

const KNOWN: &[&str] = &["AtU8", "Code", "StrT", "ImpT", "ExpT", "LocT", "LitT", "Attr", "CInf", "Meta"];
/// Real `erl` needs these; so do we.
const REQUIRED: &[&str] = &["AtU8", "Code", "StrT", "ImpT", "ExpT"];

impl<'a> Chunks<'a> {
    pub(crate) fn read(file: &'a [u8]) -> Result<Self, LoadError> {
        let mut r = Reader::new(file, 0);
        if r.take(4)? != b"FOR1" {
            return reject(LoadCode::Format, 0, "not an IFF file (no FOR1)");
        }
        if r.u32()? as usize != r.left() {
            return reject(LoadCode::Format, 4, "the FOR1 size is not the file size");
        }
        if r.take(4)? != b"BEAM" {
            return reject(LoadCode::Format, 8, "the form type is not BEAM");
        }
        let mut chunks = Chunks::default();
        let mut seen = HashSet::new();
        while r.left() > 0 {
            let at = r.offset();
            let tag = r.take(4)?;
            let len = r.u32()? as usize;
            let start = r.offset();
            let data = r.take(len)?;
            if r.take((4 - len % 4) % 4)?.iter().any(|&b| b != 0) {
                return reject(LoadCode::Format, at, "non-zero chunk padding");
            }
            let Some(name) = KNOWN.iter().find(|k| k.as_bytes() == tag) else {
                return unmodelled(format!("chunk {}", String::from_utf8_lossy(tag).escape_default()), at);
            };
            if !seen.insert(*name) {
                return reject(LoadCode::ChunkSet, at, format!("chunk {name} appears twice"));
            }
            chunks.found.push((name, data, start));
        }
        for need in REQUIRED {
            if !seen.contains(need) {
                return reject(LoadCode::ChunkSet, 0, format!("no {need} chunk"));
            }
        }
        Ok(chunks)
    }

    pub(crate) fn get(&self, name: &str) -> Option<Reader<'a>> {
        self.found.iter().find(|c| c.0 == name).map(|&(_, data, at)| Reader::new(data, at))
    }

    pub(crate) fn require(&self, name: &str) -> Result<Reader<'a>, LoadError> {
        match self.get(name) {
            Some(r) => Ok(r),
            None => reject(LoadCode::ChunkSet, 0, format!("no {name} chunk")),
        }
    }
}

/// The atom table: the texts in order, and each text's index.
///
/// The index is what makes a name lookup one step, at load and at run time. A
/// linear scan would be quadratic over a literal table full of atoms, and a
/// hidden cost per library call that no budget charges.
#[derive(Debug, Default)]
pub(crate) struct Atoms {
    pub(crate) text: Vec<String>,
    index: HashMap<String, u32>,
}

impl Atoms {
    pub(crate) fn get(&self, name: &str) -> Option<u32> {
        self.index.get(name).copied()
    }

    /// Add `name` unless it is there. `true` when it was added.
    pub(crate) fn add(&mut self, name: &str, budget: &mut Budget, offset: usize) -> Result<bool, LoadError> {
        if self.index.contains_key(name) {
            return Ok(false);
        }
        let Ok(at) = u32::try_from(self.text.len()) else {
            return reject(LoadCode::Index, offset, "too many atoms");
        };
        budget.entry::<String, u32>(offset)?;
        // The text is kept twice: in the table and as the index key.
        budget.charge_memory(2 * name.len(), offset)?;
        budget.push(&mut self.text, name.to_string(), offset)?;
        self.index.insert(name.to_string(), at);
        Ok(true)
    }
}

/// `AtU8`: a count, then each atom as a one-byte length and UTF-8 text. OTP 28
/// writes a negative count and another layout; we do not emit it.
pub(crate) fn atoms(mut r: Reader<'_>, budget: &mut Budget) -> Result<Atoms, LoadError> {
    let at = r.offset();
    if r.left() >= 1 && r.bytes[r.at] & 0x80 != 0 {
        return unmodelled("the negative-count AtU8 layout", at);
    }
    let n = r.count(1)?;
    let mut atoms = Atoms::default();
    for _ in 0..n {
        let at = r.offset();
        let len = usize::from(r.u8()?);
        let Ok(text) = std::str::from_utf8(r.take(len)?) else {
            return reject(LoadCode::Format, at, "an atom is not UTF-8");
        };
        if !atoms.add(text, budget, at)? {
            return reject(LoadCode::Index, at, format!("atom {text:?} is listed twice"));
        }
    }
    r.finish()?;
    Ok(atoms)
}

/// `ImpT`, `ExpT` and `LocT`: a count, then rows of three words.
pub(crate) fn triples(mut r: Reader<'_>, budget: &mut Budget) -> Result<Vec<([u32; 3], usize)>, LoadError> {
    let n = r.count(12)?;
    let mut rows = Vec::new();
    for _ in 0..n {
        let at = r.offset();
        budget.push(&mut rows, ([r.u32()?, r.u32()?, r.u32()?], at), at)?;
    }
    r.finish()?;
    Ok(rows)
}
