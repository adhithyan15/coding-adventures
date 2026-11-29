# Changelog

## Unreleased

- Add the immutable factory-bad, draining, and retired block ledger.
- Add an explicit occupancy gate for retirement completion and detached
  physical-page exclusion masks.
- Add a detached block-order fence with its erase-block width. Reuse its
  status predicate when expanding the existing page-order fence, and check
  every reachable ledger state for exact expansion equivalence.
- Validate shared declarations model-first and compose with the exact factory,
  page-map, and erase-budget profiles in tests.
