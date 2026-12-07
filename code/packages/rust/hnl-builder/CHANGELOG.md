# Changelog: `hnl-builder`

## 0.1.0 (2026-12-07)

Initial release (issues #21018, #20798; epic #20816).

### Changed (before first push)

- `Limits::DEFAULT` takes `max_width`, `max_cells` and `max_nets` from the
  `gate-netlist-format` constants `MAX_WIDTH` (4,096), `MAX_FLAT_CELLS`
  (100,000) and `MAX_FLAT_BITS` (1,000,000). Anything the builder accepts by
  default can then be validated and flattened by the format.
- A test pins that the hardened format reader refuses a zero-width port.

### Added

- `NetlistBuilder`: ports, wires, all built-in single-output cells, n-ary
  AND/OR/XOR/NAND/NOR/XNOR trees, `mux`/`mux_bus`, shared constants,
  `dff`/`dff_r`/`reg_we` with pre-allocated Q (`*_into`) for feedback,
  sub-modules (`define_module`, `instance`, `out_bus`, `out_sig`) and
  `finish()` which renames driver wires to output-port bits and inserts `BUF`
  only when needed.  Names are deterministic (`{hint}_{n}`).
- `datapath`: half/full/ripple adders, incrementer, decrementer, subtractor,
  equality, zero detect, equals-constant, mux tree, decoder, register, register
  file (N regs x W bits, multi-port), up-counter with load/enable/reset, LIFO
  stack (any depth, wraparound pointer).  Each as inline, module and instance
  form.
- Error model: the builder never panics on caller-supplied sizes, names or
  signals; it records the first `BuildError` and `finish()` returns it.
  `Limits` (width 65 536, flattened cells 1 000 000, nets, modules, nesting
  depth 32, name length 128) with hard ceilings; all caps are checked before
  allocation, size arithmetic is checked, hierarchy amplification is counted.
- `#![forbid(unsafe_code)]`, no-capability `required_capabilities.json`,
  generated `src/capabilities.rs`, committed `effect_certificate.json`
  (analyzer `--dir`, `--check-module`, `--verify-cert` in BUILD).
- Tests: arithmetic/select/sequential blocks vs integer reference models
  (exhaustive or 10 000+ seeded vectors; 10 000 cycles x 64 lanes), hierarchical
  == inline == flattened, seeded property tests, end-to-end integration
  (flatten, validate, JSON round trip, simulate), and `hostile_*` attack tests
  per weakness class including a seeded no-panic call-sequence fuzz.
- README weakness matrix (registry v2) and quality-gate table.

### Measured

- Line coverage (tarpaulin 0.37 LLVM engine, `hnl-builder/src/*`): >= 95%,
  gated in BUILD.
- Instrumented run (`-C instrument-coverage -Z coverage-options=branch`,
  command in README): branch coverage 97.0% (291/300), line 98.9%
  (1477/1493).  Added `tests/test_branches.rs` for defensive paths.

### Findings about dependencies (not fixed here)

- `NetSlice::range(msb, lsb)` returns MSB-first bits, contradicting the spec's
  `bits[i]` = pin bit `i`; this crate never uses it.
- `Netlist` uses `HashMap`s for modules and pin connections, so `to_json()` key
  order is not stable between processes; determinism checks compare through
  `serde_json::Value`.
- The JSON reader accepts a zero-width port (serde bypasses the `Port::new`
  assertion).
