---
category: Rust
---

# Implementing Drop on a public AST node type breaks every downstream move-out of its fields (E0509), so audit all dependents with a workspace cargo check

**What happened:** `GrammarASTNode`'s derived `Drop` overflowed a 2 MiB stack on a
100,000-level tree, so LP-2 gave it an iterative `Drop`. A type that implements
`Drop` cannot have fields moved out (`let N { children, .. } = n`, `n.children`
by value, `..base` struct update of non-`Copy` fields): E0509. `cargo check -p
parser` was green; only a dependents sweep found `grammar-wasm-support` and a
`twig-ir-compiler` test broken.

**Fix:** `std::mem::take` the fields in those sites. **Rule:** before adding
`Drop` (or any trait that restricts moves) to a public type, run
`cargo check --workspace --all-targets --keep-going` (ignore the Windows-only
and system-library crates) and fix every E0509, and record the source break in
the CHANGELOG.
