# ISA-ingot4-step-model - the Ingot-4 ISA step model (the specification side of the refinement proof)

**Status:** Written before the code (issue #20805; epic #20816). The crate is
`code/packages/rust/ingot4-isa`.
**Reads with:** PF46 (the instruction subset and the architectural state), PF46d
(the top level, where the netlist's own conventions are fixed), VER18 sections
5.6 and 12.4 (the refinement claim this model is the specification of), ING00
section 4.3 (the chip contract) and section 6.4 (the contract id).

---

## 1. What this is, in one paragraph

There is one definition of what an Ingot-4 instruction *does*. It is a function

```text
  step :  (state, byte0, byte1, test)  ->  (next_state, consumed)
```

written **once**, against the `hw_proof::BvDomain` trait. Run in the `Concrete`
domain it is an executable model (64 states per call, bit-sliced). Run in the
`Symbolic` domain it builds an AIG, which the whole-CPU miter XORs against the
netlist (VER18 section 5.6): "for every state satisfying Inv and any ROM contents, one
or two clocks of the netlist equal one `step` under an abstraction function".
The ROM is **not** part of the state. It appears only as the two bytes the
instruction was fetched from, because that is what the netlist sees at its ROM
port (PF46 section 7.2, option B).

```text
                       +---------------------------------------+
   state  ------------>|                                       |----> next_state
   byte0  (ROM[pc])  ->|   step<D: BvDomain>   (one definition)|
   byte1  (ROM[pc+1])->|                                       |----> consumed  (0, 1 or 2)
   test   (TEST pin) ->|                                       |
                       +---------------------------------------+
                          |                              |
                 D = Concrete                       D = Symbolic
          executable, lock-stepped              AIG, bit-blasted for the
          against the two 4004 oracles          miter against the netlist
```

## 2. The state (PF46 section 5)

| Field | Width | Meaning |
|---|---:|---|
| `pc` | W | program counter, wraps modulo 2^W (PF46 section 5) |
| `acc` | 4 | accumulator |
| `cy` | 1 | carry; after `SUB`, 1 means *no borrow* (PF46 section 4.2 row 5) |
| `regs[0..16]` | 4 each | `R0..R15`; pair `Pp` is `(R2p, R2p+1)` |
| `stack[0..3]` | W each | return-address slots, **oracle numbering** (section 5) |
| `sp` | 2 | stack pointer, **next-write** convention; `Inv`: `sp != 3` |
| `halted` | 1 | set by `HLT`; only reset clears it |

The inputs of one step are `byte0`, `byte1` (8 bits each) and `test` (1 bit, the
`TEST` pin, which `JCN` reads, PF46 section 4.2 and section 6.4).

**`TEST` polarity and timing.** `TEST` is **active high** here: `test = 1` makes `JCN`
condition bit 0 true. On a real 4004 that condition fires when the pin is *low*, and
both oracles hard-wire the pin (to a value that never fires), so neither polarity is
voted on by them; the active-high reading is the netlist's, and the model follows it
(PF46 section 4.2 note). The value the step reads is the pin **at the executing clock**
(`i_c.test` of VER18 section 5.6): the clock that fetches the last byte, which for the
two-byte `JCN` is clock 2. A `TEST` that differs between the two clocks of a `JCN` is
therefore decided by clock 2; `tests/netlist_directed.rs` toggles it between the clocks.

**Width.** `W` is a **runtime parameter** in `8..=12`, not a const generic. The
reason is that `BvDomain` widths are runtime values already, so a const generic
would buy nothing and would force every caller (the proofs program builds both
widths in one run) to be generic too. `W = 8` is the Tiny Tapeout profile,
`W = 12` the architectural one (PF46 section 5). Values outside the range are
refused with a typed error, never silently clamped.

## 3. The step function

Let `run = NOT halted`, `hi = byte0[7:4]`, `lo = byte0[3:0]`,
`pc1 = pc + 1`, `pc2 = pc + 2`, both modulo 2^W.

| Rule | Statement | Source |
|---|---|---|
| **Halted** | If `halted`, nothing changes, `consumed = 0` and `clocks = 1`. PF46d section 5: every write enable is gated with `run`, so `PC` and every flop hold whatever `byte0` is. | PF46d 5 |
| **Length** | `consumed = 2` for `JCN`, `FIM` (even low nibble), `JUN`, `JMS`; `consumed = 1` for everything else. `byte1` is read **only** by these four. | PF46 4.2, 6.4 |
| **Clocks** | `clocks = max(consumed, 1)`: one per ROM byte, and exactly one idle clock for a halted machine, which the netlist ticks although it reads no byte (VER18 section 12.4: `c = 1`). `done_1 = (clocks != 2)`. Exported as `Step::clocks` and `Step::done_1`. | PF46 6.1, VER18 5.6 |
| **Fetch addresses** | The ROM address on clock 1 is `pc`; on clock 2 it is `(pc + 1) mod 2^W`; a halted machine holds, so both are `pc` (VER18 section 5.6: `obs_1 = PC`, `obs_2 = PC + 1`). `Isa::fetch_addresses`, generic over `BvDomain`, depends on the state only. | VER18 5.6 |
| **Fall through** | An instruction that does not set `PC` sets `pc <- pc + consumed`, modulo 2^W. | PF46 5, 6.1 |
| **Undefined opcode** | Any first byte outside the 21 opcodes of PF46 sections 4.2 and 4.3 (tiers A, A2, B) is a one-byte `NOP`. This includes bytes the 4004 treats as two-byte (`ISZ`, `0x7_`) and `SRC` (odd `0x2_`): their second byte is fetched as a new instruction. **As built** (PF46 section 6.4 "Unimplemented opcodes are one byte"; PF46 section 4.3 tier D "decode as `NOP`"). | PF46 4.3, 6.4 |
| `NOP` `00` | `pc <- pc1` | PF46 4.3 B |
| `HLT` `01` | `halted <- 1`, `pc <- pc1` (**not** frozen on the `HLT` byte: both oracles end at `HLT` address + 1) | PF46 4.2 row 14, PF46d 5 |
| `JCN c,a` `1c` | `taken = (c3 XOR ((c2 AND acc==0) OR (c1 AND cy==1) OR (c0 AND test)))`; if taken `pc <- pc2[W-1:8] ++ byte1` (the page of the *next* instruction; empty at `W = 8`), else `pc <- pc2` | PF46 4.2 row 10 and truth table |
| `FIM Pp,d` `2p0` | `R[2p] <- d[7:4]`, `R[2p+1] <- d[3:0]`, `pc <- pc2`; `p = lo[3:1]` | PF46 4.2 row 9 |
| `JUN a12` `4h` | `pc <- (h ++ byte1)[W-1:0]` (high address bits above `W` are dropped) | PF46 4.2 row 11, PF46d D6 |
| `JMS a12` `5h` | push `pc2`; `pc <- (h ++ byte1)[W-1:0]` | PF46 4.2 row 12 |
| `ADD Rn` `8n` | `{cy,acc} <- acc + Rn + cy` | PF46 4.2 row 4 |
| `SUB Rn` `9n` | `{cy,acc} <- acc + ~Rn + ~cy` | PF46 4.2 row 5 and section 6.2 |
| `LD Rn` `An` | `acc <- Rn` | PF46 4.2 row 2 |
| `XCH Rn` `Bn` | swap `acc` and `Rn` | PF46 4.2 row 3 |
| `BBL n` `Cn` | pop; `acc <- n`; `pc <- popped`; `cy` unchanged | PF46 4.2 row 13, 6.4 |
| `LDM n` `Dn` | `acc <- n` | PF46 4.2 row 1 |
| `CLB` `F0` | `acc <- 0`, `cy <- 0` | PF46 4.3 A2 |
| `CLC` `F1` | `cy <- 0` | PF46 4.2 row 15 |
| `IAC` `F2` | `acc <- acc + 1`, `cy <- (acc == 15)` | PF46 4.2 row 6 |
| `CMC` `F3` | `cy <- NOT cy` | PF46 4.2 row 16 |
| `CMA` `F4` | `acc <- NOT acc` | PF46 4.2 row 7 |
| `RAL` `F5` | `{cy,acc} <- {acc[3:0], cy}` (rotate left through carry) | PF46 4.3 A2 |
| `RAR` `F6` | `{acc,cy} <- {cy, acc[3:0]}` (rotate right through carry) | PF46 4.3 A2 |
| `TCC` `F7` | `acc <- cy`, `cy <- 0` | PF46 4.2 row 17 |
| `TCS` `F9` | `acc <- 9 + cy`, `cy <- 0` | PF46 4.2 row 8, 4.3 B |

Everything not mentioned in a row is unchanged by that instruction.

### 3.1 The stack (PF46 section 5 and 6.4)

Three slots of `W` bits and a 2-bit pointer `sp`. The model uses the **4004
oracles' numbering**, where the pointer names the *next write* slot:

```text
   push v :  stack[sp] <- v ;  sp <- (sp + 1) mod 3
   pop    :  sp <- (sp - 1) mod 3 ;  result <- stack[sp]
```

The netlist keeps the pointer *on the top entry*, so its slot `k` is oracle slot
`k - 1 (mod 3)`; equivalently oracle slot `k` is kit slot `(k + 1) mod 3` (PF46d
section 10.1, `CpuState::oracle_stack`). The two numberings are the same machine
with the slots rotated; the pointer *value* is the same in both. The abstraction
function of the refinement proof applies the rotation, the model never sees it.

There is no overflow or underflow detection: a fourth nested `JMS` overwrites the
oldest return address and a `BBL` on an empty stack pops whatever the slot holds
(it wraps), exactly like the oracles (PF46 section 5).

**`sp = 3`.** The pointer has two bits, so the value 3 exists although it counts
modulo 3 and is unreachable from reset (`Inv`: `sp != 3`, VER18 section 5.6). The
model is total anyway, and restates what the netlist does (as built, PF46 section 6.4):
the stack block is `checked` (sat-drat) against the rule in
`ingot4-proofs/src/stack_spec.rs`, and this model **restates that rule** and is
unit-tested only; nothing here is a proof about the netlist. `sp = 3`
indexes like 2; a push writes slot 2 and sets `sp <- 0`; a pop reads slot 1 and
sets `sp <- 2`. This clause is outside the oracles' domain (both reject
`sp >= 3`) and is therefore checked by unit test, not by lock-step.

### 3.2 `JCN` page and `PC` wrap

At `W = 12` the `JCN` target is `{pc2[11:8], byte1}`, which is
`((address of JCN) + 2) & 0xF00 | byte1`, the value both oracles use (PF46 section
6.1). `pc2` is computed modulo 2^W, so a `JCN` at `0xFFE` has page `0x000`. At
`W = 8` there is no page field and the target is `byte1`. `PC` wrap: a fall-through
past 2^W wraps to 0 (PF46 section 10.1: "`pc` compared modulo 2^W"). At `W = 12` this
agrees with `intel4004-gatelevel` (its PC is 12 bits); `intel4004-simulator` instead
refuses to fetch past 4 KiB, which is the oracle not voting, not a disagreement.

## 4. What the oracles can and cannot vote on

| Case | Oracles | Model | How it is checked |
|---|---|---|---|
| The 21 opcodes, reachable states (`sp < 3`) | both implement them | agrees | lock-step, exhaustive per footprint |
| `TEST = 1` | tied to 0 in both | live input | model truth table, and the netlist (`TopCpu::set_test`) |
| Undefined opcodes | `INC ISZ SRC FIN JIN RAM/IO` implemented, `0x02..0x0F` `0xFE` `0xFF` rejected | one-byte `NOP` | all 256 first bytes classified; the netlist, which is what this rule describes |
| `HLT` then more bytes | both refuse to step | `halted` holds | the netlist (`TopCpu`), PF46d section 5 |
| `PC` wrap at `W = 8` | neither wraps at 256 | wraps | the netlist |
| `JUN`/`JMS` target bits above `W` | 12-bit target | dropped | the netlist |
| `sp = 3` | rejected | as built | unit test (section 3.1) |

## 5. Forms and the gap

* **Concrete** (`hw_proof::Concrete`): 64 lanes per call; a replay is lane 0.
* **Symbolic** (`hw_proof::Symbolic`): the AIG for the miter. The crate also builds
  a stand-alone AIG for the whole step (`ingot4_isa::symbolic::bit_blast`) so that
  the AND count is reported and the Concrete and Symbolic forms are compared by
  simulation on the same inputs.
* **The gap.** The model is Rust, not a Warrant machine. VER18 section 9.2
  **proposes** the ids `gate.isa-model.rust-not-warrant` (the statement of the gap;
  discharged when the Warrant machine of #21020 is bound to the netlist digest) and
  `gate.isa-model.matches-oracles` (the lock-step evidence of this document). They
  are proposals, **not yet in the catalogue**; this model does not add a third id and
  the catalogue itself (`code/assumptions/`) is not edited here: the owner signs ids.
  **Scope of `gate.isa-model.matches-oracles`:** only what the oracles vote on (the 21
  opcodes on reachable states with `TEST = 0`). `TEST = 1`, the undefined bytes, the
  halted hold, `PC` wrap at `W < 12`, `JUN`/`JMS` target truncation, `sp = 3`, the clock
  count and the fetch addresses rest on PF46 plus the netlist check
  (`tests/netlist.rs`, `tests/netlist_directed.rs`), not on the oracles.

The same ISA is also written as a Warrant machine
(`code/programs/rust/ingot4-warrant`, #22229 slice 1). Its `step` equals this model's
on every input at `W = 12`, rung `checked`, under the stated trust base (lowering,
wiring reader, Tseitin encoding and checkers trusted; `init` and `inv` only tested;
netlist not bound). The refinement claims still name the Rust
model, so the first id is not discharged.

## 6. Acceptance (issue #20805)

1. The model agrees with `intel4004-simulator` and `intel4004-gatelevel`, through
   the `cpu-lockstep` adapters, over the golden corpus G1-G7, G5e and U1, step by
   step, and reaches the recorded final states on its own.
2. Exhaustive over every instruction's footprint (`ADD Rr`: `ACC x Rr x CY`, for
   every `r`), the rest of the state sampled from a seeded RNG; at least 10 000
   random full states per opcode class.
3. The model, built in `Symbolic`, produces an AIG at `W = 8` and `W = 12`, and
   the two forms agree on simulation.
4. A model with one rule broken (for example `ADD` without carry-in) is caught by
   lock-step. Every one of the broken-rule mutants is killed: those the oracles can see by lock-step, the four that live in undefined bytes and the halted machine by the directed netlist sweep.
5. All 256 first bytes are classified; no undefined byte panics or changes state
   other than `pc <- pc + 1`.
