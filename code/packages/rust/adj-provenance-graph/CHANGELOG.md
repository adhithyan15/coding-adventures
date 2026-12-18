# Changelog

All notable changes to this package will be documented in this file.

## [0.1.0] - 2026-12-18

ADJ-PROVENANCE-GRAPH PG-3: the Rust implementation becomes the primary one.

### Added

- `model`: `Node`, `Edge`, `Graph`, `Value` (magnitudes stay decimal strings)
  and `Limits` with the Python reference's defaults. The node kinds and edge
  relations are named subsets of `adjudication-ir`'s `NodeKind` and
  `EdgeRelation` enums, so a renamed IR variant is a compile error here rather
  than a silent vocabulary change. Polarities and modalities are chosen by
  exhaustive matches, so a new IR variant must be classified before it builds.
- `schema`: `Schema` with the reference's construction checks and a strict
  `from_json` (unknown and duplicate keys refused, 1 MiB and depth 8 caps).
- `json`: the canonical PG-JSON writer (sorted keys, no whitespace, Python's
  `ensure_ascii` escaping, nodes by first span then id number, edges by id
  number) and the strict reader. The reader checks size and nesting depth
  before parsing and refuses duplicate keys, floats, unknown fields, integers
  outside i64 and lone surrogates.
- `values`: the deterministic value reader (12 units, ISO and US dates with a
  proleptic Gregorian check, durations) behind the injected `ValueReader`.
- `verify`: checks V0 to V10, every failure collected, ported statement by
  statement from `pgraph/verify.py`. `Verified` can only be made here.
  `verify_and_rewrite` also returns the canonical rewrite of any parseable
  graph, valid or not, for the cross-check.
- `lower`: `node/6`, `value/3` and `edge/6` facts, with the document atom
  checked; `cite` maps ids back to spans.
- `compare`: `cmp/4` facts by exact decimal comparison (integer part by
  length then bytes, fractions zero-padded), same unit only.
- `batch`: the `pgraph batch` JSON-lines protocol as pure functions.
- The `pgraph` executable: `verify`, `canon`, `lower`, `compare` and `batch`,
  each input read through a size cap.
- The test-only cargo feature `control-skip-v5`, the cross-check's negative
  control.
- Tests: the Python fixture ported (`tests/fixture.rs`), the executable
  (`tests/cli.rs`), the negative control in both builds (`tests/control.rs`)
  and unit tests. Line coverage is 98.5%.

### Not used

- `multi-directed-graph`, which the spec named as the graph store. Its
  `add_node` merges duplicate ids and its `add_edge` creates missing
  endpoints, which would hide V3 failures, and lowering and comparison are
  linear scans that need no adjacency index.
