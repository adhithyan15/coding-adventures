---
category: Rust
---

# Whole-repository policy checks need their real allowlisted fixtures in sparse worktrees

A Rust-focused sparse checkout retained the complete Cargo source closure but
omitted existing Dart and Wasm package directories named by CI-S17's allowlist.
The working-tree policy scan then reported those entries as stale because their
real test fixtures were absent locally. Materializing the exact tracked paths
made the unchanged allowlist pass. Before running a whole-repository filesystem
policy in a sparse checkout, retain all of its listed fixtures as well as the
selected build closure. Do not manufacture targets or edit the allowlist to
accommodate an incomplete checkout.
