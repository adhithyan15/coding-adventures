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

