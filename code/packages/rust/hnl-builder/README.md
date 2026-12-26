# `hnl-builder`

A chip-generic Rust kit for writing **gate netlists** (HNL, see
[`gate-netlist-format`](../gate-netlist-format)) without hand-writing JSON or
net names.  It is the Rust successor to the Python netlist builder used for the
first Ingot-4 CPU, and is meant to be reused by every later chip (Ingot-8, a
tiny GPU, ...).  It contains **no chip-specific code**: instruction encodings
belong to the chip crates that use it.

This crate is the **core only**: `NetlistBuilder` (`builder`): ports, wires,
every built-in gate, n-ary gate trees, muxes, flip-flops with pre-allocated
feedback outputs, sub-modules (hierarchy), deterministic names, `finish()`.

> **The `datapath` module moved (ING05 slice K2).**  The width/depth-parametric
> blocks that used to be `hnl_builder::datapath` were moved whole, with no edit
> to any function, into two brick crates.  The old path no longer exists and
> there is no re-export:
>
> | was | now |
> |---|---|
> | `datapath::{half,full,ripple}_adder*`, `incrementer*`, `decrementer*`, `subtractor*`, `equal*`, `is_zero*`, `equals_const`, `mux_tree*`, `decoder*`, `clog2`, `MAX_DECODER_BITS`, `MAX_PORTS` | [`hnl-bricks-comb`](../hnl-bricks-comb) |
> | `datapath::register*`, `regfile*` (`RegFileCfg`, `WritePort`), `up_counter*`, `stack*` (`StackCfg`, `StackOut`) | [`hnl-bricks-mem`](../hnl-bricks-mem) (depends on `hnl-bricks-comb`) |
>
> Module names come from the parameters (`regfile_16x4_r1w2`), and an HNLF
> identity is the SHA-256 of the flat file, which holds no crate path, so the
> move changed no netlist hash.  The matching tests and the `cell_counts` and
> `worst_case` examples moved with the code.  Dependency direction:
> `gate-netlist-format` <- `hnl-builder` <- `hnl-bricks-comb` <-
> `hnl-bricks-mem`; this crate depends on neither.

Bit order everywhere is **LSB first** (`bus[0]` is bit 0).

> **Bit-order caution.**  `gate_netlist_format::NetSlice::range(msb, lsb)`
> returns its bits MSB-first, contradicting the spec's "`bits[i]` is pin bit
> `i`".  This crate never calls it; every slice it emits is an explicit
> LSB-first list.

## A 4-bit counter in ~10 lines

(The counter block comes from `hnl-bricks-mem`; add it as a dependency next to this crate.)

```rust
use hnl_bricks_mem::up_counter;
use hnl_builder::NetlistBuilder;

let mut b = NetlistBuilder::new("counter4");
let clk = b.input("clk", 1)[0];
let rst = b.input("rst", 1)[0];
let en = b.input("en", 1)[0];
let load = b.konst(false);
let zero = b.konst_bus(0, 4);
let (q, _carry) = up_counter(&mut b, &zero, load, en, clk, rst);
b.output_bus("q", &q);
let netlist = b.finish().expect("valid build");   // Err(BuildError) on misuse
assert!(netlist.validate().ok());
```

Feedback (a value that depends on its own flop) uses a pre-allocated output:

```rust
let q = b.wires("q", 4);                       // 1. allocate the Qs
let (d, _) = hnl_bricks_comb::incrementer(&mut b, &q, one);   // 2. use them
b.dff_r_bus_into(&d, clk, rst, &q);            // 3. close the loop
```

Hierarchy:

```rust
b.define_module("inv2", |m| { let i = m.input("i", 2); let n = m.not_bus(&i); m.output_bus("o", &n); });
let o = b.instance("u_inv", "inv2", &[("i", &a)]);
let y = b.out_bus(&o, "o");
```

`finish()` renames driver wires to output-port bits (no extra `BUF`), inserting
`BUF` only for an input feeding an output, one wire feeding several outputs, or
a bit that is already an output.  Names are `{hint}_{n}` (per-hint counter), so
building twice gives identical names.  (`Netlist` stores its modules and pin
maps in `HashMap`s, whose JSON key order is randomised per process; compare
through `serde_json::Value` for byte-stable text.)

## Define a module once: `define_once`

A block that shares one module between its instances must not ask only "is the name taken?": the
module holding the name may be a different circuit.  `define_once(name, build)` answers the right
question.

| `name` is | what happens |
|---|---|
| free | `build(self)` defines it |
| taken by the same circuit | reused; nothing is added |
| taken by another circuit | `BuildError::ModuleExists` |

For a taken name, `build` is run again in an empty reference builder that stands where yours does
(limits, module name, ancestors, depth), and every module it makes is compared body for body.
Modules it does not make are kept and not compared.  It may **instantiate** one of them (looked up,
not copied); `has_module` and `module` do not see them there.  If that run fails, its error is
recorded.  `has_module` remains for assertions and diagnostics.

Reuse builds nest (a `build` may call `define_once` on a name its own reference already defined),
and each reference compares with the modules of **every** builder around it, not only its caller's.
So a reuse at any depth succeeds only if a first build at that point, in a netlist without the
modules `build` creates, would succeed and make identical modules.

