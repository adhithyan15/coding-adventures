# Changelog

All notable changes to this package will be documented in this file.

## [Unreleased] - 2026-12-18

ADJ-PROVENANCE-GRAPH PG-1.1: Section nodes, made with the Python reference in
the same change (spec 10.2).

### Added

- `model::PG_KINDS` gains `NodeKind::Section`, after `Document` (as in
  `pg.KINDS`). A Section is structural, like a Sentence: it carries a span
  (its field's bytes, not the header line) but is not a mention, word or
  value kind, so V2 does not test it and V9 does not count it as covering
  bytes. A PG Section's span covers the field's content, where the IR's own
  docs describe `Section` spans as covering meta-text.
- `verify::may_contain`, V4's containment table: Document → Section,
  Sentence, Entity, Discarded; Section → Sentence; Sentence → mentions.
- V4: a graph with any Section fails for each Sentence directly under the
  Document (sections throughout or not at all).
- V4: `verify::overlapping_sections` refuses Section spans that overlap a
  span of another Section. One sort by `(start, end, node index)` and one
  sweep, O(S log S), exact on whether an overlap exists; the per-check
  message cap bounds the report. The Python reference returns the same
  items.
- `tests/sections.rs` (12 tests): a sectioned fixture in the ADJ110 5.3
  layout, one negative control per Section rule, the sweep table and 20,000
  overlapping Sections in one sort.

### Unchanged

- Lowering: a Section is a `node/6` fact with its type and its `Contains`
  edges are `edge/6` facts, as for a Sentence. Graphs without Sections verify,
  serialize and lower exactly as before.
- The PG-3 cross-check, rerun with sectioned documents and seven Section
  mutation classes: Rust agrees with Python on 24,012 of 24,012 graphs, and
  the `control-skip-v5` build disagrees on 1,242. Line coverage stays 98.5%.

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

### Security (the PG-3 security review)

Each item has a negative test.

- Lowering re-checks every token it writes against its slot's whitelist:
  `lower`, `lower_value`, `lower_rel` (which now returns a `Result`) and
  `compare::lower_cmp`. It no longer trusts V5 or the other checks. Ids are
  checked before the canonical sort, which can therefore no longer panic.
  `AtomError` gained an `expected` field naming the whitelist. New `node_id`.
- The `control-skip-v5` build refuses `canon`, `lower` and `compare` with exit status
  2. It marks every report, batch and error line with
  `"control_build": true`. `BUILD` and `BUILD_windows` run its test in its own
  target directory, `target/pg3-control`.
- `Schema::new` caps:
  - type words at 4,096 (`MAX_TYPE_WORDS`);
  - relations at 1,024 (`MAX_RELATIONS`);
  - relation pairs at 65,536 (`MAX_RELATION_PAIRS`);
  - functional groups at 64 (`MAX_FUNCTIONAL_GROUPS`).

  It refuses empty, repeated or overlapping functional groups. New
  `Schema::functional_group`. V5's single-valued check is one walk over the
  edges, and its failures come out in the same order.
- `check_graph` keeps at most 64 messages per check
  (`MAX_MESSAGES_PER_CHECK`) and then one summary message. Codes and the V9
  measure stay exact.
- `batch_line` checks the document and graph sizes before it decodes hex or
  copies the graph. The answer is the full path's. New
  `verify::{document_too_big, graph_too_big, rewrite}`, and `Report::failed`
  is now public.
- `covered_bytes` is crate-private and sums in `i128`.
- `src/bin/pgraph.rs` has `#![forbid(unsafe_code)]`.

### Not used

- `multi-directed-graph`, which the spec named as the graph store. Its
  `add_node` merges duplicate ids and its `add_edge` creates missing
  endpoints, which would hide V3 failures, and lowering and comparison are
  linear scans that need no adjacency index.
