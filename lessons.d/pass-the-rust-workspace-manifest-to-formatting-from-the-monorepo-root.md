---
category: Rust
---

# Pass the Rust workspace manifest to formatting from the monorepo root

A Rosie qualification command ran `cargo fmt -p safex-rosie` from the repository
root, which has no Cargo.toml. Cargo refused before checking any source. A
following lessons validator succeeded; its status did not make formatting pass.

Use `cargo fmt --manifest-path code/packages/rust/Cargo.toml -p safex-rosie`
from the repository root, or set the command's working directory to the Rust
workspace. Keep failing checks separate or enable stop-on-error so a later
successful command cannot hide their exit status.
