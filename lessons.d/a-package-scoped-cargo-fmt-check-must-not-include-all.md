---
category: Rust
---

# A package-scoped cargo fmt check must not include `--all`

I ran `cargo fmt --package regex-engine --all -- --check` while intending to
check only the changed regex-engine files. `--all` asks Cargo to traverse every
workspace package, so the sparse checkout produced a huge stream of unrelated
format diffs. The check mode did not modify files, and I stopped it.

For a package-wide check, omit `--all` and use
`cargo fmt --package regex-engine -- --check`. When the task is to verify only a
few touched source files in a large or sparse workspace, call `rustfmt --check`
with those explicit paths instead. Check the command's selected scope before
including workspace-wide flags.
