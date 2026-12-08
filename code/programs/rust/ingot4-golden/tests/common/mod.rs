//! Helpers shared by the test files.
#![allow(dead_code)]

use ingot4_golden::{DirStore, MemStore, Store, CORPUS};
use std::path::PathBuf;

/// The committed data directory (derived without `..`).
pub fn data_dir() -> PathBuf {
    let manifest = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    manifest
        .ancestors()
        .nth(3)
        .unwrap()
        .join("specs/data/ingot4/golden")
}

/// A MemStore holding a copy of every committed file (sources, hex, expect.json).
pub fn committed() -> MemStore {
    let disk = DirStore::new(data_dir()).unwrap();
    let mut mem = MemStore::default();
    for g in &CORPUS {
        for name in [
            format!("{}.{}", g.name, g.kind.extension()),
            format!("{}.hex", g.name),
            format!("{}.expect.json", g.name),
        ] {
            let bytes = disk.read(&name).unwrap().unwrap();
            mem.write(&name, &bytes).unwrap();
        }
    }
    mem
}

/// A MemStore with only the sources (what `gen` starts from).
pub fn sources_only() -> MemStore {
    let mut m = committed();
    m.files
        .retain(|k, _| k.ends_with(".nib") || k.ends_with(".asm"));
    m
}
