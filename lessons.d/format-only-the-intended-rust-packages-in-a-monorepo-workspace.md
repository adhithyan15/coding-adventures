category: Rust

# Format only the intended Rust packages in a monorepo workspace

Running `cargo fmt --all -- --check` from a large Rust monorepo reports
formatting differences across unrelated crates and generated sources. That
output does not identify regressions in a focused change. Select the affected
packages explicitly with `cargo fmt -p <package> ... -- --check`, and format
only those packages when needed.