Cost: one reference build per reuse, and it is charged.  What the reference builds store adds up,
over the whole netlist, to at most `Limits::max_reuse_bytes()` (4 x `max_stored_bytes`), and the
references alive at once hold at most `max_stored_bytes`; past either the error is
`BuildError::TooMuchReuseWork`.  A builder that `build` creates for itself takes the same meter,
and charges **all** it stores, even for an unrelated side netlist, on a first build and with no
reuse at all: build large side netlists outside `define_once`.
The bound is on charged builder work: other computation in a closure, and builders on threads it
starts itself, are outside it.  Asking once per instance is fine at the sizes the netlist limits
accept (an Ingot-4 ALU farm still stops at its flat-byte limit).

Guards.  A build that asks for a name already being defined is `BuildError::RecursiveDefinition`
(the same holds for `define_module`), and definitions nest at most `max_module_depth` deep.  The
names in progress are tracked per builder and per thread, so replacing the builder inside a closure
does not escape; the price is that a builder created on the side cannot reuse a name that is being
defined around it.  A `build` that replaces its builder is `BadParameter`, and one that panics
poisons the builder (`Poisoned`).

`BuildError` is `#[non_exhaustive]`.

## Datapath blocks and cell counts

These blocks now live in `hnl-bricks-comb` and `hnl-bricks-mem`.  Flattened cell counts
(`cargo run -p hnl-bricks-mem --example cell_counts`);
formulas are asserted by the tests.

| block | configuration | cells | formula |
|---|---|---:|---|
| ripple adder | W = 4 / 8 / 16 | 20 / 40 / 80 | 5W (full adder = 2 XOR2 + 2 AND2 + OR2) |
| subtractor (add-invert) | W = 8 | 50 | 6W + 2 |
| incrementer | W = 8 | 16 | 2W (half adders) |
| decrementer | W | 3W | |
| equality | W = 8 | 11 | W XNOR2 + AND tree |
| mux tree | N=8, W=4 / N=16, W=8 | 28 / 120 | (N-1)W MUX2 |
| decoder + enable | 2 / 3 / 4 select bits | 6 / 11 / 36 | shared inverters + one AND per output |
| register (we, reset) | W = 4 | 8 | 2W (MUX2 + DFF_R per bit) |
| register file | 8x4, 1R1W | 103 | |
| | 16x4, 2R1W | 284 | |
| | 16x8, 2R1W | 532 | |
| up-counter (load/en/reset) | W = 4 / 12 | 16 / 48 | 4W |
| LIFO stack | depth 3 x 12 bits (4004 call stack) | 129 | |
| | depth 4 x 4 / depth 8 x 8 | 68 / 221 | |

Block semantics worth knowing (each is documented with a truth table or
diagram in the source):

* **mux tree**: an out-of-range select (`>= N`) returns the **last** input.
* **decoder**: output `i` is `en AND sel == i`; at most 16 select bits.
* **register file**: reads of an address `>= regs` return the last register;
  writes to such an address are ignored; with several write ports the
  **higher-numbered port wins**; reset clears all registers.
* **up-counter**: reset > load > count > hold; hold is free because the
  incrementer's carry-in *is* the enable.
* **stack**: a ring of `depth` registers and a pointer that wraps modulo
  `depth` (any depth, not just powers of two).  Push moves the pointer up and
  writes the new top; pop moves it down.  There is **no full/empty tracking**:
  pushing when full overwrites the oldest entry and popping when empty wraps,
  exactly like the 4004's 3-deep call stack.  Push beats pop if both are 1.

## Hostile inputs: what cannot go wrong, and the evidence

Widths, depths and names are caller-supplied, so they are treated as hostile.

* **No panics on any public path that takes a size, name or signal.**  The
  builder records the *first* `BuildError` and becomes inert (every later call
  returns a placeholder and allocates nothing, not even a copy of its
  arguments: the failed flag is tested before a kind is lower-cased or an
  input slice is copied); `finish()` returns it.
