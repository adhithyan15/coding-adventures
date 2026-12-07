# Changelog — `gate-netlist-format`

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
