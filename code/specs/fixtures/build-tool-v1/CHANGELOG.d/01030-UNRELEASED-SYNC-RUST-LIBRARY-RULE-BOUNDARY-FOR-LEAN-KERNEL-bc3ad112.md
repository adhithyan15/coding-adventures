## Unreleased - Sync Rust library-rule boundary for lean-kernel

- Add `code/packages/rust/lean-kernel` (PR #19889) to `starlark-rust-library-rule-consumers`, whose exact roots must equal every Rust BUILD that loads `rust_library.star`. The boundary has 27 entries, 42 input registrations, 510 scopes, and 531 authorizations (digest `d556af0a...`); all `boundary_sha256` pins in the corpus were updated.

