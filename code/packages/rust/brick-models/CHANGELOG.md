# Changelog: `brick-models`

## Unreleased (B5, #21581)

- `table_decode` (three property forms, four wrong variants, a sorted-interval `native`), listed by
  `port_decoder` and `mmio_decoder`.

## Unreleased (B-cbus, #23301)

- `cbus4` (`MonitorModel`, six wrong variants, `MonitorRst`, `native`).

## Unreleased (B6 security review)

- `timer` model: `MAX_CNT_W` and `MAX_PRE_W` are 10, matching the brick.

## Unreleased (B6, #21582)

- `timer` (`TimerModel`, nine wrong variants, `TimerRst`, `native`, the countdown oracle
  `TimerOracle`, the closed form `closed_count` and the free-running check `check_free_running`).
- `clock_enable_div` (`DivModel`, five wrong variants, `DivRst`, `DivInRange`, `native`, the
  timestamp oracle `DivOracle`, the closed form `closed_tick` and `check_held_divisors`).
- Out-of-range parameters are refused with release-mode asserts and checked shifts.

## Unreleased (B9, #21584)

- `reset_sync` (`ResetModel`, five wrong variants, `ResetRst`, `native`, and the closed form
  `released` as third oracle).  Stages 2 to 8; anything else is refused with release-mode asserts.
- `reset_sync` doc comment: the proposed id `gate.reset.recovery-removal-met` is cited and the
  proposed ids are marked as such.  No behaviour change; the model-file digest changes.

## Unreleased (B2 and B4 security review)

- **Behaviour change.** `LatchCell::clock`, and likewise the `port-latch`, `input-sync`, `gpio` and
  `read-reg` models and `ReadRegCell`, panic for a width outside 1 to 16. A width of 0 used to
  return silently.
- `vga_timing`: the parameter checks of `machine_pins`, `machine_next`, `native`, `frame_pins`,
  `shape`, `VgaModel` (`new`, `wrong`, `eval`) and `VgaInRange` are now release-mode `assert!`
  (they were `debug_assert!`). All of them guard parameter ranges.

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
