//! Seeded helpers shared by the tests. No ambient randomness: a seed is a
//! value in the test.

#![allow(dead_code)]

use std::cell::RefCell;

use coding_adventures_sha256::sha256_hex;
use gallery_corpus::{ByteStore, MemoryStore, StoreError};

/// xorshift64*.
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }

    pub fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    pub fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
}

/// The committed fixture directory.
pub fn fixtures() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures")
}

/// One manifest line for a case whose input and reference are `a` and `b`.
pub fn line(id: &str, twin: &str) -> String {
    format!(
        "{id}\tjpeg\tin/{id}\t{}\tref/{id}\t{}\t1\t1\tyes\t{twin}\n",
        sha256_hex(b"a"),
        sha256_hex(b"b")
    )
}

/// A two-case store that satisfies `line("a", "-") + line("b", "a")`.
pub fn small_store() -> MemoryStore {
    let mut store = MemoryStore::new();
    let manifest = line("a", "-") + &line("b", "a");
    store.insert("manifest.tsv", manifest.into_bytes());
    for id in ["a", "b"] {
        store.insert(&format!("in/{id}"), b"a".to_vec());
        store.insert(&format!("ref/{id}"), b"b".to_vec());
    }
    store
}

/// How a faulty store misbehaves on one call.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Fault {
    Missing,
    Io,
    TooLarge,
    BadName,
    /// Lie: returns more bytes than asked.
    Oversize,
    /// Lie: success with different bytes (short read).
    Short,
    /// Lie: success with one corrupted byte.
    Corrupt,
}

pub const FAULTS: [Fault; 7] = [
    Fault::Missing,
    Fault::Io,
    Fault::TooLarge,
    Fault::BadName,
    Fault::Oversize,
    Fault::Short,
    Fault::Corrupt,
];

/// Records every call; injects `fault` at call `at`, or by seeded chance.
pub struct FaultStore {
    pub inner: MemoryStore,
    pub calls: RefCell<Vec<String>>,
    pub at: Option<(usize, Fault)>,
    pub seeded: Option<RefCell<Rng>>,
}

impl FaultStore {
    pub fn clean(inner: MemoryStore) -> Self {
        Self {
            inner,
            calls: RefCell::new(Vec::new()),
            at: None,
            seeded: None,
        }
    }
}

impl ByteStore for FaultStore {
    fn read(&self, name: &str, max_len: usize) -> Result<Vec<u8>, StoreError> {
        let index = self.calls.borrow().len();
        self.calls.borrow_mut().push(name.to_string());
        let mut fault = self.at.and_then(|(at, f)| (at == index).then_some(f));
        if let Some(rng) = &self.seeded {
            let mut rng = rng.borrow_mut();
            if rng.below(4) == 0 {
                fault = Some(FAULTS[rng.below(FAULTS.len())]);
            }
        }
        match fault {
            None => self.inner.read(name, max_len),
            Some(Fault::Missing) => Err(StoreError::NotFound),
            Some(Fault::Io) => Err(StoreError::Io),
            Some(Fault::TooLarge) => Err(StoreError::TooLarge { limit: max_len }),
            Some(Fault::BadName) => Err(StoreError::BadName),
            Some(Fault::Oversize) => Ok(vec![0; max_len.saturating_add(1)]),
            Some(Fault::Short) => self.inner.read(name, max_len).map(|mut b| {
                b.pop();
                b
            }),
            Some(Fault::Corrupt) => self.inner.read(name, max_len).map(|mut b| {
                if let Some(first) = b.first_mut() {
                    *first ^= 1;
                }
                b
            }),
        }
    }
}
