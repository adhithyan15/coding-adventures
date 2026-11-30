---
category: Rust
---

# A standalone Rust program workspace needs its own manifest path

I ran `cargo test -p vos-link` from `code/packages/rust`, but `vos-link` belongs
to the separate workspace rooted at `code/programs/rust/vos-link`. Cargo failed
before compiling because that package name is not in the current workspace.
Check the package's own `Cargo.toml` and either run from its workspace root or
pass its explicit `--manifest-path`; a related package name in another workspace
is not enough to make `-p` resolve.
