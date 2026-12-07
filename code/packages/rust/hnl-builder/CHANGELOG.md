# Changelog: `hnl-builder`

## 0.1.0 (2026-12-07)

Initial release (issues #21018, #20798; epic #20816).

### Security review round 3 (before first push)

Round 2 was re-reviewed and failed: the budgets were per module, pins were
under-priced and outputs were free, and `finish()` could return a netlist
`flatten()` refuses.  The accounting was redesigned rather than patched.

- HIGH-1 / HIGH-2: **one netlist-wide storage ledger.**  A single counter in
  the state shared by the top builder and every `define_module` child is
  charged, before the allocation, an estimate in bytes of everything stored:
  nets, ports, cells, instances, pin bits in both directions, names
  (`builder::cost` holds the prices).  Limit `Limits::max_stored_bytes`,
  default 112 MiB, ceiling `HARD_MAX_STORED_BYTES` 160 MiB.  The per-module
  pin budget is gone.  Reviewer shapes, before -> after (release, whole
  process incl. `finish()`): 4.9 M pins over 100-pin instances 7.4 s /
  2.30 GB accepted -> refused at instance 3 669, 0.02 s / 6 MB; over
  4 096-pin instances 20 s / 2.47 GB -> refused at instance 86, 0.02 s /
  8 MB; 12 modules x 99 000 cells 5.2 s / 966 MB -> refused in module 1,
  0.17 s / 93 MB; 40 modules x 100 000 empty instances 3.4 s / 893 MB ->
  refused in module 3, 0.24 s / 77 MB; 16 modules x 249 000 wires 3.2 s /
  317 MB -> refused in module 1, 0.05 s / 35 MB.
- HIGH-1 (part 3): an instance no longer clones a port-name `String` per
  pin.  Pins are 8-byte `(net, bit)` pairs; an instance holds an `Arc` of
  its module's port table and `InstOut` shares the same table.  Builder
  memory for 100 000 NOT cells before `finish()`: 39 MB -> 25 MB.
- MEDIUM: **`finish()` `Ok` implies `flatten()` `Ok`**, by running
  `flatten()` in `finish()` (after `validate()`), with a flat ledger in
  front of it so the run is bounded and the refusal is normally early and
  typed.  Each module records its flattened cells, net bits, steps, bytes
  and depth in the format's own units and `instance()` adds them to the
  parent: `TooManyCells`, `TooManyNets`, `TooMuchFlatWork`,
  `TooManyFlatBytes`, `HierarchyTooDeep`.  Limit `Limits::max_flat_bytes`,
  default 100 MiB, ceiling `MAX_FLAT_BYTES`.  Colliding flattened names are
  not modelled; a design that only fails because of them gets
  `BuildError::Unflattenable`.  Chain of 100 modules and the 245 000-wire
  leaf x 50: `Ok` then `flatten()` error -> refused in under 0.03 s.
- LOW-1: every caller-supplied string in an error is escaped on display,
  including the `what` label of `ZeroWidth`, `WidthTooLarge`,
  `WidthMismatch`; `output_bus` checks the name before the width.
- LOW-2: builder identities are `u64`, issued with `fetch_update` +
  `checked_add`; they never wrap, and exhaustion yields a builder that is
  born failed.
- INFO: `max_modules` counts the top module and modules still being defined
  (4 096 children + top is now `TooManyModules`, not `Invalid`); a panic
  inside a `define_module` closure restores the shared state and poisons
  the parent (`BuildError::Poisoned`); README says `hostile_release` is
  Linux-only.
- Tests: `tests/hostile_round3.rs` (32 tests, debug and release) including a
  replay of the format's flatten accounting compared against the builder's
  ledgers and 500 generated hierarchies asserting `finish().is_ok()` implies
  `flatten().is_ok()`; `tests/hostile_release.rs` and
  `examples/worst_case.rs` cover 36 full-size shapes, every reviewer probe
  among them.  Worst accepted shape with default limits: 0.69 s, 202 MB.
- Coverage: branches 96.6% (392/406), lines 99.3% (2001/2016).

**API changes (callers such as `ingot4-netlist` must adapt):**

- `Limits` gained `max_stored_bytes` and `max_flat_bytes`; struct literals
  need the new fields or `..Limits::DEFAULT`.
- `Limits::max_cells` now counts an instance as 1 + the cells of its module
  (as `flatten()` does); `max_nets` counts *flattened* net bits, so a
  child's bits count in every module that instantiates it; `max_modules`
  includes the top module.
- `BuildError` gained `TooMuchStorage { limit: usize }`,
  `TooMuchFlatWork { limit: u64 }`, `TooManyFlatBytes { limit: usize }`,
  `HierarchyTooDeep { limit }`, `Poisoned`, `Unflattenable(String)` and lost
  `TooManyPins`.  `Invalid` now stores the raw (clipped) message and escapes
  it on display.
- Removed `HARD_MAX_PINS`; added `HARD_MAX_STORED_BYTES`,
  `HARD_MAX_FLAT_BYTES`, `HARD_MAX_FLAT_WORK`, `Usage`,
  `NetlistBuilder::usage()`, and the public module `builder::cost`.
- `Sig` is 16 bytes (was 8): its owner id is a `u64`.
- `finish()` now also runs `flatten()`, so it costs more time and memory
  than before on large hierarchical designs (bounded: see the README table).
- A flat design of 100 000 cells is only accepted if the cells are small
  (NOT/BUF/DFF-sized).  About 70 800 MUX2 cells is the default maximum
  (90 687 with limits raised): this is `gate-netlist-format`'s 128 MiB
  flatten budget, not something this crate can lift.

### Security review round 2 (before first push)

Fixed (3 HIGH, 4 MEDIUM, 3 LOW, plus fail-closed `finish()`); every reviewer
proof-of-concept is now a regression test in `tests/hostile_review.rs`
(scaled) and `tests/hostile_release.rs` (full size, release only, via
`examples/worst_case.rs`).

- HIGH-1: cells created by `drive_output` (BUFs), by gathering a bus from
  several nets, and by instances (at least one cell each, or the module's
  flattened size) are now *charged*, not merely checked, and are part of each
  module's stored flattened size.
- HIGH-2: `max_nets` now counts net **bits**; instance outputs are charged
  before allocation.
- HIGH-3: a shared net-bit budget over all modules (`MAX_TOTAL_BITS`, 4 M); an
  instance-pin budget (`MAX_FLAT_WORK`, 5 M); `max_modules` clamped to
  `MAX_MODULES`.
- MEDIUM-4: `instance()` prices the request and refuses surplus connections
  before matching; ports are matched with one hash map (no `ports.clone()`;
  ports are shared `Arc`s).  99 000-port instance: 19.5 s -> 0.4 s.
- MEDIUM-5: `Sig` carries a builder identity; in-range foreign signals and
  `placeholder()` are rejected with `ForeignSignal`.
- MEDIUM-6: a module may not take the name of the top module or of an
  enclosing module under definition; an insert never overwrites.
- MEDIUM-7: module and top names equal to built-in cell types are refused
  (`ReservedName`).
- `Limits::DEFAULT.max_nets` is 250 000 net bits (2.5 x `MAX_FLAT_CELLS`,
  about 10x the largest planned chip), tighter than the format's
  `MAX_FLAT_BITS`; `HARD_MAX_NETS` stays at the format's 1 000 000.  Raising
  `max_nets` to the ceiling costs about 300 MB at `finish()` (mostly the
  format's `validate()`); the default shapes all stay within 2 s and 256 MB.
  The raised shape is pinned by its own release test.
- L1: composed names obey `max_name_len`.  L2: `max_name_len`,
  `max_modules`, `max_module_depth`, and now also `max_width`, `max_cells` and
  `max_nets` are clamped to the format constants (the `HARD_MAX_*` values are
  now those constants).  L3: replacing the child builder inside a
  `define_module` closure is detected.
- `finish()` runs the format's `validate()` and returns
  `BuildError::Invalid` if it reports anything.
- Memory: generated wire names are no longer stored in a hash set (the last
  `_` splits a name back into hint and counter, so they are unique by
  construction); wire names are moved, not copied, into the module.

Source-compatibility notes for dependents (`ingot4-netlist`):

- `BuildError` gained variants `ReservedName`, `TooManyTotalBits`,
  `TooManyPins`, `Invalid` (an exhaustive `match` needs a new arm).
- New public constants `HARD_MAX_TOTAL_BITS`, `HARD_MAX_PINS`;
  `HARD_MAX_WIDTH`/`HARD_MAX_NETS`/`HARD_MAX_CELLS` now equal the format's
  `MAX_WIDTH`/`MAX_FLAT_BITS`/`MAX_FLAT_CELLS`.
- `Limits` keeps its six fields; `max_nets` now means net bits.  Circuits
  that were accepted because of old generous limits (width above 4 096,
  more than 100 000 cells, ...) are now refused, as the format would.
- `Sig` is still `Copy + Eq + Hash`; a `Sig` is valid only in the builder
  that made it (it always was; this is now enforced).
- Output BUFs and gather BUFs now count against `max_cells`; an instance
  counts for at least one cell.
- `finish()` can return `Invalid` for netlists that previously came back
  `Ok` but were not valid HNL (a cell driving an input port, two drivers).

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
- Instrumented run after review round 2 (`-C instrument-coverage -Z coverage-options=branch`,
  command in README): branch coverage 96.3% (341/354), line 98.8% (1615/1635);
  after round 3: 96.6% (392/406) and 99.3% (2001/2016).  Added `tests/test_branches.rs`, `tests/test_names.rs`.

### Findings about dependencies (not fixed here)

- `NetSlice::range(msb, lsb)` returns MSB-first bits, contradicting the spec's
  `bits[i]` = pin bit `i`; this crate never uses it.
- `Netlist` uses `HashMap`s for modules and pin connections, so `to_json()` key
  order is not stable between processes; determinism checks compare through
  `serde_json::Value`.
- The JSON reader accepts a zero-width port (serde bypasses the `Port::new`
  assertion).
