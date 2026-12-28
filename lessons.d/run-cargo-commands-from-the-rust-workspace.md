---
category: Repo policy / workflow reminders
---

# Run Cargo commands from the Rust workspace

A combined validation command invoked `cargo tree` from the repository root,
where no `Cargo.toml` exists, so the first gate stopped before later checks
ran. Run Cargo commands from `code/packages/rust` (or pass an explicit
manifest path), and run repository-level scripts from the worktree root.

A mixed documentation/build batch was later launched from a package directory
while its Python file edits used repository-relative paths. The first file lookup
failed before any mutation, and fail-fast execution prevented validation from
running. Resolve and assert the editing root separately from the build directory;
change directory only after repository-relative edits have completed.
