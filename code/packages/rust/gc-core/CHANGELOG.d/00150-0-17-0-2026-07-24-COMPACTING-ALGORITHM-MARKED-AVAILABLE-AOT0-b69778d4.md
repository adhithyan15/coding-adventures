## 0.17.0 — 2026-07-24 — `Compacting` algorithm marked available (AOT00-T3 §5)

- `GcAlgorithm::Compacting::is_available()` now returns `true`: the moving/evacuating
  collector (`FlatHeap::collect_compacting`, shipped in 0.16.0) is implemented, so the
  adaptive policy's existing high-fragmentation `SuggestSwitch(Compacting, …)` recommendation
  becomes actionable rather than advisory. `Incremental` remains the one planned-but-absent
  rung. Precision ladder: mark-and-sweep ✓ → interior-precise ✓ → generational ✓ →
  precise-roots ✓ → **compacting ✓**.

