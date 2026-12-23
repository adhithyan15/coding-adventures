//! Runs the Warrant-derived evidence harness against the real public API.
//!
//! Everything interesting lives in `generated/warrant_evidence.rs`, which is
//! produced by `cargo run -p coding_adventures_warrant_grammar --example
//! gen_evidence -- audio-project-bundle` from
//! `code/specs/audio-project-bundle.warrant` and `evidence.bindings`; never
//! edit it by hand (BUILD fails if it drifts).

#![forbid(unsafe_code)]
#![allow(dead_code, unused_variables, unused_mut, unused_parens, clippy::all)]

include!("generated/warrant_evidence.rs");

fn main() {
    let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    std::process::exit(run_main(&src));
}
