# Changelog

## [0.1.1] — 2026-12-02

### Fixed

- **Active-low pin polarity.** HNL `DFF_R.R`, `DFF_S.S`, `DFF_RS.R/S` and `TBUF.OE` are active-high, but Sky130 `RESET_B`, `SET_B` and `TE_B` are active-low; the mapper only renamed pins, so mapped flops sat in reset permanently and tristate buffers drove exactly when they should float. `TechMapper.map()` now inserts an `inv_1` in front of every such pin, driven by the original net, shared per source net (one inverter for a reset net fanning out to many flops). Driven by the new `DEFAULT_INVERTED_PINS` table / `TechMapper.inverted_pins`.
- `XNOR3` output pin maps to Sky130 `X` (was `Y`; only `xnor2` uses `Y`).
- `push_bubbles` counted only inverters as readers, so it could cancel an INV-INV pair whose middle net also fed a flop or gate, and never re-pointed non-inverter consumers. It now counts all readers, rewires every consumer, never deletes the driver of a module port net, and handles chains.

### Added

- `MappingReport.polarity_inverters`; `cells_after` includes them.
- Tests: reference behavioural evaluation of generic vs mapped netlists for DFF_R / DFF_S / DFF_RS / TBUF over all inputs, fan-out sharing, name collisions, inverter cancellation against polarity inverters, Sky130 pin-name audit.

## [Unreleased]

### Changed

- Port test suite from `pytest` / `pytest-cov` to zero-dependency `coding_adventures_test_bootstrap` TAP v14 runner (`tests/test_mapper.py`).

## [0.1.0] — Unreleased

### Added
- `DEFAULT_MAP`: generic HNL cell type -> Sky130-style stdcell, with per-pin remap dict (e.g. HNL `Y` -> stdcell `X` for combinational outputs).
- `TechMapper(cell_map)`: rule-based mapper.
- `map_to_stdcell(netlist)`: convenience entrypoint with default mapping.
- `MappingReport`: cells_before/after, unmapped cell types list, bubbles_canceled, aoi_oai_folded counters.
- `push_bubbles(netlist)`: optimization that cancels adjacent INV-INV pairs and rewires upstream A directly to downstream Y.
- Maps the full HNL primitive set (BUF, NOT, AND2-4, OR2-4, NAND2-4, NOR2-4, XOR2-3, XNOR2-3, MUX2, DFF and variants, DLATCH, TBUF, CONST_0/1).

### Out of scope (v0.2.0)
- AOI/OAI folding (needs DAG covering).
- Drive-strength selection (needs load estimation).
- Multi-target mapping for different constraints.
- Sequential cell variants (scan, clock-gating).