* **Two ledgers, both netlist-wide** (`Limits`; a caller who raises one is
  clamped to the hard ceilings `HARD_MAX_*`).  Every charge is made **before**
  the allocation or loop it pays for, with checked arithmetic, and a refused
  charge leaves the builder inert.
  1. *What the builder stores* (`max_stored_bytes`, default 112 MiB, ceiling
     120 MiB).  One counter, shared by the top module and every
     `define_module` at any depth, charged an estimate of the bytes each
     stored thing costs in the builder, in the `Netlist` that `finish()`
     returns **and** in `validate()`: every net and port, every cell, every
     instance, every pin bit in **both** directions (inputs and outputs),
     every name.  Nothing has a per-module budget, so 12 sibling modules of
     99 000 cells, 40 modules of 100 000 empty instances, or one module of
     50 000 instances with 100 pins each are refused by the same counter
     that a single big module would hit.

     The prices (`builder::cost`) count **allocations, not payload**.  A
     one-byte name is a 32-byte heap block (`cost::chunk`: 8 bytes of
     header, steps of 16, never under 32); the `connections` map of an
     instance with one connection is a 320-byte table (`cost::table`: at
     least four buckets, powers of two); a table that grows holds up to
     three times what it uses while it regrows (`cost::grown`); record
     sizes are `size_of` the format's own types.  Each thing is charged
     three figures, what it occupies in the netlist, what the builder holds
     until the module is emitted, and what `validate()` holds, and the
     ledger compares `netlist + max(build, check)` with the limit, because
     the last two are never alive together.  The model is checked against
     the process itself: `hostile_release` fills the ledger with the things
     that have the most overhead per byte and asserts that the **whole
     process** stays under what was charged (table below).  One part
     of `validate()` is not priced per item: the graph of combinational
     summary edges it builds for instances, which the format caps
     (`MAX_EDGES`, `MAX_TOTAL_PAIRS`) at about 20 to 30 MB.  It is freed
     before `flatten()` starts, so it never stacks with the flat peak; the
     headroom between the 230 MiB test threshold and the 256 MB bar is
     what absorbs it.

     112 MiB is the smallest round figure that admits the designs the
     defaults must accept: 99 990 chained NOT cells charge 109.2 MiB, the
     512 x 32 register file about 107 MiB.
  2. *What `flatten()` would produce* (cells `max_cells` 100 000, net bits
     `max_nets` 250 000, steps 5 000 000, bytes `max_flat_bytes` 120 MiB,
     hierarchy depth 64).  Each module carries its own flattened size in
     the units `gate-netlist-format` counts (`MAX_FLAT_CELLS`,
     `MAX_FLAT_BITS`, `MAX_FLAT_WORK`, `MAX_FLAT_BYTES`, `MAX_HIER_DEPTH`),
     and `instance()` adds the child's figures to the parent's, so a small
     module instantiated many times, or a chain 100 modules deep, is refused
     at the `instance()` call with a typed error (`TooManyCells`,
     `TooManyNets`, `TooMuchFlatWork`, `TooManyFlatBytes`,
     `HierarchyTooDeep`).

     The byte figure is the **larger of two estimates**.  *E* is what the
     format would charge against `MAX_FLAT_BYTES`, assuming that every name
     that gets an instance prefix collides with another flattened name (a
     collision costs the format one more name-set entry and one more copy
     of the name; the builder cannot know which names collide without
     building the flat name set, so it charges all of them).  *R* is what
     `flatten()` really allocates, priced with the same allocator
     arithmetic as the storage ledger, result vectors and name tables
     included.  120 MiB is the smallest round figure that admits the
     register file (116.6 MiB estimated, 113.7 MiB really allocated) and
     the NOT chain (111.1 MiB estimated, 108.1 MiB real).
  Other caps: width 4 096 (`MAX_WIDTH`), net bits over all modules 4 000 000
  (`MAX_TOTAL_BITS`), modules 4 096 **including the top module and every
  module still being defined** (`MAX_MODULES`), `define_module` nesting 32,
  name length 128 bytes (ceiling `MAX_NAME_LEN`, 256); decoder select <= 16
  bits, register-file ports <= 256.  `NetlistBuilder::usage()` reports the
  running figures of both ledgers.
* **`finish()` returning `Ok` means `flatten()` returns `Ok`.**  This is
  established by *running it*: `finish()` runs `validate()` and then
  `flatten()` on the netlist it is about to return, and returns
  `BuildError::Invalid` or `BuildError::Unflattenable` if either objects.
  The flat ledger exists so that this final check is cheap and never the
  one that refuses: it bounds what `flatten()` can be asked to do
  (<= 100 000 cells, <= 250 000 net bits, <= 5 M steps, <= 120 MiB), so the
  check costs a few tenths of a second for the largest accepted shapes.  Every
  figure of the ledger is an **upper bound**, none is a promise of
  exactness:
  * cells and steps are what `flatten()` counts, or slightly more: an
    output driven by a signal that already has a name is charged one `BUF`
    and five steps when `drive_output` is called, although the builder may
    emit a rename and no cell;
  * net bits include the top module's own ports, which `flatten()` does
    not count as created nets;
  * bytes: for a flat top module, whose names get no prefix and cannot
    collide, *E* is exactly the format's charge and *R* is 2 to 3% above
    the real allocation; for a hierarchical design the figure is over by
    up to a factor of two, because every prefixed name is charged as if
    it collided.  Designs built to collide are covered by that charge:
    `hostile_round3::medium_colliding_flat_names_are_charged_by_the_ledger`
    and `round3_colliding_net_names_under_a_tower_are_not_under_charged`
    replay the format's accounting and assert the ledger is never below
    it, and the random-design replay asserts the same for every seed.
  A design `finish()` accepts therefore always flattens; a design it refuses
  may have been one `flatten()` would have accepted.  `Unflattenable` is
  kept as a safety net; no test can provoke it any more.
* **Amplification is counted, not expanded**: every cell the finished netlist
  will contain is charged when the call that causes it is made, including the
  ones `finish()` adds later: one BUF per `drive_output` bit, one BUF and one
  net bit per bit of a bus gathered from several nets, and an instance costs
  one cell **plus** the flattened cells of its module (as `flatten()` counts
  them), so millions of empty instances, a 1 -> 200 000 output fan-out, or
  "two instances of the previous module" repeated 30 times are refused at
  the limit.  Instance output bits are charged against the net-bit budgets
  before the nets are allocated.
* **A panic inside a `define_module` closure poisons the builder.**  The
  shared state is handed back to the parent by a drop guard and the parent
  records `BuildError::Poisoned`, so a caller who catches the unwind cannot
  go on to `finish()` a netlist that silently lost its modules.
* **Signals carry their builder's identity.**  A `Sig` from another builder
  (or from the parent builder, inside a `define_module` closure) is rejected
  with `ForeignSignal` even when its net number is in range; `placeholder()`
  is an invalid sentinel that no check accepts.  Replacing the child builder
  inside a closure is detected after the closure returns.  The identity is
  a `u64` issued with `fetch_update` + `checked_add`: it never wraps and is
  never reused; a process that somehow exhausted 2^64 identities would get
  builders that are born failed (`Overflow`), not builders that share one.
