# Changelog: `hnl-builder`

## 0.2.0

### Added: `NetlistBuilder::define_once` (#23056)

`define_once(name, build)` defines a module once.  When the name is taken, `build` runs in an empty
builder with the caller's limits and every module it makes is compared, body for body, with the one
of that name; a difference is `BuildError::ModuleExists`, and a failure of that reference build is
recorded too.  Blocks use it instead of `if !has_module(name)`, which reuses whatever circuit
claimed the name first.

Reuse is bounded and guarded:

- **Reuse work is charged.**  What a reference build stores is added to a meter shared by the whole
  netlist and capped at `Limits::max_reuse_bytes()` (four times `max_stored_bytes`); the references
  alive at once may hold at most `max_stored_bytes`.  Past either, `BuildError::TooMuchReuseWork`.
  Behaviour change: a loop of very many requests for a taken name (about 1 200 rounds of the four
  Ingot-4 helpers at the defaults) is now refused.  The netlist's own ledgers, `usage()` and every
  emitted netlist are unchanged.
- **No recursion.**  A `define_once` or `define_module` closure that asks for a name whose
  definition is in progress is `BuildError::RecursiveDefinition` (it used to overflow the stack),
  and definitions nest at most `max_module_depth` deep.  The names are tracked per builder and per
  thread, so replacing the builder (`*b = NetlistBuilder::new(..)`) does not escape either check.
  Behaviour change: a builder created inside a closure cannot use a module name that is being
  defined around it.
- **Builders a build creates for itself are metered.**  While a `define_once` runs on a thread, a
  new `NetlistBuilder` charges what it stores to that netlist's reuse meter.  The bound is on
  charged builder work only; other computation, and builders on threads the closure starts, are
  outside it.
- **The reference stands where the caller stands** (module name, ancestors, depth), so
  `DuplicateName` and `ModuleDepth` apply to it as to a first build.
- **The reference can instantiate earlier modules.**  It looks them up in the caller's netlist
  (shared, not copied), so reusing a block that instantiates a module defined before it no longer
  fails with `UnknownModule`.  Only the modules `build` creates are compared; other modules in the
  builder are kept.
- **A build that replaces its builder** is `BadParameter`, on a first build as on a reuse.
- **A build that panics poisons the builder** (`BuildError::Poisoned`), as a `define_module`
  closure does.  The builder keeps the modules it had.

Limitations:

- **The names in progress are per thread, not per netlist.**  A side builder created inside a
  closure cannot `define_once` or `define_module` a name whose definition is in progress around it,
  although it is another netlist, and the `define_once` nesting limit counts across netlists.
- **Side netlists are charged.**  Everything a builder created inside a `define_once` closure stores
  goes to the reuse meter, so a large side netlist can get `TooMuchReuseWork` with no reuse at all.

### Fixed: a nested reuse accepted a module that a first build refuses (#23056)

A soundness bug that predates this round of changes.  A `define_once` run inside a reuse build
compared its modules only with those of the build around it, not with the netlist's.  A module that
the netlist already held with another body (say `x` as a buffer, built here as an inverter) was
silently dropped and the reuse succeeded, where a first build reports `ModuleExists("x")`.  Every
reference now compares with the modules of all the builders around it.  No netlist that was built
changes: only the error is new.

### Breaking: `BuildError`

`BuildError` gained `TooMuchReuseWork` and `RecursiveDefinition` and is now `#[non_exhaustive]`:
a `match` on it outside this crate needs a wildcard arm.  Both the new variants and the attribute
are visible to SemVer.

## Unreleased

### Added: `NetlistBuilder::module` (ING05 B9, #21584)

