//! Runs the Warrant-derived native evidence against the real public CRC export.
//! The generated harness is refreshed/checked by the package BUILD recipe.

#[allow(dead_code, unused_variables, unused_parens, clippy::all)]
mod generated {
    include!("generated/warrant_evidence.rs");
}

fn main() {
    let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    std::process::exit(generated::run_main(&src));
}
