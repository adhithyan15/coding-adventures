//! Runs the generated Warrant evidence harness against the uart-poll's public API.
//!
//! `generated/warrant_evidence.rs` is produced from the generated implementation
//! document and `evidence.bindings`; BUILD checks that it stays current. This thin
//! wrapper provides `main`, and writes `WARRANT_EVIDENCE_OUT` when requested.

#[allow(dead_code, unused_variables, unused_parens, clippy::all)]
mod generated {
    include!("generated/warrant_evidence.rs");
}

fn main() {
    let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    std::process::exit(generated::run_main(&src));
}
