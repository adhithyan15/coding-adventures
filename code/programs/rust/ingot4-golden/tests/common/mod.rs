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

/// A MemStore holding a copy of every committed file this program reads: the inputs (each Nib
/// `.hex`, `U1.asm`) and the generated files (`U1.hex`, every `.expect.json`).  The `.nib`
/// sources are deliberately absent: nothing reads them any more.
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

/// A MemStore with only the inputs (what `gen` starts from): `U1.asm` and the Nib `.hex`
/// images, but no generated file (so no `U1.hex` and no `.expect.json`).
pub fn sources_only() -> MemStore {
    let mut m = committed();
    m.files
        .retain(|k, _| k.ends_with(".asm") || (k.ends_with(".hex") && k != "U1.hex"));
    m
}
