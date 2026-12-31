## Unreleased — router edge-case tests

- New `tests/router_edge_cases.rs` pins eight router behaviours
  (trailing-slash both directions, duplicate registration shadowing,
  per-method 405, slash collapsing, root route, 405 under
  normalization, query handling, empty pattern). It also pins a
  doc-vs-code gap: only the caller strips query strings, so
  `lookup` itself 404s on them. Tests only; no behaviour change.

