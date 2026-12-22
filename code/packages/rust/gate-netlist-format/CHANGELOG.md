# Changelog — `gate-netlist-format`

## 0.3.0 — 2026-12-22

### Changed (VER31 F8: zero third-party runtime dependencies)

- **`serde` and `serde_json` are gone**, including as dev-dependencies. The
  JSON reader and writer are hand-written in the new `src/json.rs` over the
  in-repo, zero-dependency `coding_adventures_bounded_json` parser.
- **The wire format is unchanged** for every document the reader accepts, and
  for every hand-built netlist without float parameters. Compact and pretty
  output are byte-identical to the serde-era output (pinned by
  `tests/format_stability.rs` against golden files produced by the old code).
  As a one-off check before `serde` was removed, old and new `from_json` /
  `to_json` / `validate` were run side by side (old side: this crate at
  306682e50ca, serde 1.x) on about 8 million generated and mutated documents
  and produced the same accept/refuse decision and, for accepted documents, the
  same bytes. That harness was not committed and the old side no longer exists,
  so the run is not reproducible; it did not cover float writing or the
  strictness cases listed below, and the committed golden tests are the
  standing evidence.
- **Float parameters are no longer written.** `to_json` / `to_json_pretty`
  return `NetlistError::Json` for a float anywhere in a parameter (serde wrote
  `1e22` as `1e+22`, Rust writes `10000000000000000000000`, so there is no
  byte-identical spelling). No loadable document is affected: the reader and
  `validate` already refused floats. The `object_param` golden files held `2.5`
  and `1.0` inside the hand-built object parameter, so they were edited (not
  re-emitted by the old code, which is gone) to integers `2` and `7`; integer
  output is unchanged from serde, so the goldens still pin serde-era bytes. The
  writer also refuses a hand-built object parameter with a duplicate key.
- **Error positions.** A parse error reports a byte offset where the serde
  reader reported a line and column.
- **API changes** (every in-repo user was updated):
  - `Instance::parameters` is `HashMap<String, JsonValue>` (was
    `serde_json::Value`); `JsonValue`, `JsonNumber` and `JsonError` are
    re-exported from the crate root.
  - `Netlist::to_json` / `to_json_pretty` return `Result<String, NetlistError>`
    (was `serde_json::Error`); `NetlistError::Json` carries a `JsonError`.
  - The types no longer implement `Serialize` / `Deserialize`.
