//! Tells the crate's tests whether they were built without optimisation.
//!
//! The hostile suite's pace watch compares wall time with metered work, and
//! its budgets were calibrated at opt-level 2. An unoptimised build is many
//! times slower, so the suite has to know which one it is. `OPT_LEVEL` is the
//! level cargo builds this package with, per-package profile overrides
//! included. Nothing but `std`: the crate keeps zero dependencies.

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rustc-check-cfg=cfg(safex_unoptimised)");
    // Set by `cargo kani`, which compiles the bounded proof harnesses.
    println!("cargo:rustc-check-cfg=cfg(kani)");
    if std::env::var("OPT_LEVEL").is_ok_and(|level| level == "0") {
        println!("cargo:rustc-cfg=safex_unoptimised");
    }
}
