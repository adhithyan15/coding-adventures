//! Shared helpers for CAS02 integration tests: temp roots and test hashes.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

/// FNV-1a 32-bit test hash. Tiny vectors only; production callers inject
/// real hashes. Allowed dead: shared across sibling test targets, and not
/// every target needs every helper.
#[allow(dead_code)]
pub fn fnv32(data: &[u8]) -> Vec<u8> {
    let mut hash: u32 = 0x811c_9dc5;
    for byte in data {
        hash ^= u32::from(*byte);
        hash = hash.wrapping_mul(0x0100_0193);
    }
    hash.to_be_bytes().to_vec()
}

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// A unique temp directory removed on drop, including test failures.
pub struct TempRoot {
    path: PathBuf,
}

impl TempRoot {
    pub fn new(tag: &str) -> Self {
        let id = TEMP_COUNTER.fetch_add(1, Ordering::SeqCst);
        let path =
            std::env::temp_dir().join(format!("rust-cas02-{tag}-{}-{id}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).expect("temp root");
        Self { path }
    }

    pub fn path(&self) -> &std::path::Path {
        &self.path
    }
}

impl Drop for TempRoot {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}