* **Module names** may not be the top name, an enclosing module being defined,
  an existing module, or a built-in cell type (`BUF`, `AND2`, ...).
* **`finish()` fails closed**: it runs `gate_netlist_format`'s `validate()`
  and `flatten()` on the result (previous bullets), so every `Ok(Netlist)` is
  a valid HNL netlist (single driver per net, no cell driving an input port,
  ...) that flattens.
* **Error text is inert.**  Every caller-supplied string in a `BuildError`
  is escaped when displayed: names, labels and foreign messages all go
  through one filter that passes printable ASCII only (names are quoted,
  with `"` and `\` escaped; everything else becomes `\u{..}` text), clipped
  to 64 (names) or 200 (messages) characters.  `{:?}` is not used: it leaves
  invisible "printable" characters such as U+3164, U+115F and U+2800 as
  they are, so two different names could look the same in a log.  That includes the `what` label of
  `ZeroWidth`, `WidthTooLarge` and `WidthMismatch`, which the public
  `check_width`/`check_eq` accept from the caller.  `output_bus` checks the
  name before the width, so a bad name is reported as a bad name.
* **Names** match `[A-Za-z_][A-Za-z0-9_]*` and every name the builder emits,
  composed ones (`{hint}_{n}`, `u_{net}`, gather nets) included, is at most
  `max_name_len` (<= 256) bytes; nothing else is ever emitted.
* `#![forbid(unsafe_code)]`; no capabilities (`required_capabilities.json`);
  the committed `effect_certificate.json` is re-verified by every build.

Analyzer output (`coding_adventures_ca_capability_analyzer`):

```text
PASS: package 'rust/hnl-builder' capability check succeeded (7 files scanned, 173058 bytes)
  WARN: dependency 'gate-netlist-format' is not analyzed by this tool (VER08a G-1)
SUMMARY unsafe_code=absent inline_assembly=absent foreign_linkage=absent ffi=absent unanalyzed_dependencies=1
PASS: src/capabilities.rs is up to date
PASS: effect certificate for 'rust/hnl-builder' verified (label: proved, entry_points: 0, declared_effects: 0)
```

### Worst case at the limits

`cargo run --release -p hnl-bricks-mem --example worst_case -- all` runs each
shape in its own process and prints wall time and the process high-water mark
(`VmHWM`), **including `finish()`** and therefore `validate()` and
`flatten()`.  `hnl-bricks-mem/tests/hostile_release.rs` (moved with the example, because one shape is a register file) runs the shapes serially and
asserts <= 2 s and <= **230 MiB** for every shape with the **default**
limits (256 MiB with every limit raised to its ceiling), and pins the
refusal reason of every refused shape.

> **Linux only.**  `VmHWM` is read from `/proc/self/status`, so
> `hostile_release` is compiled for release builds on Linux only
> (`#![cfg(all(not(debug_assertions), target_os = "linux"))]`) and the memory half of
> this table is asserted on Linux CI only.  On Windows and macOS the same
> shapes are still exercised, scaled down, by `tests/hostile_round3.rs` and
> `tests/hostile_review.rs`, which assert the verdicts but not the memory.

Measured on the CI-class container, release profile, default limits:

| shape | verdict | seconds | peak KiB |
|---|---|---|---|
| 249 000 one-bit wires (net-bit cap) | accepted | 0.44 | 113 000 |
| 99 990 chained NOT cells (cell cap) | accepted | 0.53 | 185 000 |
| register file 512 x 32, 2 read ports | accepted | 0.61 | 193 000 |
| 70 031 MUX2 cells, flat (flat-byte limit; 70 032 are refused) | accepted | 0.59 | 200 000 |
| 61 input ports of 4 096 bits | accepted | 0.007 | 9 000 |
| 4 095 modules + top | accepted | 0.03 | 13 000 |
| instance with 99 000 / 130 371 ports (130 372 are refused) | accepted | 0.40 / 0.64 | 85 000 / 135 000 |
| 5 000 inputs with 100-byte names | accepted | 0.01 | 7 000 |
| chain of 63 nested modules | accepted | 0.001 | 3 000 |
| 99 000 cells nobody instantiates + 635 x 100-cell module | accepted | 0.61 | 168 000 |
| 99 000 unused cells + 315 pairs of 100-cell instances whose flat names collide | accepted | 0.69 | 174 000 |
| 20 towers of 60 nested modules with 120-byte instance names | accepted | 0.06 | 91 000 |
| 600 instances binding 4 096 bits each (4.9 M of 5 M flatten steps) | accepted | 0.05 | 22 000 |
| 1 000 000 builders created and dropped | accepted | 0.06 | 3 000 |
| **combined worst case**: storage ledger filled to its last byte with one-port instances nobody instantiates (33 521 after the load), flat ledger filled with 195 pairs of colliding 100-net leaves under 6-deep towers of long names | accepted | 0.66 | **214 000** |
| 1 -> 200 000 output fan-out | refused (storage) | 0.03 | 14 000 |
| 2 000 000 empty instances | refused (cells) | 0.05 | 18 000 |
| 300 instances fed by 4 096 one-bit nets | refused (storage) | 0.002 | 4 000 |
| 100 000 instances with 245 760-bit outputs | refused (net bits) | 0.005 | 8 000 |
| 30 levels of two-instance doubling | refused (cells) | 0.000 | 3 000 |
| 20 modules of 245 760 bits | refused (total bits) | 0.003 | 3 000 |
| round 2 HIGH 1: instances x 100 input pins (4.9 M pins asked) | refused (storage) | 0.02 | 7 000 |
| round 2 HIGH 1: instances x 4 096 input pins (4.9 M pins asked) | refused (storage) | 0.02 | 8 000 |
| round 2 HIGH 1: 49 000 instances x 100 *output* pins | refused (storage) | 0.08 | 40 000 |
| round 2 HIGH 2: 12 modules x 99 000 cells | refused (storage, in module 1) | 0.13 | 93 000 |
| round 2 HIGH 2: 40 modules x 100 000 empty instances | refused (storage) | 0.15 | 71 000 |
| round 2 HIGH 2: 16 modules x 249 000 wires | refused (storage, in module 1) | 0.04 | 28 000 |
| round 2 MEDIUM: chain of 100 nested modules | refused (hierarchy depth) | 0.000 | 3 000 |
| round 2 MEDIUM: leaf of 245 000 wires instantiated 50 times | refused (flat bytes) | 0.03 | 26 000 |
| 100 000 AND4 cells, flat | refused (storage) | 0.03 | 20 000 |
| 249 000 wires with 120-byte names | refused (storage) | 0.05 | 32 000 |
| 2 000 instances binding 4 096 bits each | refused (flat steps) | 0.01 | 22 000 |
| 4 097 modules | refused (modules) | 0.004 | 5 000 |
| review 3: 199 030 one-port instances + 246 colliding pairs (was accepted at 259 200 KiB) | refused (storage, at instance 132 535) | 0.17 | 89 000 |

The round-2 shapes before the netlist-wide ledger (builder accepted all of
them): 7.4 s / 2.30 GB and 20 s / 2.47 GB (HIGH 1), 5.2 s / 966 MB,
3.4 s / 893 MB and 3.2 s / 317 MB (HIGH 2); the two MEDIUM shapes returned
`Ok` and then failed in `flatten()`.

**The two ledgers add up, so the worst case is a combination.**  The peak
of a process is reached inside `finish()`, where the builder's storage, the
`Netlist` and the flattened copy are alive together.  One design can fill
at most one ledger well: a flat chain of cells fills both about equally
(the 70 031 MUX2 cells, 196 MiB).  A hostile caller does better with two
unrelated parts: modules nobody instantiates (they are stored but never
flattened) made of whatever has the most real memory per charged byte, and
a small top that flattens to a lot.  `combined_worst` is that design with
**both** ledgers on their accept boundary: one more filler instance is
refused with `TooMuchStorage`, one more pair with `TooManyFlatBytes`
(`hostile_release::the_combined_worst_case_sits_on_both_boundaries`).  It
peaks at 214 184 KiB, 209 MiB; `hostile_release` binds every accepted
default shape at 230 MiB.  The third review's combination of the same kind
was accepted at 259 200 KiB before this change.

**Real memory against the storage charge.**  A cost model is only a bound
if no stored thing costs more than it is charged.  Each row fills the
storage ledger to its last byte with one kind of thing, in modules nobody
instantiates, and compares the high-water mark of the whole process
(binary, stack and allocator slack included) with the bytes charged
(`hostile_release::round3_real_memory_never_exceeds_the_storage_charge`
asserts the ratio is at most 1):

| filler | charged | process peak | ratio | before (third review's probe) |
|---|---|---|---|---|
| one-port instances (`e1 { input a }`) | 111.9 MiB | 86.6 MiB | 0.77 | 1.12 |
| `CONST_0` cells all on one net (refused by `validate()`, R8, after the build) | 111.9 MiB | 88.6 MiB | 0.79 | 1.16 |
| instances of a module with 10 one-bit ports with 101-byte names | 111.9 MiB | 108.4 MiB | 0.97 | |
| wires with 100-byte names, each driven by a `CONST_0` cell | 111.9 MiB | 104.2 MiB | 0.93 | |
| 4 000 modules of 21 ports each and nothing else | 57.5 MiB | 30.6 MiB | 0.53 | |

The dense rows sit at 0.93 to 0.97 on purpose: that is where the model has
the least slack.  The sparse rows are over-charged because the three
figures are added at their worst (`netlist + max(build, check)`) while the
process only reaches one of them.

**Why 112 and 120 MiB and not lower.**  Lowering the storage default would
refuse the 99 990-cell chain (109.2 MiB charged); lowering the flat default
would refuse the register file (116.6 MiB estimated).

**A flat design of 100 000 cells only fits if its cells are small.**  The
flat estimate for one MUX2 cell and its output net is about 1.8 KiB, so
the default 120 MiB is used up by 70 031 of them, and both ceilings by
75 935.  100 000 NOT cells fit; 100 000 AND4 cells do not, and are refused
early (0.03 s) with `TooMuchStorage` rather than built and then rejected.
The largest planned chip is about 25 000 cells.  Hierarchical designs are
charged more per flattened cell than flat ones (every prefixed name is
assumed to collide): a top of 100-cell MUX modules holds about 639
instances (63 900 cells) at the default.

**Raised limits.**  With every limit raised to its hard ceiling
(`max_stored_bytes` 120 MiB, `max_flat_bytes` 128 MiB, `max_nets`
1 000 000), the worst accepted shapes are: 374 487 one-bit wires, 0.46 s
and 134 000 KiB; 75 935 MUX2 cells, 0.55 s and 216 000 KiB; 108 000 unused
cells plus 650 instances of a 100-cell module, 0.52 s and 177 000 KiB; and
the combined worst case at the ceilings (35 917 filler instances after 208
colliding pairs, both on their boundary), 0.56 s and **228 640 KiB,
223 MiB**.  The storage ceiling was 160 MiB; the third review's raised
combination then peaked at 317 696 KiB.  It is now 120 MiB so that a
caller who raises everything still stays inside 256 MiB, which
`hostile_release::raised_to_ceiling_shapes_stay_under_the_bar` asserts
(<= 256 MiB, <= 2 s).  `max_nets` raised to 1 000 000 does not buy 999 000
wires: the storage ledger stops them at 374 487.

### Weakness matrix (weakness registry v2)

Status vocabulary: `excluded (analyzer)`, `attacked: tested`,
`not applicable` (with reason), `pending: <what closes it>`.  **Nothing here
is claimed "proved"**: the certificate's `proved` label covers only the
effect set (no capabilities, no unsafe), and the bound/arithmetic rows stay
`pending` until the Warrant W1/W2 bound proofs exist.  Every row names the
attack test that runs the attack and asserts what is observed; a blank cell
gives the reason no attack can be expressed.  Test paths are under `tests/`.

| CWE | class | status | attack test |
|---|---|---|---|
| 416 | Use After Free | excluded (analyzer: `unsafe_code=absent`) | `hostile_fuzz::abandoned_midway_builders_drop_cleanly`, `hostile_review::medium5_swapped_signals_are_rejected_not_just_survived` (a handle from another builder is *rejected*, `ForeignSignal`) |
| 787 | Out-of-bounds Write | excluded (analyzer); bounds-checked indexing, no unsafe | `hostile_arith::indexing_is_never_out_of_bounds_after_a_failure`, `hostile_fuzz::random_call_sequences_never_panic` |
| 125 | Out-of-bounds Read | excluded (analyzer); bounds-checked indexing, no unsafe; an in-range handle of another builder is rejected, not read | same as 787, `hostile_input::unknown_nets_ports_modules_and_foreign_signals`, `hostile_review::medium5_in_range_foreign_signal_is_rejected`, `hostile_review::medium5_parent_signal_inside_a_child_is_rejected`, `hostile_review::medium5_placeholder_is_never_a_valid_input` |
| 415 | Double Free | excluded (analyzer) | `hostile_fuzz::abandoned_midway_builders_drop_cleanly` |
| 476 | NULL Pointer Dereference | excluded (analyzer); no raw pointers, lookups return `Option` | `hostile_input::unknown_nets_ports_modules_and_foreign_signals` |
| 190 | Integer Overflow to Buffer Boundary | attacked: tested; pending: Warrant W1/W2 proof that every size computation is checked | `hostile_arith::product_overflow_paths_are_checked`, `hostile_arith::every_block_rejects_huge_parameters_cleanly`, `hostile_arith::mux_tree_cell_count_at_the_boundary` |
| 78 | OS Command Injection | excluded (analyzer: no `proc` capability) | `hostile_input::hostile_names_are_rejected_everywhere_a_name_is_taken` (`$(reboot)`, backticks, `;`) |
| 89 | SQL Injection | not applicable: no SQL engine or query construction | same test (`' OR '1'='1`) |
| 22 | Path Traversal | excluded (analyzer: no `fs` capability) | same test (`../etc/passwd`, `..\windows`) |
| 79 | Cross-Site Scripting | not applicable: no HTML/DOM output | same test (`<script>`) |
| 94 | Code Injection / Eval | excluded (analyzer: compiled, no dynamic eval) | same test (`{{7*7}}`, `__import__('os')`) |
| 116 | Improper Output Encoding | attacked: tested (names restricted to `[A-Za-z0-9_]` and bounded by `max_name_len` *including composed names*; JSON written by serde) | `hostile_input::observed_accepted_names_are_emitted_verbatim_and_stay_data`, `hostile_review::l1_composed_names_obey_max_name_len`, `hostile_review::l1_cell_names_obey_max_name_len`, `hostile_review::l1_gather_net_names_obey_the_format_limit` |
| 117 | Log Injection | excluded (analyzer: no logging capability); error text is escaped and clipped, caller-supplied labels included | `hostile_input::observed_error_text_escapes_and_clips_hostile_names`, `hostile_round3::low1_*`, `hostile_round3::round3_names_in_errors_show_only_printable_ascii` |
| 400 | Uncontrolled Resource Consumption | attacked: tested (one netlist-wide storage ledger and one inherited flat ledger, both charged *before* the work); pending: Warrant W1/W2 linear step bound | `hostile_resource::cell_cap_stops_work_at_the_limit`, `hostile_resource::huge_blocks_hit_the_documented_cap_before_building_anything`, `hostile_resource::inert_builder_allocates_nothing_more`, `hostile_resource::net_cap_stops_wire_allocation`, `hostile_review::high2_*`, `hostile_review::high3_*`, `hostile_review::medium4_pin_budget_is_enforced`, `hostile_round3::high1_*`, `hostile_round3::high2_*`, `hostile_round3::round3_*` (allocator-aware prices, every charge site refused at its own byte, colliding names), release: `hostile_release::*` (every default shape within 2 s and 230 MiB, the combined worst case on both boundaries, real memory never above the storage charge; Linux) |
| 409 | Decompression Bomb | not applicable: no decompression; its analogue, *amplification* (a small request that expands to a huge netlist), is attacked | `hostile_review::high1_output_bufs_are_charged` (1 -> N outputs), `hostile_review::high1_gather_bufs_are_charged`, `hostile_review::high1_empty_instances_are_charged`, `hostile_review::high1_hierarchy_doubling_is_refused`, `hostile_review::high1_stored_flat_includes_finish_bufs`, `hostile_review::high2_instance_output_bits_are_charged`, `hostile_resource::hierarchy_amplification_is_counted_not_expanded`, `hostile_round3::medium_*`, `hostile_round3::finish_ok_implies_flatten_ok_on_generated_hierarchies`; release: `hostile_release::refused_shapes_are_refused_inside_the_envelope`, `hostile_release::round2_*` |
| 674 | Uncontrolled Recursion | attacked: tested (generators are loops; user recursion cut off by the depth limit); pending: Warrant W1/W2 proof | `hostile_resource::recursive_generators_are_cut_off_by_the_depth_limit`, `hostile_resource::observed_library_generators_are_iterative` |
| 1333 | ReDoS | excluded (analyzer: no regex, no regex dependency); name validation is a plain character loop | `hostile_input::name_length_boundary` (10 MB name rejected by length) |
| 407 | Inefficient Algorithmic Complexity | attacked: tested (counts asserted; the quadratic instance port matching is a single hash lookup per port, and surplus connections are refused before any matching); pending: Warrant W1/W2 complexity bound | `hostile_resource::thousands_of_colliding_names_stay_linear_and_unique`, `hostile_resource::near_duplicate_name_storm_is_deterministic`, `hostile_resource::many_outputs_use_constant_time_lookup`, `hostile_resource::wide_instance_outputs_flatten_without_quadratic_scans`, `hostile_review::medium4_many_ports_instance_is_correct_and_counted`, `hostile_review::medium4_surplus_connections_are_refused_before_any_matching`, `test_names::*`; release: `hostile_release::accepted_shapes_fit_the_envelope` (99 000 / 130 371-port instance: 0.4 / 0.65 s, was 19 s) |
| 208 | Observable Timing Discrepancy | not applicable: no secret operand exists; a netlist builder processes public structure | (blank: no secret to time) |
| 330 | Insufficiently Random Values | excluded (analyzer: no `rand` capability; fully deterministic, seeds are caller-supplied in tests) | `test_builder::building_twice_gives_identical_json` (determinism probe) |
| 327 | Broken/Risky Crypto Algorithm | not applicable: no cryptography | (blank: no cipher or digest exists) |
| 326 | Inadequate Encryption Strength | not applicable: no encryption or keys | (blank: no key parameter exists) |
| 362 | Race Condition | excluded (analyzer: no `thread` capability); all mutation needs `&mut`; the only shared state is an atomic `u64` id counter that never wraps and cannot change any output | `hostile_fuzz::interleaved_builders_with_swapped_signals_never_panic`, `hostile_review::medium5_swapped_signals_are_rejected_not_just_survived`, `hostile_round3::low2_*`, `builder::tests::*` (counter exhaustion) |
| 367 | TOCTOU | not applicable: no fs or process state | (blank: no external resource is checked or used) |
| 502 | Deserialization of Untrusted Data | not applicable to this crate (it produces netlists, never reads them); the reader in `gate-netlist-format` is probed | `hostile_input::observed_hostile_json_documents_never_panic_the_reader` |
| 1321 | Prototype Pollution | not applicable: Rust has no prototype chain | (blank: language has no such construct) |
| 20 | Improper Input Validation | attacked: tested (every size, name, shape and signal parameter is validated and rejected with `Err`; module names may not shadow built-in cells or enclosing modules; the result is validated by the format) | `hostile_input::*` (all), `hostile_arith::input_wires_and_konst_bus_across_the_size_ladder`, `hostile_fuzz::*`, `hostile_review::medium6_*`, `hostile_review::medium7_module_named_like_a_builtin_is_refused`, `hostile_review::l3_replacing_the_child_builder_is_detected`, `hostile_review::finish_rejects_a_cell_driving_an_input_port`, `hostile_review::finish_rejects_two_drivers_on_one_wire` |
| 843 | Type Confusion | excluded (analyzer: no unsafe, no transmute, no dynamic dispatch); bit vs bus width confusion probed | `hostile_arith::type_confusion_probe_buses_and_bits_are_distinct_types` |
| 704 | Incorrect Type Conversion or Cast | attacked: tested (`usize->u32` index casts guarded by hard ceilings; no `u64` shift past 63; every limit clamped to the format constant); pending: Warrant W1/W2 proof | `hostile_arith::shifts_and_conversions_near_the_edges`, `hostile_resource::hard_ceilings_clamp_limits_a_caller_raises`, `hostile_review::l2_limits_are_clamped_to_the_format_constants`, `hostile_review::l2_depth_clamp_is_effective`, `hostile_review::high3_module_count_is_clamped_to_the_format_limit` |

`OBSERVED:` behaviours (asserted, surprising but intended), in
`tests/hostile_*.rs`: error text shows names quoted, ASCII-escaped and clipped to 64
characters; duplicate *port* names are errors but duplicate *instance names*
are uniquified (`u`, `u_1`, `u_2`); a zero-width port in JSON is
accepted by the reader in `gate-netlist-format` (it bypasses `Port::new`'s
assert); `konst_bus` bits above 63 are zero.

## Quality gates

| gate | status |
|---|---|
| Tests: every block at >= 2 widths/depths vs integer reference models (exhaustive <= 16 input bits, else 10 000+ seeded random vectors; sequential: 10 000 cycles x 64 lanes compared every cycle) | pass |
| Hierarchical vs flattened vs inline simulate identically (incl. random shapes) | pass (`test_props`, `test_arith`, `test_seq`) |
| Property tests: random widths/depths/shapes validate, match documented cell counts, hierarchical == flat | pass (`test_props`; deterministic seeded generators: no property engine applies to a dependency-free Rust crate) |
| Hostile-input attack tests, one group per class, debug and release; full-size shapes (release only) within 2 s and 230 MiB each with default limits, 256 MiB with every limit raised to its ceiling (Linux only for the memory figure) | pass (`hostile_*`, `examples/worst_case.rs`) |
| Integration: builder -> `flatten()` -> `validate()` -> JSON round trip -> `hardware_vm::hnl` simulation | pass (`test_integration`) |
| Line coverage >= 95% (tarpaulin LLVM, as in BUILD; also measured by the instrumented run below) | pass |
| Branch coverage >= 95% (rustc LLVM instrumentation) | pass: **95.9%** (443/462 branches), line **99.1%** (2310/2331), over `src/` excluding the generated `capabilities.rs`; command below |
| clippy `--all-targets -D warnings`, rustdoc `-D warnings` | pass |
| `#![forbid(unsafe_code)]` | pass |
| `required_capabilities.json`: no capabilities; analyzer `--dir`, `--check-module`, `--verify-cert effect_certificate.json` in BUILD and BUILD_windows | pass |
| Purity: no fs/env/time/randomness in the library; seeds are passed in by test callers | pass (analyzer) |

### Measuring branch coverage

```sh
rustup component add llvm-tools   # or use llvm-profdata/llvm-cov from the toolchain
export RUSTC_BOOTSTRAP=1 CARGO_TARGET_DIR=/tmp/hnl-cov
export RUSTFLAGS="-C instrument-coverage -Z coverage-options=branch"
export LLVM_PROFILE_FILE=/tmp/hnl-cov/prof/%p-%m.profraw
cargo test -p hnl-builder
llvm-profdata merge -sparse /tmp/hnl-cov/prof/*.profraw -o /tmp/hnl-cov/all.profdata
llvm-cov report --show-branch-summary --instr-profile=/tmp/hnl-cov/all.profdata \
  $(for f in /tmp/hnl-cov/debug/deps/{test_,hostile_,hnl_builder-}*; do
      [ -x "$f" ] && [ "${f##*.}" != d ] && echo -object $f; done) \
  --sources src/builder.rs
```

Result: branches 462, missed 19 (95.9%); lines 2331, missed 21 (99.1%).
`tests/test_branches.rs`, `tests/test_names.rs`, `tests/hostile_review.rs` and
`tests/hostile_round3.rs`
exist to reach defensive paths and the review findings (budget exhaustion at
each allocation site, poisoned-builder refusal, module re-definition,
name-collision probing).

The branches still not taken are all defensive guards that no caller input
reaches (not every one is re-proved here; each has a nearby check that makes
it dead today):

- `charge_net_bits` and `charge_store` entered with an error already
  recorded: their callers check first.
- `finish()`: the `Unflattenable` arm.  The flat ledger is now an upper
  bound of the format's charge, so `flatten()` has nothing left to refuse;
  the arm stays as the fail-closed safety net.
- the name counters: the `get_mut` miss right after the entry was inserted.
- `cell_into`: a built-in cell kind with other than one output (there is
  none).
- `FlatAcc`: the `port_pins.get_mut(i)` miss (the index comes from the same
  port list that sized the vector).
- `define_module`: the guard's child being absent on the normal path, and
  `ModuleExists` after the closure ran (the name was checked, and enclosing
  names are rejected, before it started).
- the `_ => DUMMY` arm of the XOR-reduction `chunks(2)` match and the
  `_ => Vec::new()` arm of the mux-tree `chunks(2)` match: `chunks(2)` never
  yields an empty slice or one of three.
- short-circuit arms of one `assert!` in the in-file unit tests.
- (moved to `hnl-bricks-mem`, with `seq.rs`: the `writes.first()` else-arm in `regfile` and one arm of the
  `regfile_check` port-count `||`.)

| Independently publishable: narrow public API, no chip-specific code, `hardware-vm` only a dev-dependency | pass |
| VER31 F8: zero third-party runtime dependencies | **pending (transitive)**: `gate-netlist-format` depends on `serde`/`serde_json`; this crate adds none |
| Warrant assurance profile / evidence harness (as in `logic-gates`) | **pending**: not generated for this crate; the bound rows above close with Warrant W1/W2 |
| Per-operation seccomp/Landlock runtime-capability gate (VER08b) | **pending**: not wired for this crate |

## Testing

Test files that exercise the datapath blocks (`test_arith`, `test_select`,
`test_seq`, `test_props`, `test_integration`, `hostile_arith`, `hostile_fuzz`,
`hostile_release`, and the datapath-using tests formerly in `hostile_input`,
`hostile_resource` and `test_branches`, such as
`huge_blocks_hit_the_documented_cap_before_building_anything` and
`observed_library_generators_are_iterative`) moved with the code to
`hnl-bricks-comb/tests` and `hnl-bricks-mem/tests`.  Where the tables above
name one of them, look in those crates.

```text
cargo test -p hnl-builder                      # everything
cargo test -p hnl-bricks-comb -p hnl-bricks-mem  # the datapath tests
cargo run -p hnl-bricks-mem --example cell_counts # the table above (moved)
```
