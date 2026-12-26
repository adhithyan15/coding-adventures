### Fixes from the fifth security review

- A plain `cargo test -p safex-vm` ran no fuzz target: `required-features`
  dropped them without a word. They now run with or without `trace`, on a
  coarser coverage signal without it.
- Lowering no longer lists a task for every round of a repetition that writes
  nothing (5.1 GB at 2^26 rounds).
- `worst_case` charges work for a long text before building it (2 GB at
  2^31 bytes).
- A window whose cost does not fit a `u64` is `SFX-LIM-004`, not
  `SFX-INT-001`.
- The `budgets` fuzz target catches an accepted ambiguity exhaustion and an
  unenforced per-node compile budget.
- SAFEX21 §12 lists the allocations that are bounded but infallible.