- **Deliberately stricter reader** (spec: gate-netlist-format.md, "The Rust JSON
  layer"): an integer beyond `u64`, a bare `-0` or a lone surrogate escape is
  refused anywhere in the document (the serde reader skipped them inside
  unknown fields), and a struct written as a JSON array is refused. Also
  deliberately refused now, each pinned by
  `deliberate_strictness_over_the_serde_reader`: an enum spelled as a
  single-key object (`"dir":{"input":null}`, `"level":{"mixed":null}`); a float
  outside the `f64` range (`"x":1e400`) in an ignored field; an integer below
  `i64::MIN` in an ignored field.
- **Reader memory is bounded by container count (CWE-770/400).** The
  hand-written reader builds a value tree before reading it, and each non-empty
  array or object is a heap allocation, so a 4 MiB document of nested arrays
  peaked at about 281 MB resident (the serde reader: 7 MB), over the 256 MB
  bar. The iterative pre-scan now counts arrays and objects and refuses more
  than the new `MAX_JSON_CONTAINERS` = 500,000 as `LimitExceeded` before the
  tree is built. Measured: the densest real 4 MiB document (3-pin instances
  from `to_json`) has 261,006 containers, so the cap has about 1.9x headroom;
  a document at the cap with 499,997 one-member objects costs about 132 MB of heap, and the costliest admitted shape found by review (arrays sized 2^k+1, so every `Vec` is about twice over-allocated) about 166 MB, under the 256 MB bound. New
  `tests/hostile_json_memory.rs` pins eight hostile shapes and the cap edge.
- **Fixed:** the pre-scan flagged the valid float `1e-0` as a bare `-0`
  because it did not check that the `-` follows `e`/`E`. Only a bare `-0` is
  refused now (`1e-0`, `1E-0`, `-0.5`, `0` are not).
- `check_limits` accepts a non-canonical `JsonNumber::UInteger` that fits `i64`
  as an integer parameter (the old reader's `is_i64()` meaning).

### Added

- `tests/format_stability.rs`: golden-byte tests (compact and pretty, every
  escape, sorted maps, extreme integers, hand-built object parameters) and
  hostile-input tests for the new reader (duplicate fields/keys, defaults vs
  `null`, wrong types, `u32` range, `-0`, lone surrogates, depth and size
  bombs, non-finite numbers and over-deep values on the write side).

### Removed

- The `serde_json` feature tripwire test (there is no third-party feature to
  flip); replaced by `amp_json_layer_keeps_parameter_objects_sorted_and_numbers_exact`.

## 0.2.0 — 2026-12-07

### Added

- **`Netlist::flatten()`** — inlines every user-module instance into the top
  module (bit-level port binding, `_`-joined hierarchical names with a
  deterministic `_N` suffix on clashes, flat netlist is the identity).
  New `NetlistError` variants: `UnknownTop`, `UnknownModule`, `Recursive`,
  `WidthMismatch`, `Malformed`.
- **Validator rules R8** (single driver per net bit, all-`TBUF` bus exempt),
  **R9** (read bits must be driven, error), **R10** (no combinational cycles,
  iterative Kahn + predecessor walk, flops/latches cut, hierarchy summarised;
  one cycle path reported) and **R13** (undriven OUTPUT port bit, warning).
- `tests/test_flatten_rules.rs` covering all of the above.

### Security

- Round 8 (security review): `MAX_MODULES` = 4 096, enforced as the `modules`
  map is read and in `check_limits`/`validate` before any per-module table is
  built (4 MB of `"1a2b":{}` was 360 000 empty modules, 108 MB resident, 315 MB
  peak in flatten/validate). Clash names are built with exact capacity; top
  ports, nets and instances are charged with the set slot and rounding like
  every other name. Observed capacity (byte budget binds before
  `MAX_FLAT_CELLS` for pin-heavy designs) is documented and pinned by a 50k-cell
  test; `MAX_FLAT_BYTES` unchanged.

- Round 7 (security review): a built-in copy's flat name is stored in the copy,
  in the used-names set and (on a clash) as a counter-map key, and a
  connection stores the resolved flat net name (possibly an ancestor's long
  net); both were charged once or by the wrong length (306-370 MB RSS from
  293 KB of JSON). `Names::unique` now reports the extra copy it keeps, the
  used-set entry is charged, connections are charged by the resolved name
  length, and the flat name is built with exact capacity. Net names are
  charged per stored copy. `hostile_memory.rs` adds both shapes (distinct and
  paired names, long parent net) and asserts counted heap and peak RSS (Linux)
  under 256 MB; `MAX_FLAT_BYTES` stays 128 MiB.

- Round 6 (security review): per-clone charges were about 3x too low because
  they ignored hashbrown buckets and malloc chunk rounding (poc6: 278 MB RSS).
  Now 192 B per parameter, 176 B per connection and 192 B per instance plus
  16-rounded payloads (`PARAM_BYTES`, `CONN_BYTES`, `INST_BYTES`), and
  `MAX_FLAT_BYTES` is 128 MiB so a 100 000-cell design still flattens. The
  `worst_case` example reports peak RSS (VmHWM) next to counted heap; all rows
  are under 256 MB RSS. Parameter error message shortened; test pins
  fail-closed numbers (`-0`, floats, big integers).

- Round 5 (security review): instance `parameters` are now `int (i64) | string
  (<= 256 bytes)` as the spec says, at most 64 per instance
  (`MAX_PARAMS_PER_INSTANCE`) and 100 000 per document (`MAX_PARAMS_TOTAL`);
  objects, arrays, floats, booleans and null are rejected by the strict parser
  and by `check_limits`. The public field type is still
  `HashMap<String, serde_json::Value>`, so dependents are unaffected.
  `flatten` charges `64 + key + value` bytes per cloned parameter (the old
  `json_size` undercharged nested values by 2-4x: 318 MB peak at 3.8 MB of
  input). `MAX_JSON_DEPTH` 24 -> 12. More invisible characters escaped
  (U+17B4-17B5, U+180B-180D, U+1680, U+205F, U+E0100-E01EF, U+1BCA0-1BCA3).
  New `tests/hostile_params.rs`, a parameter case in `hostile_memory.rs` and
  `worst_case`; README documents the remaining LOW findings.

- Round 4 (security review): R3 walks only a cell's input pins
  (`PinTable.inputs`; was all pins per instance, 20 G steps); `flatten`
  charges realistic memory (128 B per net, 24 B per bound bit, 64 B per scope
  entry, credited back at frame pop) so `MAX_FLAT_BYTES` bounds peak heap;
  summary output bases precomputed and `MAX_SUMMARY_PAIRS` checked while
  pushing; more invisible characters escaped (soft hyphen, variation
  selectors, Hangul/braille fillers, no-break and typographic spaces).
  **Default limits tightened** (about 10x any planned chip): `MAX_JSON_BYTES`
  4 MiB, `MAX_FLAT_CELLS` 100 000, `MAX_WIDTH` 4 096, `MAX_HIER_DEPTH` 64,
  `MAX_FLAT_BITS` 1 000 000, `MAX_TOTAL_BITS` 4 000 000, `MAX_FLAT_WORK`
  5 000 000, `MAX_FLAT_BYTES` 64 MiB, validate budgets scaled down. New
  `examples/worst_case.rs` and `tests/hostile_memory.rs`; README "Worst case
  at the limits" and "Known LOW findings".

- Round 3 (security review): `validate()` output is bounded -- per rule per
  module (`MAX_DIAGNOSTICS_PER_RULE`), globally (`MAX_DIAGNOSTICS`, errors and
  warnings budgeted separately), names clipped in messages, `check_limits`
  and `drivers_of` stop at the cap (`src/diag.rs`); R3 stops scanning at the
  cap. A child module's summary is indexed by (input port, output port), so an
  instance visits only the runs of pairs whose ports it connects, charged to
  the step budget. Cell pin tables are built once (`CellTable`) instead of
  cloned and linearly searched per instance. `flatten` descends iteratively
  (explicit frame stack): native stack use no longer depends on
  `MAX_HIER_DEPTH`, tested on a 64 KiB stack; `MAX_JSON_DEPTH` (24) bounds the
  JSON parser's recursion and parameter nesting. Audit-found: `flatten`
  charges nets that shadow a port and the hierarchical prefix copy.
  `sanitize_message` also escapes U+2028/2029, U+061C, U+2060..U+206F, U+180E,
  U+FFF9..FFFB and the tags block. `Direction` is now `Copy`. A test fails if
  serde_json's `preserve_order` or `arbitrary_precision` is enabled.
  Diagnostics order changed (R8-R13 now come out children-first). README has
  the loop/allocation audit table. New tests: `tests/hostile_amplifiers.rs`,
  64 KiB-stack tests in `tests/hostile_cwe674_recursion.rs`.
  Fixed: a module named like a built-in (`BUF`) was the built-in for
  validation but the user module for `flatten`; built-ins now win everywhere.
  New edge-case tests in `tests/hostile_edges.rs`.

- Hardened against hostile JSON: zero and oversized widths are rejected
  (`from_json`, `validate`, `flatten`) instead of panicking or allocating per
  bit; `flatten` has instance, bit and depth budgets (`MAX_FLAT_CELLS`,
  `MAX_FLAT_BITS`, `MAX_HIER_DEPTH`, `MAX_WIDTH`); `validate()` analyses
  modules once, children first and iteratively (no per-module re-flatten, no
  recursion). New `NetlistError::LimitExceeded`. Regression tests in
  `tests/test_limits.rs`.

- Round 2: `flatten` charges all work (`MAX_FLAT_WORK`), emitted bytes incl.
  cloned parameters (`MAX_FLAT_BYTES`); names are capped (`MAX_NAME_LEN`);
  `from_json` caps document size (`MAX_JSON_BYTES`); total declared bits are
  capped (`MAX_TOTAL_BITS`); validation analysis has whole-design budgets and
  frees summaries early.

- Weakness hardening (registry v2 matrix in the README): `forbid(unsafe_code)`,
  `required_capabilities.json` + analyzer BUILD steps + `effect_certificate.json`;
  attack tests `tests/hostile_*.rs`; diagnostics escape control/bidi characters
  and are capped at `MAX_MESSAGE_CHARS`; R11 is a linear iterative Tarjan pass;
  R7 uses hash lookups; `NetSlice::range` panics on spans over `MAX_WIDTH`;
  `NetSlice::width` saturates instead of truncating; an undriven child output
  no longer counts as driving the parent's net.

- `from_json` rejects duplicate keys in every map (module names, pin
  connections, parameter objects at any depth) with an escaped key name, closing
  a first-wins/last-wins interpretation conflict (CWE-436).

- `to_json`/`to_json_pretty` are deterministic: `modules`, `connections` and
  `parameters` are written with sorted keys (public `HashMap` field types
  unchanged), so the same netlist always yields the same bytes.

### Notes

- Severities follow the spec table: R9 error, R13 warning.
- `NetSlice::bits` is documented (spec) as little-endian: `bits[i]` is pin
  bit `i`. `NetSlice::range` still returns MSB-first; unchanged here.

## Unreleased — 2026-08-18

Brought under CI: the crate had no `BUILD` file, so nothing ever ran its tests
or linted it.

### Added

- **`BUILD` file — this crate is now built, tested and linted in CI.**

  This crate is a member of the `code/packages/rust` workspace, so it compiled
  whenever a sibling with a `BUILD` file pulled it in as a path dependency. But
  the build tool discovers work by scanning for `BUILD` files, so with none of
  its own it was never a package in its own right: its **test targets were never
  compiled, its assertions never ran, and `cargo clippy --all-targets -- -D
  warnings` never linted it**, on any platform. Adding `BUILD` puts it under the
  same per-package clippy gate and test run as every other watched Rust crate.

  The BUILD is the repo-standard one-liner, `cargo test -p gate-netlist-format -- --nocapture`,
  kept on a single line: the build tool runs each BUILD line as its own
  `sh -c`, so a backslash continuation would silently truncate the command.
  It was verified green locally first — clippy `-D warnings` clean and a full
  unfiltered `cargo test --no-fail-fast` passing — per the "expect to find
  existing breakage when you start watching a long-unwatched package" rule in
  `lessons.md`.

- **`README.md`** — where HNL sits in the synthesis pipeline, the
  GENERIC/STDCELL level split, the JSON schema, and why a connection is a
  bit-sliced `NetSlice` rather than a bare net name.
