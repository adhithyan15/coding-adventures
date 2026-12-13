---
category: Testing & coverage
---

# Check Cargo test scope before running a workspace command

Bare `cargo test` at a workspace root runs every member, even when the intended
check names only a small set of packages. During focused Mermaid conformance
validation, a summary command omitted `-p` and started the full Rust workspace.
It was stopped before a result and did not count as test evidence.

For a package-scoped check, spell out every `-p <package>` in the command and
confirm the invocation before starting it. If a workspace-wide run is needed,
make that scope explicit and check available disk and time first. Do not infer a
green or red result from an interrupted broader command.
