//! Runs the Warrant-derived evidence harness against the real public API.
//!
//! `generated/warrant_evidence.rs` is produced by the grammar crate from this
//! package's committed document and `evidence.bindings`; BUILD checks its drift.

#[allow(dead_code, unused_variables, unused_parens, clippy::all)]
mod generated {
    include!("generated/warrant_evidence.rs");
}

fn main() {
    let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    std::process::exit(generated::run_main(&src));
}
