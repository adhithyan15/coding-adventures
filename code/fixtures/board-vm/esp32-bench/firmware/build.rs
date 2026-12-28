//! Stage the embedded module for `--features embedded`.
//!
//! The module is copied byte-for-byte into OUT_DIR and `include_bytes!`d by
//! the library, so the firmware image contains exactly the bytes the host ran
//! live. The build fails if the variable is unset for an embedded build.

use std::{env, fs, path::PathBuf};

fn main() {
    const MODULE_ENV: &str = "BVM_BENCH_EMBEDDED_MODULE";
    println!("cargo:rerun-if-env-changed={MODULE_ENV}");
    if env::var_os("CARGO_FEATURE_EMBEDDED").is_none() {
        return;
    }
    let input = PathBuf::from(env::var_os(MODULE_ENV).expect("set BVM_BENCH_EMBEDDED_MODULE"));
    println!("cargo:rerun-if-changed={}", input.display());
    let bytes = fs::read(&input).expect("read the embedded module");
    // The smallest bench board (Uno R4) has a 4 KiB VM program buffer.
    assert!(
        bytes.len() <= 4096,
        "embedded module larger than the VM program buffer"
    );
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("OUT_DIR"));
    fs::write(out.join("embedded-module.bvm"), bytes).expect("stage the module");
}