`module(name)` returns the body of a defined module, so a block that reuses a module by name can
check that it is the circuit it expects (`hnl-bricks-io`'s `reset_sync_module` does).

### Changed: the `datapath` module moved out (ING05 slice K2)

`hnl_builder::datapath` is deleted; this crate keeps only `NetlistBuilder` and the core builder API.  The
files moved whole, with no edit to any function body (only `use` paths changed), so every module name and
every netlist hash is unchanged.  There is no shim and no re-export: the old path simply stopped existing.

- `datapath/arith.rs`, `datapath/select.rs`, `clog2`, `MAX_DECODER_BITS` and `MAX_PORTS` (from
  `datapath/mod.rs`) are now the crate `hnl-bricks-comb`.
- `datapath/seq.rs` (registers, register files, up-counters, stacks) is now the crate `hnl-bricks-mem`,
  which depends on `hnl-bricks-comb`.
- Tests that exercise those blocks moved with them: `test_arith`, `test_select` to `hnl-bricks-comb`;
  `test_seq`, `test_props`, `test_integration`, `hostile_arith`, `hostile_fuzz`, `hostile_release` and the
  `cell_counts` and `worst_case` examples to `hnl-bricks-mem`.  The datapath-using tests inside
  `hostile_input`, `hostile_resource` and `test_branches` were split out into files of the same name in
  `hnl-bricks-mem/tests`; the builder-only tests stay here.
- `test_builder::feedback_via_preallocated_q` now writes its incrementer out of XOR and AND gates (this crate
  cannot depend on the brick crates); the original form is `hnl-bricks-mem/tests/test_feedback.rs`.
- New `tests/test_core_workloads.rs` restores builder-level coverage with workloads written from plain gates
  (4096-bit ripple and 4095-deep mux chain built iteratively, cell and net budget exhaustion, module reuse,
  hierarchical vs flattened vs JSON round trip simulating identically).
- The crate description and the README no longer list the datapath blocks.

## 0.1.0 (2026-12-07)

Initial release (issues #21018, #20798; epic #20816).

### CI toolchain fixes

- `tests/hostile_release.rs` found the `worst_case` example by climbing exactly two directories from the
  test binary. Cargo 1.100's build-dir layout (used on CI) puts test binaries in
  `release/build/hnl-builder/<hash>/out/`, so the release envelope tests could not start there. The test now
  walks up to the first ancestor holding `examples/worst_case`, which both layouts reach.
- `issue_id` used `AtomicU64::fetch_update`, deprecated in newer toolchains (and `-D warnings` makes that a
  clippy error), while its replacement `try_update` is missing from older ones. It is now a hand-written
  compare-and-swap loop with the same never-wraps rule; the existing exhaustion unit test still covers it.

### Pre-push security review: one HIGH fixed

- `regfile_inst` looped `0..cfg.read_ports` over the caller's count even after `regfile_check` refused the
  shape: `read_ports = usize::MAX` panicked (capacity overflow) and `1 << 40` aborted on allocation. A refused
  shape, or an already failed builder, now returns no outputs before any loop (as `out_bus` does).
  `mux_tree_inst` gets the same early return (LOW: per-input names were built on a refused shape).
  Test: `a_refused_regfile_instance_does_no_work_for_its_read_port_count`.
- The re-review found a second path: `regfile_check` runs only when the derived module name is new, so a decoy
  module of that name skipped it. `regfile_inst` now bounds `read_ports` and `write_ports` by `MAX_PORTS` itself,
  before `regfile_module`. Test: `a_decoy_module_with_the_regfile_name_does_not_skip_the_port_bound`.

### Fourth security review: passed, two LOWs fixed (before first push)

The fourth review found nothing at MEDIUM or above.  Of its findings:

- **LOW-1 fixed (CWE-400, flat ledger).**  While `flatten()` expands an
  instance of a user module it holds a sorted pin-name list, a `resolved`
  table and one bit list per connection, next to the child's scope.  R
  priced only the scope, so one instance with 58 600 ports flattened in
  28.4 MB against a 19.2 MB charge (1.5 times).  `FlatAcc::inst` now
  prices all three.  R also gains a fixed `FLATTEN_BASE` of 16 KiB: on
  one-cell designs `flatten()` really allocates about 18 KiB whatever the
  design, which the per-item model did not cover.
- **New test `tests/flat_ledger_alloc.rs`.**  A counting global allocator
  measures the real peak of `flatten()` on many-port instances, flat NOT
  chains and deep hierarchies (1 to 20 000 items), then checks that a flat
  limit one byte below that peak is refused.  It failed before the fix
  (`many_ports(1)`: 18 560 bytes real, accepted at 18 559).  It runs in
  debug and in the release BUILD line.  Resident-set figures could not
  do this job: `flatten()` reuses freed but resident memory, so `VmHWM`
  moved by 1 MB where 28 MB were allocated.
- **INFO-1 fixed.**  `raised()` in `examples/worst_case.rs` now raises
  `max_name_len` (to 256) and `max_module_depth` (to 64) as well, so the
  "every limit raised" figures really raise every limit.
- **LOW-2 not fixed, documented.**  `validate()` builds a graph of the
  combinational summary edges of every instance, which the storage
  ledger prices at 12 B per pin bit; a design built for it reached
  21 MB against a 1.35 MB check charge.  The format caps it
  (`MAX_EDGES`, `MAX_TOTAL_PAIRS`) at about 20 to 30 MB, it is freed
  before `flatten()` starts, and adding it to the worst combined design
  left the peak unchanged.  The README counts it against the bar.
- **Boundary moved.**  The largest flat MUX2 chain at default limits is
  now 70 031 cells (70 032 refused), down from 70 044, because of the base
  cost.

### Third security review: the two byte ledgers under-counted (before first push)

(The section below, "round 3", is the rework that answered the second
review; this one answers the third.)  One MEDIUM, CWE-400: both ledgers
charged less than was really used, and nothing had measured them together.

- **Storage ledger, 11 to 16% under.**  The prices were payload sizes: a
  one-byte name was charged 16 bytes and a connection an average map entry.
  Really, every separate heap block is at least 32 bytes and an instance's
  `connections` map is at least a four-bucket, 320-byte table.  199 650
  one-port instances used 1.12 times their charge, 205 200 `CONST_0` cells
  on one net 1.16 times.  `builder::cost` is now an allocation model:
  `chunk` (heap block), `table` (hash table at its real size), `grown`
  (growing table at its worst moment), record sizes from `size_of`, and
  three figures per stored thing (netlist, builder, `validate()`) compared
  as `netlist + max(build, check)`.  The counter entries behind generated
  names (`{hint}_{n}`, clashing cell names) are charged too.  The vectors of
  the emitted module are reserved at their exact size (the instance vector
  used to be grown by doubling: 180 000 slots for 90 001 instances).
  After: the same fillers are at 0.77 and 0.79 of their charge, and the
  densest shapes found (ten 101-byte pin names per instance; 100-byte wire
  and cell names) at 0.97 and 0.93, whole process against bytes charged.
- **Flat ledger, 21% under for colliding names.**  Each flattened name that
  collides costs the format one more name-set entry and one more copy of
  the name; the builder did not model collisions and relied on slack.  The
  flat figure is now the larger of two estimates: the format's charge with
  **every** prefixed name assumed to collide, and a model of what
  `flatten()` really allocates (result vectors, name tables, clash
  counters, scopes).  `gate-netlist-format` is not changed.
- **The two ledgers add up.**  Reviewer's combined shape (storage filled
  with one-port instances, flat ledger with colliding leaves under towers
  of long names), release, whole process:

  | limits | before | after |
  |---|---|---|
  | default: `inst1 199030 clashdeep 246` | accepted, 0.48 s, 259 200 KiB | refused `TooMuchStorage` at instance 132 535, 0.12 s, 88 436 KiB |
  | every ceiling: `inst1 284500 clashdeep 258` | accepted, 0.57 s, 317 696 KiB | refused `TooMuchStorage` at instance 142 003, 0.12 s, 95 120 KiB |
  | `inst1 199650` alone, real / charged | 1.116 | 0.753 (refused at 132 535) |
  | `constsame 205200` alone, real / charged | 1.156 | 0.772 (refused at 134 979) |

  The worst combination the builder now **accepts**, with both ledgers on
  their accept boundary (`worst_case combined_worst`): 0.66 s, 214 184 KiB
  (209 MiB) at the defaults; 0.56 s, 228 640 KiB (223 MiB) with every limit
  at its ceiling.  `hostile_release` binds the defaults at 230 MiB and the
  ceilings at 256 MiB, and asserts that one more filler instance or one
  more colliding pair is refused.
- INFO: the README called cells, bits and steps "exact"; they are upper
  bounds (`drive_output` charges a `BUF` and five steps even if a rename is
  emitted; the top module's ports count as flat bits).  Wording corrected.
- INFO: names in error text were shown with `{:?}`, which leaves invisible
  "printable" characters (U+3164, U+115F, U+2800) unescaped.  Names now go
  through the same printable-ASCII filter as labels.
- INFO: a failed builder still copied caller input (`kind.to_lowercase()`
  before the check in `cell`, `xs.to_vec()` in the reductions).  The failed
  flag is now tested first.
- `cost::chunk`, `cost::table` and `cost::grown` saturate on absurd
  arguments instead of overflowing (found by the new test while writing
  it).

#### API changes in this round

- `Limits::DEFAULT.max_flat_bytes`: 100 MiB -> **120 MiB**, and the figure
  compared with it changed meaning (larger of the format's charge with
  collisions assumed, and the real-allocation estimate).  Hierarchical
  designs are charged up to about twice what they were; flat ones about
  12% more.
- `HARD_MAX_STORED_BYTES`: 160 MiB -> **120 MiB**.
  `Limits::DEFAULT.max_stored_bytes` stays 112 MiB, but everything is
  priced higher, so less fits: the largest single instance is 130 371
  ports (150 000 used to fit), the largest flat MUX2 chain 70 031 cells
  (was 70 849), 300 instances fed by 4 096 one-bit nets are refused with
  `TooMuchStorage` (was `TooManyCells`).
- `builder::cost`: **removed** `PORT`, `BUILD_NET`, `BUILD_ITEM`,
  `PIN_BIT`; **added** `fn chunk`, `fn table`, `fn grown`, `fn check_net`,
  `NET_REC`, `PORT_REC`, `INST_REC`, `CONN_SLOT`, `CHECK_NET`, `CHECK_BIT`,
  `CHECK_PIN`, `CHECK_RECORD`, `DRIVE`, `CLASH_SUFFIX`; `MODULE`, `NET`,
  `SET_SLOT`, `INST`, `CONN`, `BIT`, `ENTRY`, `COUNTER_DIGITS` are
  unchanged.
- `Usage`: new field `netlist_bytes` (code that builds or destructures a
  `Usage` literally must add it).  `stored_bytes` and `flat_bytes` are
  larger for the same design.
- `BuildError` is unchanged.  Its `Display` output is unchanged for ASCII
  names; non-ASCII characters in names now appear as `\u{..}`.
- `cell()` with an unknown kind returns the placeholder without creating a
  wire first; `cell`, `and_n`, `or_n`, `xor_n` on a failed builder return
  the placeholder (they already produced nothing usable).
- `examples/worst_case`: shape `ports_150k_instance` is renamed
  `ports_max_instance`; new shapes `combined_worst`,
  `combined_worst_raised`, `review3_combined`, `review3_combined_raised`,
  `fill_one_port`, `fill_long_ports`, `fill_long_names`,
  `fill_tiny_modules`, `fill_const_same`; every line now ends with
  `stored=<bytes>`.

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
  after round 3: 96.6% (392/406) and 99.3% (2001/2016); after the third
  review: 95.9% (443/462) and 99.1% (2310/2331).  Added `tests/test_branches.rs`, `tests/test_names.rs`.

### Findings about dependencies (not fixed here)

- `NetSlice::range(msb, lsb)` returns MSB-first bits, contradicting the spec's
  `bits[i]` = pin bit `i`; this crate never uses it.
- `Netlist` uses `HashMap`s for modules and pin connections, so `to_json()` key
  order is not stable between processes; determinism checks compare through
  `serde_json::Value`.
- The JSON reader accepts a zero-width port (serde bypasses the `Port::new`
  assertion).
