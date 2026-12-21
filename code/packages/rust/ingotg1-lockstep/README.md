# ingotg1-lockstep

**The per-clock, 4-lane lock-step harness of Ingot-G1** (slice **G1-08** of
[`GPU00-ingot-g1.md`](../../../specs/GPU00-ingot-g1.md), sections 7 and 9). It runs four
descriptions of the chip over the same stimulus (four of the lane state, two of everything else:
see "Honest status") and stops at the first clock where any of them disagrees, with a report
that says where. It also carries the single-cell mutation
hook that asks the question every lock-step must answer about itself: *if one gate were wrong,
would this notice?*

```text
   (a) closed form    C(x, y, f), hand-written integers          ingotg1_isa::reference
   (b) ISA model      lane_step on the concrete domain           ingotg1_isa  (step / concrete)
   (d) plain interp   u8 arithmetic, one byte at a time          ingotg1_isa::interp
   (c) the netlist    build_top on the HNL simulator             ingotg1_netlist::TopGpu

            stimulus: up to 64 scenarios per pass, one per simulator lane
        +--------------------------+---------------------------+
   Reference::build          Reference::check             mutation::sweep
   (b) = (d)  every field    (c) = reference on all 229   one wrong cell at a time:
   (b) = (a)  every clean    flops and the three pin      is every one caught, or
   pixel                     words, every clock           explained?
```

## Where it lives, and why it is not `cpu-lockstep`

A new crate, `ingotg1-lockstep`, because the harness is a library the later slices reuse (G1-09
and G1-11 run it) and it needs both `ingotg1-isa` and `ingotg1-netlist`, neither of which may
depend on a test harness.

`cpu-lockstep` was considered and rejected, as spec section 3.4 anticipated. Its `Oracle` and
`ArchState` are Ingot-4-shaped: one instruction retires per step, state is an accumulator, 16
registers and a return stack. Ingot-G1 retires one byte on **every** clock into **four** lanes
with a mask, has no accumulator or stack, and the thing to compare is the pin word per clock, not
a trace row per instruction. What is reused is the *shape*: a first-divergence report with the
clock, the field, expected and got, the side each came from and the context; and a
`GateMutable`-style single-cell mutation hook. Generalising `cpu-lockstep` stays deferred to
Ingot-8, where a second user pays for it.

## What is compared, and how

`Reference::build(batch)` runs the three software sides once and produces, for every clock, the
expected value of **all 229 flip-flops** and of `uo_out`, `uio_out`, `uio_oe` for each of up to 64
scenarios (a word per flop, bit `i` = scenario `i`):

* **(b) against (d)**: after every clock, every field of the four lanes (`r0..r3`, `moff`, `c`,
  `d`) and `done`, model against plain interpreter. The model is stepped for all scenarios at once
  by `ingotg1_isa::concrete::step_cases`; the interpreter one scenario at a time.
* **(b) against (a)**: on every *clean* displayed pixel of a golden scenario the colour the model
  displays must equal the closed form `C(x, y, f)`. A pixel is clean when its group's slot 0 ran
  on a clock the run executed with a fetched byte (`n >= slot + 17`); for a valid shader (spec 2.5)
  the colour then depends on `(x, y, f)` alone, whatever the registers held. The start-up
  exception of spec 4.6 falls out of the same rule (it excludes the first two groups of a
  run entered by reset).
* The mirror fetches `ir` from the **unrotated** image one slot ahead
  (`image.slot((t + 1) mod 16)`); the netlist's ROM is `ShaderImage::rom_image()`. The rotation is
  therefore computed in two places and an off-by-one in either shows.
* The model is driven by `beam.rs`, which restates spec 4.1 and 4.6 (`t`, `g`, `y`, `f`, `active`,
  the sync windows) **without reading the netlist**, so a wrong `y` in the netlist cannot feed
  the model the same wrong `y`.

`Reference::check(netlist)` runs **(c)**:

1. **Reset check**: scramble all 229 flops with random words per simulator lane, assert `rst_n`,
   and require every flop 0, `uo_out = 0x88`, `uio_out = 0`, `uio_oe = 0x3F`.
2. Load the scenarios' start states (not for a **reset entry**, whose run starts from the
   released reset image with nothing loaded: the start-up exception of spec 4.6 executes).
3. On **every** clock compare all 229 flops and the three pin words with the reference row, then
   tick.

The report (`Divergence`) names the clock, the phase (reset or run), the kind (`state`, `pin`,
`colour`), the scenario and GPU lane, the field (whole register value), expected and got with the
side each came from, the beam and slot, and how many other fields differed on that clock:

```text
DIVERGED at clock 412 (run), scenario 17 "S6 f=1 line 100 dirty", GPU lane 2:
  state  lane2.r1   expected 0x3c (model)   got 0x3e (netlist)
  beam   h=412 v=99 f=1  slot 12     (+3 other fields differ at this clock)
```

## The stimulus (`corpus`)

