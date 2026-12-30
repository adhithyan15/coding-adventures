# Changelog: `brick-models`

## Unreleased (B2, #21578)

- `rom_model::RomModel` (the model of the `rom-cut`), `rom_image` (`RomImageModel`, three wrong
  variants) and `read_reg` (`ReadRegModel`, three wrong variants, `ReadRegCell`).
- Bounds are total: `RomModel::new` returns an error; widths outside 1 to 16 are refused with
  release-mode asserts.

## Unreleased (B4, #21580)

- Models of `port-latch`, `input-sync` and `gpio`, each with its wrong variants and a third
  behavioural oracle.
- The three refuse (release-mode `assert!`) a width outside 1 to 16 instead of computing a wrapped
  mask.

## 0.1.0

- New crate (ING05 K3, #21571): the independent models of the brick kit.
- `models::ripple_adder`: `AdderModel`, `Fault` (none, carry-in inverted, carry-out dropped),
  `native(w)`, `FILES`, widths 1..=32.
- Generated `models/mod.rs` index (`merge=union` in `.gitattributes`).
- Depends on `hw-proof` only; effect certificate committed.

## 0.1.1 (K3 review round)

- README says `checked`, not `proved`; documents what the conformance scan binds (the listed model
  text is the file on disk; no hidden imports).

## 0.1.2 (K3 fix rounds 2 and 3)

- No source change. `brick-proofs conform` now pins the layout of this crate (`model-crate-layout`):
  `src/lib.rs` is exactly `#![forbid(unsafe_code)] pub mod capabilities; pub mod models;`, the
  manifest has no `[lib]`, `[[bin]]`, `build` or non-path dependency, and `src/` holds only
  `lib.rs`, `capabilities.rs` and `models/`. Model files may not use macros (`macro_rules`, `$`).
- Round 3: `conform` reads this manifest header by header (tables allow-listed to `package`,
  `dependencies`, `dev-dependencies`, `lints`), refuses a `build.rs` at the crate root and requires
  `src` and `src/models` to be real directories.

## Unreleased (B14, #21575)

- `models::vga_timing`: `VgaModel`, `Fault` (five sabotages), `Params`/`Axis`, `native(p)`, the state
  machine (`machine_pins`, `machine_next`), the closed form (`frame_pins`, `shape`),
  `check_sequence`, `VgaRst`, `VgaInRange`, `FILES`.  New `tests/test_vga_timing.rs`.

### B14 round 2

- `frame_pins` is written from the raw lengths (no `Axis` helper); `check_sequence` also reads the
  front porch, sync length, back porch and picture length off the machine's waveform on both axes
  (`AxisTrace`); `Fault::OutOfRangeNoWrap`; `Fault::LineEndEarly` now raises `line_end` one clock
  early and not on the last clock; `debug_assert!(p.check().is_ok())` at the public entry points.

## Unreleased (B1a, #21576)

- New model files, one per brick, each with its `BvDomain` form, a plain-integer `native` form written
  in a different style from the builder, a `Fault` enum of two model sabotages and `FILES`:
  `full_adder`, `incrementer`, `decrementer`, `subtractor`, `equal`, `is_zero`, `mux_tree` (powers of
  two only), `decoder`.  New `tests/test_comb_models.rs` (every input of small sizes, native against
  `BvDomain`, every fault observable).  The effect certificate is regenerated.

### B1a round 2

- `incrementer` model is `a - (0 - cin)` in `w + 1` bits and `decoder` is a pair of unsigned comparisons
  per output: the first versions made the SAT miter collapse (`constant-fold`).  Independence wording of
  `subtractor` and `full_adder` now says: source level plus the native enumeration.  Literal vectors and
  a mux model test at (8, 2) in `tests/test_comb_models.rs`.
