//! Runs the Warrant-derived native evidence against the public `called_capability` export.
//! The generated harness is refreshed and checked by this package's BUILD recipes.

#[allow(dead_code, unused_variables, unused_parens, clippy::all)]
mod generated {
    include!("generated/warrant_evidence.rs");
}

fn main() {
    let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    std::process::exit(generated::run_main(&src));
}