| set | what | clocks |
|---|---|---:|
| **acceptance** | S1..S6, T1, T2 x `f` in {0, 1, 2, 127, 128, 255} x lines {0, 1, 100, 479}, once from the reset image and once from a scrambled state: 384 scenarios, six batches. Every pixel of a whole line is compared with the closed form (line 0 starts at `f - 1` and ticks through the wrap) | 840 |
| **past `END`** | each golden followed by **live** random code (the spec's goldens are zero-padded, which hides a gate that fails to freeze the lanes), and raw shaders with `END` in slot 0, 1, 5, 9, 14, 15 | 840 |
| **reset entry** | the eight goldens at the reset beam `(0, 0, f = 0)`, clean, entered by releasing reset with no `load_state`; the closed form is compared from pixel 32 of line 0 | 1,700 |
| **instruction tour** | each of the 256 bytes in slot 4 of a 16-byte shader with no `END` of its own (`LDI` x 4, byte, `OUT` x 11 so that all 16 slots matter), each clean or dirty by a seeded coin: four batches. Includes `MOV`, `SUB`, `SHL`, `RDS LANE` and the reserved no-ops, which no golden runs. No closed form: model = interpreter = netlist | 840 |
| **mixed** (the sweep) | goldens, past-`END` goldens, 28 directed beam positions (frame wrap, vsync, line 511 to 512, 479 to 480, the pre-roll at `v' = 2^k - 1` for every carry of the `y` incrementer, the `f` counter with a carry of every length), the hold pin across the frame edge, and random 16-byte programs (every opcode, `END` anywhere) from random dirty states at random beam positions | 1,700 |

A dirty start scrambles the array state, `ir` and the twelve flops outside it (the six colour
registers, `hs`, `vs`, `grp`, `frm`, `hold_a`, `hold_s`). Hold windows are sorted so they are
rarely empty. Batches are bounded: at most 64 scenarios and `MAX_CLOCKS` = 16,384 clocks (the
reference keeps a row of words per clock). Everything is deterministic (SplitMix64, no clock,
no entropy).

## The mutation hook and the sweep

`mutation::plan(flat)` lists every single-cell fault of the flattened chip in instance order
(AND/OR and NAND/NOR duals, inversions, NOT/BUF, stuck-at-0/1 on every combinational cell, swapped
MUX inputs, a flop's reset dropped): **5,446 mutants** of 1,846 cells. The model is **single-cell
output faults**: a quoted kill rate is "of the cell-output faults of this plan". Input-pin
(fanout-branch) stuck-ats and multiple faults are not in the plan. `with_mutation` edits one
cell, runs a closure on the edited netlist, and puts the cell back even on error;
`mutation::sweep` runs every reference against every mutant and reports killed and survivors;
`classify` explains each survivor.

Result of `cargo test --release -p ingotg1-lockstep --test sweep -- --ignored full_sweep`
(about 100 s; the stimulus is `corpus::sweep_batches`: 15 batches), with every number pinned in
the test:

```text
mutants 5446 = 38 no-op edits + 5408 faults
faults killed 5360 (99.11%)        raw: 5360 / 5446 (98.42%)
killed first by: reset check 260, flip-flop 5094, pin only 6
survivors 86: 38 constant no-op, 32 dead logic, 16 equivalent on every probe state
```

| survivors | n | explanation |
|---|---:|---|
| **constant no-op** | 38 | `u_gather_*`, `u_buf_out_*`, `u_lead_u_buf_out_*`: a `BUF` of a `CONST` stuck at the value it always carries (the 24 `lane_id` gather buffers and the zero-extension buffers). The edited netlist is the same netlist; found by constant folding, so exact. Not counted as faults |
| **dead logic** | 32 | 8 cells whose output reaches no flop and no port: `u_front_u_and4_0..5` (decoder product terms of lines `build_top` leaves unconnected) and `u_vga_u_and2_18`, `u_vga_u_and2_28` (the carry out of the top bit of the brick's `h` and `v` counters), 4 faults each. A finding about the design, not about the harness |
| **equivalent** | 16 | 13 inverters and 1 AND4 inside the decoders of `h' = 783`, `v' = 524` and `h'[9:4] = 49` that ignore a bit which is 0 in the constant; the constant with that bit set is past the end of the counter (`783 + 32 = 815 > 799`, ...). And `u_front_u_not_8`: the `mset` term for `0xE4` also firing on `MNOT` (`0xE5`) is shadowed by the mask unit's priority (`MNOT` over `MSET`). Each is **identical to the healthy chip on every state of two probes** (see below) |

No-op edits are found over the whole plan, and none is ever killed. Every survivor is in a table
in `tests/sweep.rs`, keyed on (cell, fault), with its reason; the test fails on a survivor that
is not in the table and on a table entry that did not survive. "Killed by" is the kind of the
**first divergence**: "pin only 6" are run-phase first divergences that are on a pin with every
flop still right; 31 other mutants are first seen under the reset check (which compares flops and
pins), besides the 229 cut resets.

### What each ingredient buys

Measured on the 1,223 mutants of the decoder/front end and lane 0, with the acceptance set:

* **Pins every clock**: 6 sweep mutants are caught by a pin and by nothing else (an output
  inverter, the `uio` wiring).
* **Reset check**: 260 mutants (the 229 cut resets among them) are first caught by it, at clock
  0, before a single clock has run.
* **Dirty start**: 53 mutants survive a run that starts from the all-zero reset image and die
  from a scrambled one.
* **Live code after `END`**: 8 mutants (`u_lane0_u_not_2..9` stuck-at-1) survive the goldens
  zero-padded after `END` and die with live code after it.

### The probes (`classify`)

`equivalent_on` loads a start state into both the healthy and the mutated simulator, ticks once,
and compares every flop and pin before and after. One tick is exactly the next-state function, so
no difference on a probe state means a one-tick behaviour identical to the healthy chip's on
that state (the probe does not show the two functions are equal elsewhere):

* `timing_probe`: **all 800 x 525 = 420,000 canonical beam positions**, in three variants of the
  executing instruction (`RDS r0,X` all lanes active; `RDS r0,Y` masked; `RDS r0,F` masked with
  `done`), carrying the frame counters 255, 90 and 0, with hold 0, ROM 0 and the output flops at
  0. **Exhaustive** over the 420,000 positions at one tick, and over nothing else.
* `decode_probe`: all 256 instruction bytes x mask x `done` x slot (0, 7) x four random register
  files. **Tested** (the registers are sampled).

## Usage

```rust
use ingotg1_isa::reference::Golden;
use ingotg1_lockstep::corpus::{golden_line, LINE_RUN};
use ingotg1_lockstep::scenario::Batch;
use ingotg1_lockstep::Reference;
use ingotg1_netlist::build_top;

// S6 on line 100 of frame 3, from a scrambled chip.
let s6 = golden_line(Golden::S6, 100, 3, Some(42));
let reference = Reference::build(Batch::new(vec![s6], LINE_RUN, 1)?)?;
assert_eq!(reference.check(&build_top(4, 8)?)?, None); // None = agreed on every flop and pin
```

```text
cargo run --release -p ingotg1-lockstep --example sweep_report   # the numbers above, with the survivors listed
cargo test --release -p ingotg1-lockstep --test sweep -- --ignored full_sweep
```

## Module map

| module | what it holds |
|---|---|
| `beam` | the VGA position and what the array is told about it (spec 4.1, 4.6) |
| `mirror` | `Field` (the 229 flops by meaning), `Mirror` (one scenario's chip), `step_all` |
| `scenario` | `Scenario`, `Batch`, `Hold`, dirty starts |
| `corpus` | acceptance, past-`END`, reset entry, instruction tour, mixed and directed-timing stimulus, `sweep_batches` |
| `reference` | `Layout`, `Reference` (the trace and the per-clock comparison) |
| `report` | `Divergence`, `Side`, `Kind`, `Phase` |
| `mutation` | `plan`, `apply`, `with_mutation`, `live_cells`, `sweep`, `SweepReport` |
| `classify` | `constant_outputs`, `noop_indices`, `timing_probe`, `decode_probe`, `equivalent_on`, `classify` |

## Honest status

Runs are **tested**; nothing here is `checked` by a solver.

* **Four descriptions of the lane state, two of the rest.** The closed form (on clean pixels),
  the ISA model, the plain interpreter and the netlist all describe `r0..r3`, `moff`, `c`, `d`,
  `done`. The beam, `ir`, `grp`, `frm`, the hold synchroniser, the sync strobes, the colour
  registers and every pin have **two** descriptions: the mirror and the netlist.
* **One shared decode table.** The model and the interpreter both decode with
  `ingotg1_isa::opcodes::decode`; the table is checked against the netlist only (and against the
  spec by `ingotg1-isa`'s own tests). The ROM rotation is *not* shared: the mirror indexes the
  unrotated image, the netlist runs `rom_image()`.
* **Opcodes outside the goldens.** `MOV`, `SUB`, `SHL`, `RDS LANE` and the reserved no-op range
  are in no golden; the instruction tour and the random programs run every byte, compared
  model = interpreter = netlist, never against the closed form.
* **The probes.** The timing probe is exhaustive over the 420,000 beam positions at one tick, at
  three fixed variants (f, hold, ROM and output flops fixed); the decode probe is sampled
  (tested). Each equivalent survivor also has a hand argument in `tests/sweep.rs`.
* **The fault model** is single-cell output faults; the kill rate is "99.11% of the cell-output
  faults of this plan" (5,360 of 5,408). A stuck-at-`v` on a cell that always carries `v` is the
  same netlist, so it is listed and not counted; counting it, the raw rate is 98.42%. All 86
  survivors are explained above; none is a gap of the stimulus.
* **Only `build_top(4, 8)` is covered.** The layout refuses any other chip.

The `Field::parse` table couples the harness to the builder's flop names (`u_dff_r_0..7` in the
top are the six colour registers, `hs`, `vs`; `u_lead_u_dff_r_0..3` are `grp`, `frm`, `hold_a`,
`hold_s`). `Layout::new` refuses an unknown, repeated or missing name, and a wrong entry fails the
lock-step at once.
