---
category: Rust
---

# Cargo workspace metadata needs real target entrypoints in sparse checkouts

A Cargo workspace can fail before reaching the selected package when a sparse
checkout includes every member `Cargo.toml` but omits that member's real
`src/lib.rs`, `src/main.rs`, or explicit target. `cargo fmt -p board-vm-client`
still resolves workspace metadata and reported a member with "no targets
specified" because its actual path target was absent. The package itself was
not the cause.

For this repository's large Rust workspace, base sparse manifests and entrypoint
files on the measured Rust39 sparse receipt, then add the selected packages in
full. Do not create placeholder Rust files: that would make metadata pass with
a different source tree. Record the final sparse patterns and materialized
files before validation.
