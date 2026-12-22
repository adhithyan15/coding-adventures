# Changelog — `hdl-ir`

## 0.2.0 — 2026-12-22

### Changed (VER31 F8: zero third-party runtime dependencies)

- **`serde` and `serde_json` are gone**, including as dev-dependencies. The
  JSON reader and writer are hand-written (`src/codec.rs`, `src/json.rs`) over
  the in-repo, zero-dependency `coding_adventures_bounded_json` parser.
- **The text written is unchanged** apart from map order: `modules`,
  `libraries`, `connections` and `parameters` are now written with sorted keys
  (0.1.0 used `HashMap` order, which varied between runs).
  `tests/format_stability.rs` pins compact and pretty output against files
  captured from the 0.1.0 code.
- As a one-off local run before `serde` was removed, the old and new code were
  run side by side: every `Hir` the tests of this crate and its dependents
  construct; float formatting compared on over 300 million bit patterns; and
  about 1.9 million generated and damaged documents. No difference was found
  beyond the reader changes below. None of these figures can be reproduced from
  the repository: the harness needed the old crate and was not committed. The
  standing evidence is the golden tests and the float vectors in `src/json.rs`.

### API breaks

- The HIR types no longer implement `serde::Serialize` / `Deserialize`. Use
  `Hir::to_json` / `Hir::from_json`; there is no per-node serialisation.
- `Hir::to_json` / `to_json_pretty` return `Result<String, hdl_ir::JsonError>`
  and `HirError::Json` carries a `JsonError` (was `serde_json::Error`). Line and
  column are replaced by a byte offset in syntax errors.

### Reader behaviour

- New limits: 16 MiB, 200,000 arrays and objects, 1,000,000 commas. Lists and
  maps are not pre-sized from element counts, so a refused document costs no
  more memory than an accepted one of its size.
- The nesting limit is 127, as `serde_json`'s was for HIR nodes, but it now
  applies everywhere. 0.1.0 did not limit depth inside unknown members of plain
  (untagged) structs: `{"top":"t","x":[[[...]]]}` with 200 arrays was
  accepted and is now refused (at most 126 fit under the top object).
- Now refused: a repeated key in a map (0.1.0 kept the last); a struct or
  tagged node spelled as an array; an enum spelled as an object; a variant
  index instead of a `kind` string; a bare `-0`; an integer outside
  `i64::MIN..=u64::MAX`, including as a literal value (0.1.0 read
  `18446744073709551616` as a `Float`); and, even in ignored members, such an
  integer, a number that overflows a double, or a lone surrogate escape.
- Float literals are read correctly rounded. 0.1.0 (without `serde_json`'s
  `float_roundtrip` feature) could be one unit in the last place out.
