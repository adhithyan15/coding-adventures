# ingot4-oracles

The Ingot-4 netlist as a [`cpu-lockstep`](../cpu-lockstep) oracle, so three independent CPU models run
the same program one instruction at a time and must agree after every one:

```text
   intel4004-simulator  (behavioural)  --\
   intel4004-gatelevel  (real gates)   ---+-- cpu_lockstep::run_lockstep --> Agree | first divergence
   NetlistOracle        (HNL netlist)  --/                                   + the last 5 rows each
        |   W = 8 (Tiny Tapeout) or 12 (architectural), run by ingot4_netlist::TopCpu
        +-- GateMutable: one cell of the flattened netlist is edited; mutation_sweep asks
            "does the harness notice?"
```

It lives in its own crate so that `cpu-lockstep` stays dependency-free (it would otherwise pull in the
HNL simulator) and `ingot4-netlist` does not depend on a test harness.  `ingot4-golden` (the corpus
program) depends on this crate.

## The adapter

```rust
use cpu_lockstep::{run_lockstep, Oracle, Verdict};
use cpu_lockstep::adapters::{GateLevelOracle, SimulatorOracle};
use ingot4_oracles::NetlistOracle;

let (mut sim, mut gate) = (SimulatorOracle::new(), GateLevelOracle::new());
let mut net = NetlistOracle::new(8).unwrap();
let rom = [0xD5, 0xB2, 0x01]; // LDM 5; XCH R2; HLT
let v = run_lockstep(&mut [&mut sim as &mut dyn Oracle, &mut gate, &mut net], &rom, 100).unwrap();
assert!(matches!(v, Verdict::Agree(_)));
```

