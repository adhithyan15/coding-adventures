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

