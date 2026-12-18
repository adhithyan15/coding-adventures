# Changelog: `brick-models`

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