* **One step = one instruction.**  The adapter reads `rom_addr` (the netlist's own PC), clocks until the
  `phase` flop is 0 (the instruction boundary, PF46d section 4.1: 1 clock, or 2 for `JCN FIM JUN JMS`) and
  reads the flip-flops by name.
* **Mnemonic** from an independent opcode table (`opcodes`), keyed by the byte the ROM put on `rom_data`;
  if the netlist took a different number of clocks than the table says, `step` fails.
* **Stack**: the kit keeps its pointer *on* the top entry, the 4004 models at the *next write* slot, so
  `oracle[k] = kit[(k+1) % 3]` (PF46d section 10.1); the pointer value is the same.
* **Pins and halt**: after each step `halted`/`phase` are checked against their flops and `dbg` against
  `ACC`; at the halt all 16 registers are peeked through `dbg` and the halted machine is clocked with
  seven writer opcodes on `rom_data` and must not change (PF46d section 5).  `state()` alone reads only
  flops, and would never see these faults.

### Where the netlist legitimately differs (PF46d section 10.2), and what the adapter does

| case | netlist | adapter |
|---|---|---|
| opcode outside the 21 (`INC`, `SRC`, `ISZ`, `0x02..`) | one-byte `NOP` | `step` returns `Err` naming the byte; `undefined()` has `OutOfSubset`.  Against a model that implements it: a `step` divergence; where every model refuses: `AllOraclesFailed` |
| PC falls through 2^W | wraps to 0 | step succeeds with the wrapped PC; `PcWrapped`; the 4004 models keep counting, so the next `pc_before` (or the final PC) diverges |
| `JUN`/`JMS` target above the PC width | high bits dropped (W = 8: second byte only) | `JumpTruncated`; the PCs diverge |

A program longer than 2^W bytes is refused by `load` (never truncated).

## Results

Golden corpus (G1-G7, G5e, U1), three-way, at W = 8 and W = 12: **all nine agree at every instruction**
(11, 31, 15, 5, 21, 20, 101, 180, 15 steps; `tests/threeway.rs`, `ingot4-golden check`), as do 60 seeded
random programs per width, with no undefined behaviour reported.

### Mutation sweep

`NetlistOracle` offers 2 447 single-cell mutants at W = 8 and 2 611 at W = 12 (the counts follow the
generated netlist and will move with `hnl-builder`).  Run `cargo run --release -p ingot4-oracles --example
mutation_report -- 8 G1 G2 ... --extra 400`.

| W = 8 | killed | |
|---|---|---|
| G1 alone | 1 441 / 2 447 | 58.9 %  (W = 12: 57.8 %) |
| G4 alone (smallest) / G6 (largest) | 48.3 % / 72.2 % | |
| the nine golden programs together | 1 982 / 2 447 | 81.0 %  (W = 12: 2 048 / 2 611, 78.4 %) |
| + 400 seeded random programs | 2 355 / 2 447 | **96.2 %**, 92 survive  (W = 12: 96.4 %, 95 survive) |

The 373 mutants only the random programs kill are *corpus gaps*: registers `R10..R15` and `FIM` pairs the
corpus never writes, high PC and stack-address bits (the corpus is under 64 bytes), `JCN` conditions,
deep call wrap-around.  The sweep keeps its baseline (the healthy netlist must agree first) and its
`active_mutation` check after `reset()`.

### The 92 survivors at W = 8, and why

None is a harness blind spot that stimulus could fix; each is an equivalent mutant at the CPU level, dead
logic, or a path the 4004 models cannot drive.

| survivors | cells | why they survive |
|---|---|---|
| 12 | 4 structurally dead cells: `u_stack_and2_1`, `u_stack_not_3`, `u_stack_and2_6` (kit stack, an unused pointer-decode term), `u_const_0_0` | their output reaches no flop and no port (the lesson on dead kit logic) |
| 12 | decoder `acc_we`/`cy_we` OR-trees and their final AND (`u_dec_or4_0..5`, `or2_0`, `or3_0`, `and2_11/12`), stuck-at-1 or `AND->OR` | **redundant**: when an instruction does not write ACC the ALU returns `ACC` (HOLD, CLC, CMC), and when it does not write CY the ALU returns `CY`, so writing anyway changes nothing.  The two write enables could be just "phase 0 and not halted" |
| 22 | ALU: `and4_0/6/12/13/14`, `or4_0/1`, `or2_0..3`, `and2_15/22/29/35/40` (stuck-at-0, `OR->AND`) | the ALU's "result = a" and "carry out = cy" lines for HOLD, CLC, CMC and the reserved ops 13-15: the decoder never latches them (`acc_we`/`cy_we` = 0) or never emits them.  The ALU block alone kills all of these (`ingot4-netlist` sabotage tests); integrated, they are unobservable |
| 18 | register file: the even-register write decoders `u_regs_and4_16..30`, `and2_16..30`, `u_regs_not_4`, and `u_gather_24` stuck-at-1 | the second write port's address bit 0 is tied to constant 1 (it writes `R(2p+1)`), so these outputs are already constant 0 (and the tie-off already 1): equivalent |
| 8 | `u_mux2_20..27` data inputs swapped | both inputs are the same wire at W = 8 (`rom_data[i]`); the mux is a no-op there (at W = 12 the high bits differ) |
| 4 | `u_mux2_12..15` data inputs swapped | the register-select mux (`halted ? rom_data : cur`): in phase 1 the select is a don't-care, and when halted `cur = rom_data` |
| 10 | `u_ir_q_0..7` reset dropped; `u_mux2_36`, `u_mux2_43` (IR bits 0 and 7) stuck-at-0 | IR is always written before it is read (PF46d section 6): its reset is unobservable.  IR bit 7 is 0 for every two-byte opcode (`1x 2x 4x 5x`), so a stuck-at-0 equals the design; IR bit 0 matters only to the `TEST` condition at W = 8 (it is a jump-address bit at W = 12, where it is killed) |
| 4 | `u_jcn_and2_2` stuck-at-0, `u_gather_40` (`BUF->NOT`, stuck-at-0/1) | the `TEST` pin path: both 4004 models hardwire the pin to 0, so it cannot be driven differentially (covered by `ingot4-netlist`'s `TEST` test) |
| 2 | `u_stack_not_0` stuck-1, `u_stack_xor2_3` stuck-0 | pointer arithmetic that differs only for the unreachable pointer value 3, or is overridden by the wrap mux |

(W = 12 differs by four stuck-at-0 cells of the PC incrementer's high carry chain, `u_pc_and2_7..10`:
no program inside one page carries out of PC bit 7.  `a_nop_sled_across_a_page_kills_the_pc_high_carry_mutants`
runs a sled across 0x800 and kills them; the example's random programs stay inside a page.)

Two findings for the netlist owners, not edited here: the decoder's `acc_we`/`cy_we` generation is
redundant with the ALU's pass-through (the two OR-trees and their gating), and IR bit 7 is constant 0.

### A mutation caught at the first instruction it affects

`u_alu_u_xor2_0: XOR2 -> XNOR2` (an ALU sum bit) on G1: steps 1-7 (`LDM`, `XCH` ...) do not use the adder
and agree; **step 8, `ADD`**, diverges, at both widths.  `tests/mutation.rs` checks the step against an
independent side-by-side stepping of the healthy and mutated netlist, and that only the netlist is named as
the dissenter.  A dropped reset on an accumulator flop is caught at step 0 (the warm-up).

## Never panics

Bad widths, over-long programs, an out-of-range mutation index and a plan entry that does not fit its
cell are typed errors; `retire` runs at most two clocks; every sweep run is bounded by the caller's step
bound.  `tests/hostile.rs` runs every single-byte ROM, random garbage and degenerate loops.
