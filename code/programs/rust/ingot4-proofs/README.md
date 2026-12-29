# ingot4-proofs

The first chip client of the hardware-proof engine (`code/packages/rust/hw-proof`, spec
`code/specs/VER18-hardware-proofs.md`). It asks one question of eleven Ingot-4 block claims (plus, since slice 2, eight reset claims, three
stack-pointer invariants and three stack claims stated under them): three combinational blocks, the 4-bit
**ALU**, the **instruction decoder** and the **JCN condition**; three sequential ones, the
**program counter** (at the profile widths W = 8 and W = 12) and the **accumulator + carry**;
and five memory claims, the **return stack** (at W = 8 and W = 12) and the **16 x 4 register
file**, each with a scaled sibling small enough to enumerate (stack W = 3, register file 4 x 1):

> Does this netlist compute exactly what PF46 says, for every possible input?

and writes the answer down as a committed, regenerable **receipt**
(`receipts/blocks.txt`). Issues #20804 (the return stack and the register file), #20802 (step-equivalence of the sequential blocks), #20800 (exhaustive ALU and decoder) and #20801 (ALU SAT miter with
a DRAT certificate and a sabotage control), part of epic #20816.

The engine contains no chip names. This program supplies what is chip-specific: the netlists
(from `ingot4-netlist`), the specifications (from PF46), and the claim ids.

## The idea in one picture: a miter

Two circuits that should behave the same can be wired side by side, fed the *same* inputs, and
their outputs compared with XOR gates; an OR over all those XORs is the **miter**. The miter's
output is 1 exactly when the circuits disagree on some output bit. So "the circuits are
equivalent" becomes "the miter can never be 1", and that is a SAT question: is there an input that
makes it 1?

```text
              +-----------------+
   inputs --->|  netlist (ALU)  |--- result, cy_out ---+
      |       +-----------------+                      XOR --+
      |       +-----------------+                      XOR --+--- OR ---> "disagree?"
      +------>|  specification  |--- result, cy_out ---+      
              +-----------------+
```

Here the second circuit is not a second netlist but the **specification**, written as a
function (`src/alu_spec.rs`) and turned into AIG edges by the engine, so the two sides share one
set of input variables.

## The chain the question travels

```text
  ingot4-netlist (builder)                                   PF46 text
        |  hnl_flat::from_netlist (flatten the hierarchy)       |
        v                                                       v
  FlatNetlist --hnl-aig--> AIG (and-inverter graph)     spec written once (BvDomain)
        |                         |                              |
        +-------------------------+------------ miter ----------+
                                  |
                  Tseitin encoding -> CNF (clauses over variables)
                                  |
                  cdcl-sat  -> "UNSAT" + a DRAT proof log
                                  |
                  drat-check (a second, independent program) re-reads the log
                                  |
                          accepted?  ->  row `gate/ingot4/alu/miter`, rung checked
```

`UNSAT` means no input makes the miter 1. The DRAT log is a step-by-step certificate that the
clause set has no solution, and `drat-check` re-checks it without trusting the solver. A SAT
answer would be an **input where the netlist and the specification disagree**; the engine decodes
it, replays it on two evaluators, and reports it as a counterexample (`HW03`).

## What the specification says

`src/alu_spec.rs` is the ALU table of PF46 section 6.4, as arithmetic and a chain of
`op == k` choices (the netlist, by contrast, routes one shared ripple adder through operand
conditioning):

| op | name | result | cy_out |
|---:|---|---|---|
| 0 | HOLD | a | cy |
| 1 | PASS_B | b | cy |
| 2 | ADD | a + b + cy | carry out |
| 3 | SUB | a + ~b + ~cy | 1 = no borrow |
| 4 | IAC | a + 1 | 1 when a = 15 |
| 5 | CMA | ~a | cy |
| 6 | CLC | a | 0 |
| 7 | CMC | a | ~cy |
| 8 | TCC | cy | 0 |
| 9 | CLB | 0 | 0 |
| 10 | RAL | {a2,a1,a0,cy} | a3 |
| 11 | RAR | {cy,a3,a2,a1} | a0 |
| 12 | TCS | 9 + cy | 0 |
| 13 to 15 | reserved | a (as HOLD) | cy |

`src/decoder_spec.rs` is a 24-row table (byte mask, value, phase, control lines). Its sources:
which bytes are which instruction and what each does come from PF46 section 4.2 and 4.3, the
phase model from PF46 section 6.1 and PF46d section 4.1, and the **names and meanings of the
control lines and each opcode's `alu_op`** from PF46d section 4 and the header comment of
`ingot4-netlist/src/decoder.rs` (PF46 section 4 has no control-line table). So the table is
independent of the builder's gate network, not of the builder's documentation for the line
names. `tests/pf46_semantics.rs` closes part of that gap: it re-derives every line from the
instruction semantics (which opcodes write ACC or CY, push, pop, jump, halt, take a second byte)
without the table and checks the native form, the specification and the netlist on all 512
inputs. And `src/jcn_spec.rs` is the JCN rule `taken = (C2 & ACC==0 | C1 & CY | C0 &
TEST) XOR C3`. Each specification is also written a second time as plain integer code (the `*_native`
functions), with no shared helper.

## `domain: full`, and why it is the `exhaustive` rung

These blocks are small enough to try **every input**: 2^13 = 8192 patterns for the ALU (op, a, b,
cy), 2^9 = 512 for the decoder (byte, phase), 2^7 = 128 for the JCN condition. The engine does
that, 64 patterns per machine word, and compares the netlist with the specification **and** the
specification with its native-integer form. When nothing was left out (no input constraint, no
state), the receipt row says `domain full`, and `full` is what earns the rung `exhaustive`:
"every point of the whole input space was checked". A restricted enumeration would say
`restricted:<id>` and sit one rung lower (`tested`).

The two methods back each other up (VER18 calibration): the SAT result and the enumeration must
agree, on the real netlist and on the sabotaged one.

## What the sabotage control shows

A check that cannot say "no" is not evidence. For each block the engine edits **one gate** of the
netlist (the first edit in its catalogue that changes behaviour) and runs the very same pipeline
on it. That run must come back SAT, and the model must **replay**: the edited netlist and the
specification really do disagree on that input. The receipt records `control sat` and the
candidate's index, and `conj-controls n/n`: for each output port, flipping that port in the
specification is also caught. If any control came back UNSAT, the run fails (`HW06`) and no row
is written, because an UNSAT that survives sabotage proves nothing.

## The module is the top

Each netlist handed to the engine is the block's own module (`alu_module`, `decode_module`,
`jcn_taken_module`) made the top of the netlist, so the ports are the module's and the receipt's
`module` field is `ingot4_alu`, `ingot4_decoder`, `ingot4_jcn_taken`. There is no wrapper that
lists ports again; `tests/engine.rs` pins each block's port names and widths, which are the
contract with the specifications' input and output order.

## The receipt

```text
gate/ingot4/alu/miter              sat-drat    rung checked     control sat   2/2 ports
gate/ingot4/alu/exhaustive         enumerated  domain full      8192 cases    rung exhaustive
gate/ingot4/decoder/miter          sat-drat    rung checked     control sat   12/12 ports
gate/ingot4/decoder/exhaustive     enumerated  domain full      512 cases     rung exhaustive
gate/ingot4/jcn-condition/miter    sat-drat    rung checked     control sat   1/1 ports
gate/ingot4/jcn-condition/exhaustive  enumerated domain full    128 cases     rung exhaustive
gate/ingot4/pc-w8/miter            sat-drat    rung checked     control sat   3/3 groups   (step-equiv)
gate/ingot4/pc-w8/exhaustive       enumerated  domain full      524288 cases  rung exhaustive
gate/ingot4/pc-w12/miter           sat-drat    rung checked     control sat   3/3 groups   (no exhaustive row)
gate/ingot4/acc-cy/miter           sat-drat    rung checked     control sat   3/3 groups   (step-equiv)
gate/ingot4/acc-cy/exhaustive      enumerated  domain full      8192 cases    rung exhaustive
gate/ingot4/stack-w8/miter         sat-drat    rung checked     control sat   3/3 groups   (no exhaustive row)
gate/ingot4/stack-w12/miter        sat-drat    rung checked     control sat   3/3 groups   (no exhaustive row)
gate/ingot4/model/stack-d3-w3/miter  sat-drat    rung checked     control sat   3/3 groups
gate/ingot4/model/stack-d3-w3/exhaustive  enumerated domain full  131072 cases  rung exhaustive
gate/ingot4/regfile-16x4/miter     sat-drat    rung checked     control sat   2/2 groups   (no exhaustive row)
gate/ingot4/model/regfile-4x1/miter  sat-drat rung checked     control sat   2/2 groups
gate/ingot4/model/regfile-4x1/exhaustive  enumerated domain full  32768 cases  rung exhaustive
gate/ingot4/pc-w8/reset            sat-drat    rung checked     control sat   (reset, from any state)
gate/ingot4/pc-w12/reset           sat-drat    rung checked     control sat
gate/ingot4/acc-cy/reset           sat-drat    rung checked     control sat
gate/ingot4/stack-w8/reset         sat-drat    rung checked     control sat
gate/ingot4/stack-w12/reset        sat-drat    rung checked     control sat
gate/ingot4/model/stack-d3-w3/reset  sat-drat  rung checked     control sat
gate/ingot4/regfile-16x4/reset     sat-drat    rung checked     control sat
gate/ingot4/model/regfile-4x1/reset  sat-drat  rung checked     control sat
gate/ingot4/inv/stack-ptr-w8/{base,step}        induction k=1   rung checked   (ptr != 3)
gate/ingot4/inv/stack-ptr-w12/{base,step}       induction k=1   rung checked
gate/ingot4/model/inv/stack-ptr-w3/{base,step}  induction k=1   rung checked
gate/ingot4/stack-w8-under-inv/miter            sat-drat   cites inv + reset   checked via the closure
gate/ingot4/stack-w12-under-inv/miter           sat-drat   cites inv + reset   checked via the closure
gate/ingot4/model/stack-d3-w3-under-inv/miter   sat-drat   cites inv + reset   checked via the closure
gate/ingot4/model/stack-d3-w3-under-inv/exhaustive  enumerated  domain restricted:<inv>  rung tested
```

## The sequential blocks (`step-equiv`, VER18 5.2)

A flip-flop block is checked **one clock at a time**: the engine cuts every flop, so the logic is
a function of the inputs *and the present state*, and the claim is that for **all** states and
inputs, the outputs and the next state equal the specification's (`src/pc_spec.rs`,
`src/acc_spec.rs`). The flops' asynchronous reset is part of that cut semantics: a flop's
effective output is `q_eff = rst ? 0 : q`, the logic and the outputs read `q_eff`, and the next
state is 0 under reset. `rst` is simply one more input of each claim, so what is covered is one
clock: **a clock with `rst = 1` yields next state 0 from any state** (and the outputs read 0,
except the counter's `next` output, which is `0 + en`), and a held reset beats a load or a write
in that clock. That is a statement about one cycle from every state; the reset and invariant claims that
say more about runs are in the slice-2 section below.

* **Program counter:** `next = q + en`, loads beat counting, reset clears. Two claims share one
  specification (`PcSpec { w }`).
* **Accumulator + carry:** each of ACC and CY is replaced when its write enable is 1 and kept
  otherwise; reset clears both.

**Which rung each row gets, and why.** The `/miter` row of every sequential claim is `checked`:
UNSAT with an accepted DRAT, and a sabotage control that was SAT and replayed (the three
compared groups each have a control: for the counter `q`, `next` and the next state). A
`domain: full` row needs enumeration of *inputs and state together*: the accumulator has 8 + 5 =
13 bits and the W = 8 counter 8 + 3 + 8 = 19, so both are enumerated (8192 and 524288 cases) against
a native-integer form of the specification and are `exhaustive`. The W = 12 counter has 12 + 3 +
12 = 27 bits, which is above `enum_bits`, which this receipt sets to **24**. Enumeration has no
wall-clock budget in VER18 14.2 (it bounds patterns); measured in release, 2^27 patterns take about
49 s against about 0.15 s for the whole `check` (W = 11, 2^25, about 12 s; W = 13, 2^29, about
224 s), so this receipt does not enumerate it. So the W = 12 claim is the specification
written once, with no native form (the engine refuses a claim with two forms above `enum_bits`),
and it gets the `/miter` row only: `checked`, no `exhaustive`. The *same generic* specification
text runs at W = 8 under enumeration against its native form, which is what cross-checks the
code that the W = 12 miter relies on.

**The miters do not fold.** Written the obvious way, the counter and accumulator specifications
are structurally the same circuit as the netlist and the miter collapses to a constant before
any SAT call (the receipt would say `collapsed constant-fold`, and the DRAT would be trivial).
The specifications therefore state the rules in a different shape (count by adding the constant 1
and choosing with `en`; replace by an XOR delta), so each receipt row says `collapsed no`.

**Flop order.** The state is the flops in flop order, and HNLF sorts flops by instance name as
bytes. The counter's bits are named by decimal index, so from W = 11 the order is
`0 1 10 11 2 ... 9`. The W = 8 counter cannot show this (the two orders agree below 11), the
W = 12 one does; `flop_order` in `pc_spec.rs` encodes it and a test checks it against the
netlist's symbol table.

**The permuted native form against the symbolic form (W = 11, opt-in).** At W = 8 the flop
permutation is the identity, so the enumeration there does not compare `pc_native`'s *non-identity*
permutation with the symbolic one. W = 11 is the smallest width where it is not (`0 1 10 2 ... 9`)
and has 2^25 patterns, which the default `enum_bits` 30 allows but this receipt's 24 does not. The
test `the_two_form_pc_claim_at_w11_compares_the_permuted_native_form_with_the_symbolic_form` does
that (about 12 s in release) and is `#[ignore]`d; run it with

```text
cargo test --release --test seq -- --ignored
```

## The return stack and the register file (`step-equiv`, VER18 5.2; #20804)

Specifications: `src/stack_spec.rs` and `src/regs_spec.rs`, written from PF46 sections 5 and 6
and PF46d section 4, against the netlists `return_stack_module` (3 deep, W = 8 and W = 12) and
`regfile_module` (16 x 4, one read port, two write ports), each made the top of its own flat
netlist. As for the counter, the asynchronous reset is an ordinary input and the claim is one
clock from every state, reachable or not.

* **Stack.** `push`: write slot `p`, then `p <- (p + 1) mod 3`; `pop`: `p <- (p - 1) mod 3`; the
  `top` output is the slot a pop reads, `s[(p - 1) mod 3]`. A fourth push overwrites the oldest
  address and a pop of an empty stack wraps the pointer (PF46 section 5). The spec works in
  PF46's slots; the netlist keeps its pointer on the top entry, so its entry `k` is PF46 slot
  `k - 1`, and the spec converts at the edges (the header of `stack_spec.rs` shows it).
* **Register file.** `rdata0 = R[raddr0]`; each write port writes its register when its enable
  is 1; reset clears all 64 bits. `XCH`, `FIM`, pair addressing, `INC`, `LD`, `ADD` and `SUB` are
  the *caller's* wiring of those ports (PF46 section 6 and PF46d section 4); the block is plain
  storage, and the literal vectors in `tests/mem.rs` exercise it the way those instructions do
  (`XCH R5` through port 0, `FIM P3` through both ports, a pair read, two-at-a-time fills).

**Sources, honestly.** PF46 section 5 and PF46d section 7 give reset (the stack entries and
pointer, all 64 register bits), and PF46 section 6.4 gives "push wins when both are asserted" and
"port 1 wins a same-register write". But section 6.4 is titled "as built" and was written from
the `ingot4-netlist` crate, so for those facts the specifications are *not* an independent
source of the netlist's behaviour (the same rules are in the headers of `stack.rs`, `regs.rs`
and `hnl-bricks-mem/src/seq.rs`). One fact is in no PF46 text: the pointer is two bits, so
the value 3 exists though it counts modulo 3. A step claim holds for every state, so the stack
spec says what the netlist does there (it indexes like 2, a push writes slot 2 and wraps to 0,
a pop goes to 2); this slice added that line to PF46 section 6.4, and it is not reachable from
reset.

**Which rung each row gets, and why.** The stack at W = 8 has 8 + 2 inputs + 1 reset and 26 flops,
37 AIG input bits; at W = 12 it has 47; the register file has 23 input bits and 64 flops, 87.
All are above `enum_bits` (24), and the engine refuses a two-form claim above `enum_bits`
(`HW10`, VER18 14.2), so each is the specification written **once**, with a `/miter` row only:
`checked`, no `exhaustive`. The engine cannot enumerate part of a netlist (no per-register or
per-port decomposition: a claim is for the whole module), so the real blocks get no
exhaustive row.

What is chosen instead is a **scaled sibling** of each: the same generator (`stack_module` and
`regfile_module` from the same code) at a size small enough to enumerate. The stack at W = 3
(17 AIG input bits) and the register file at 4 registers of 1 bit (15 bits) have a second,
independently written native-integer form (`stack_native`, `regs_native`), compared with the
symbolic form by enumeration of every input and state: those rows are `exhaustive` (`domain:
full`, 131072 and 32768 cases). The specifications are generic in the width (and, for the
register file, the register count), so the enumerated sibling cross-checks the same code the
real-width miter relies on, as the W = 8 counter does for the W = 12 one. The siblings are
models: their netlists are not Ingot-4's, and their claim ids live under `gate/ingot4/model/`
(`model/stack-d3-w3`, `model/regfile-4x1`), outside the chip-block names; no composition may cite
a model row as evidence for the W = 8/12 stack or the 16 x 4 file. They also do **not** exercise
the `0 1 10 11 2 ...` bit order (it needs W >= 11) or the `R0 R10 .. R15 R1 ..` register order
(it needs 11 or more registers): those rest on the real-width miters and on the symbol-table test.
(The register file at 4 x 1 keeps a full 2-bit address decode and both write ports; it does not
exercise data paths wider than a bit, which the 16 x 4 miter does. A 4 x 2 sibling, 21 bits, enumerates in 0.4 s in
release but made the debug `check` 10 s, so the width was cut to 1.)

**The miters do not fold** (every row says `collapsed no`): the stack spec writes the pointer
and slot update in PF46's order, with a different shape from the netlist's incrementer, decoder
and mux tree, and the register file spec applies the two write ports in turn and reads with an
AND-OR over address compares, where the netlist has a decoder, an `OR` and a mux tree.

**Flop order.** HNLF sorts flops by instance name as bytes. The stack's flops are `e0_q_0 ...
e2_q_(W-1)` then the pointer `sp_0 sp_1` (and `0 1 10 11 2 ...` inside an entry from W = 11); the
register file's are `r{r}_q_{b}`, so the registers come in the order `R0 R10 R11 ... R15 R1 R2 ...
R9`. `StackLayout` and `RegsLayout` sort the names, `tests/mem.rs` checks them against the
netlists' symbols, and a netlist with two flops swapped fails the claim.

**What is not covered.** The stack and the register file in the CPU top level (their wiring to
the decoder, `ACC` and the PC) are not part of these blocks, and neither is the fetch/top level or
multi-clock behaviour beyond the 1-induction below. The claims above hold for every state,
reachable or not; the slice-2 claims that follow state what is true of the reachable ones.

## Reset, the stack-pointer invariant, and the stack under it (slice 2; VER18 5.3, 5.5, 8.8, 12.3)

The engine now has `reset`, `invariant` and citation claims, and this program uses them.

**Reset claims** (`src/reset_spec.rs`), `<block>/reset`, one per sequential block: PC at W = 8
and W = 12, accumulator + carry, the return stack at W = 8, W = 12 and W = 3, the real 16 x 4 register file and the scaled
4 x 1 one. Each says: for **every** state (reachable or not) and every input with
`rst = 1`, one clock leaves every flop at its documented initial value. That value is all zero
for every flop (PF46 section 5 and PF46d section 7; the generators build each storage bit as an
async-reset flop with reset value 0, and the claim checks that against the netlist, flop by
flop: `conj-controls n/n`). No flop is a don't-care, so `with_dont_care` is not used (the engine
would refuse it anyway). A simulator that powers up at 0 cannot see a flop whose reset is missing;
this claim quantifies over all states and can. `tests/reset_inv.rs` removes the reset of the first,
a middle and the last flop of each of the eight blocks (a hand-built mutant: `FlopKind::Dff`, no reset
pin) and gets a counterexample on that bit each time; it gives a wrong initial value and gets one;
and the engine's `FlopSibling` mutation, which turns a DFF_R into a DFF_S (it **sets** the flop
instead of clearing it, it does not remove the reset), fails the claim on that bit too.

**The invariant** (`src/stack_inv.rs`), `inv/stack-ptr-w8`, `-w12` and `model/inv/stack-ptr-w3`:
`NOT(ptr[1] AND ptr[0])`, by 1-induction, a `/base` row (the reset image is inside it) and a
`/step` row (a clock from inside it stays inside). The netlist **does** satisfy it: the pointer
logic maps 0, 1, 2 to 0, 1, 2 under push and pop (the `at_last` correction in `stack()` wraps 2 to
0), and the engine's per-width run found no counterexample to induction. `tests/reset_inv.rs`
builds a stack with that correction removed (a `+1` with no wrap) and the step row is SAT with
`ptr = 2`, `push = 1`. The ids carry the width because an invariant claim is about one netlist;
VER18 12.3's single id `gate/ingot4/inv/stack-ptr` is one per width here.

**The stack under the invariant** (`stack-w8-under-inv`, `stack-w12-under-inv`,
`model/stack-d3-w3-under-inv`): a *new* step specification, `StackModSpec`, in PF46's own words
(push writes slot `p` and `p <- (p + 1) mod 3`; pop `p <- (p - 1) mod 3`; push wins; hold
otherwise) and with nothing about `p = 3`, stated `with_inv` citing the invariant and the reset
claim of the same block. `gen` emits its rows only together with the cited rows (VER18 8.8) and
ranks them through the closure: the miter rows are `checked`; the W = 3 enumeration is
`restricted:<inv>`, hence `tested` (the receipt's `domain` field says which invariant). The
original all-states claims (`stack-w8`, `stack-w12`, `model/stack-d3-w3`) are kept: they are
evidence about what the netlist does at pointer 3, which the pure specification does not say.
On a pointer in {0, 1, 2} `StackModSpec` is *equal* to the all-states `StackSpec`, so the under-Inv
rows are logically **entailed** by the all-states rows: their value is the cleaner PF46 statement
(nothing about a pointer value PF46 does not have), not extra proof strength. The W = 3 claim
also carries an independently written native-integer form (`stack_mod_native`: plain integers,
`(p + 1) % 3`, an array of slots), which VER18 7.5 asks of an enumerated obligation; W = 8 and 12
are above the enumeration limit and keep one form.

**The necessity control** (VER18 7.2). The engine has no `M-relax` control yet (it is listed under
its Pending section), so this program does the control as a test: `tests/reset_inv.rs`
(`without_the_invariant_the_pure_stack_is_sat_with_a_pointer_of_three`) runs the very same
`StackModSpec` against the very same netlists **without** `with_inv` and gets a counterexample whose
state has `ptr = 3` and `rst = 0`, at W = 3, 8 and 12. Dropping the invariant is what breaks the
claim; the specification's `(3 + 1) mod 3` and its read of slot `(3 - 1) mod 3` differ from what
the netlist does at 3 (it indexes like 2).

The **16 x 4 register file's reset claim** (`regfile-16x4/reset`, 64 flops, init all zero) was first
refused by the engine (`HW06`: its control search cut the candidate list at 256 before the
reset-network candidate, and 256 cell edits in that cone break nothing about reset). The engine now
reserves slots for flop edits and the reset-network edit, and the claim passes.

Only solver-independent facts are committed (digests of the netlist, the specification text and
the CNF, counts, verdict, control kind). Conflicts, checker work and the certificate id are
checked and printed at every run but not committed, so editing the solver does not turn the
receipt red.

## The whole CPU: one ISA step is one or two clocks (slice 3; VER18 5.6, 12.4; #20806)

Every claim above is about one block. `receipts/cpu.txt` (`gen-cpu`, `check-cpu`) is about the
CPU: the six blocks wired together by `ingot4_netlist::build_top`, with the fetch phase, the
instruction register and `HALTED`, **refines** the ISA step model `ingot4-isa` (#20805).

```text
   for every netlist state s with Boundary(s) and Inv(s), and ANY ROM contents and TEST input:

       s --clock 1--> s_1 --clock 2--> s_2        run 1 or 2 clocks, c = 1 or 2
       abs(s) ------ step_A(abs(s), bytes, TEST) --> abs(s_c)         the ISA model, once

       and the address on rom_addr is PC at clock 1 and PC + 1 at clock 2
```

| ingredient | as built |
|---|---|
| `step_A` | `ingot4_isa::Isa::step`, wrapped as an `hw_proof::Machine` (`src/cpu_spec.rs`, `Ingot4Machine`); 24 fields: `PC ACC CY R0..R15 stack0..2 sp HALTED` |
| `Boundary` | the fetch-phase flop is 0 (listed in the row as `bonly=phase0:...`) |
| `Inv` | the stack pointer is never 3, established again on **this** netlist (`cpu-w8/inv/stack-ptr`, a `/base` and a `/step` row) because the engine's citation rule wants the cited claim to be about the netlist it is cited by |
| `abs` | wiring only, each flop found **by name** in the flat netlist's symbol table (a renamed flop is a refusal); the stack is rotated: oracle slot `k` is kit slot `(k + 1) mod 3` |
| `ext` | `[rom_1, 0, test_1]` at clock 1, `[rom_1, rom_2, test_2]` at clock 2: the ROM bytes and `TEST` (active high) are free inputs of each clock |
| `done_1`, `done_2` | `halted OR length(b1) = 1`, and true; `length` is 2 for `JCN`, `FIM` (even), `JUN`, `JMS` and 1 for everything else, including the undefined bytes |
| `obs_1`, `obs_2` | `rom_addr` (a memory port, mandatory) is `PC` then `PC + 1`; `cy`, `halted` and `phase` (0 at clock 1, 1 at clock 2) are observed too; `dbg` is ignored here and has its own claim (below) |
| `Rst`, `Init_A` | the `rst` pin high (this kit's reset is active high; the task text says `rst_n` low); `Init_A` is the ISA model's own reset state (`State::reset`, every field 0) |
| don't-care `D` | empty: `IR` is a *control* flop. It is a don't-care **in substance**, and what justifies that is the refine row itself: `IR` is free on every boundary state (a stale `IR` read at a boundary is SAT). The second-form reset does **not** see `IR`'s reset value; `reset-all` below does |
| halted step | the identity on the whole state, `c = 1` (the ISA model's rule; the netlist holds every flop) |
| inputs | every input is classified (VER18 5.6): `rom_data` is the data input, `rst` the only reset input (`Rst` reads nothing else), `test` a control input; there is no `Env`, so the claim covers every ROM byte and both `TEST` values. The row reads `data=rom_data,reset=rst`, and `Row::supports_isa_equivalence(&["rom_addr"], &["rom_data"], &["rst"])` holds |

Per width (W = 8, the Tiny Tapeout profile, and W = 12), **six rows, emitted together or not at
all** (VER18 8.8): `inv/stack-ptr/base`, `inv/stack-ptr/step`, `reset` (the second form), `refine`,
which cites those three, and two rows that say what the refinement does not:

* `reset-all` (`reset`, first form): one `rst` clock clears **every** flop, `IR` included (PF46d
  section 7). The second-form reset the refinement cites reaches `Boundary`, `Inv` and `Init_A`;
  none of them reads `IR`, so flipping an `IR` flop's reset value leaves that claim, the invariant
  and the refinement UNSAT (a test runs it). `reset-all` sees all 113 / 129 flops: flipping any one
  reset value is SAT (tested for every flop).
* `dbg/miter` (`comb-equiv`): `dbg = halted ? R[rom_data[3:0]] : ACC`. While halted the pin reads the
  **same clock's** ROM byte, which an observation of the refinement may not read, so the
  refinement ignores `dbg` (a swapped debug mux leaves every refine row UNSAT) and this claim
  states it. It is about the CPU netlist **with its flops cut to inputs** (`cpu_dbg::dbg_cut`:
  flop `k` becomes bit `k` of a new input port `q`, the same id, every cell unchanged, only `dbg` kept).
  The row names that derived netlist; a test simulates cut and whole CPU on random states and compares.

The refinement is **monolithic**: one miter, 5,173 AND nodes at W = 8 (5,837 at W = 12), UNSAT with
a DRAT certificate that `drat-check` accepts, in about a second (see "Measured" below). The opcode-class
case split of VER18 11.2 was **not needed**. `phase` is observed: 0 at clock 1 and 1 at clock 2.

**`Inv` is decorative for this ISA model.** The refinement is UNSAT with a constant-true `Inv` too
(a test runs it), so the necessity control of VER18 12.3 (drop the invariant, expect SAT) cannot be
shown here. That is harmless: the ISA's `sp = 3` clause says what the netlist does at the unreachable
value, so the two agree there, and the pointer invariant is 1-inductive on this netlist anyway. The
invariant is stated because VER18 asks and a different `step_A` might need it.

**A separate receipt, with a tighter budget.** `receipts/cpu.txt` is generated under
`cpu::limits()`: 10,000 conflicts, 2^27 checker work, `max_refine_ands` 8,192, 200 solves, ... each
a little above what the claims measured (the route budget's 50,000 conflicts and 2^31 work are the
ceilings, not the need). The header of a receipt prints its budget (`budget reduced ...`), so the
block receipt, which keeps the route budget, is **byte for byte unchanged**.

**What the tests break** (`tests/cpu.rs`, `tests/cpu_layout.rs`, `tests/cpu_hostile.rs`, `tests/cpu_reset_dbg.rs`, `tests/cpu_sweep.rs`):

* *a wrong abstraction rotation* (the kit's own order, two others): SAT at `(c) abs field ...`; a
  rotation that is not a permutation is `HW10` before any solver runs;
* *a mis-wired gate*: every single-gate edit of the cone of `Bad` is caught, or is shown
  equivalent by the same engine (a surviving mutant is itself an UNSAT with a certificate); the
  survivors are then compared with the original on every program-reachable state shape (all
  outputs, `dbg` and `phase` included, and every flop, `IR` included), independently of the claim's
  own `Boundary` and `Inv`; the counts are in the CHANGELOG;
* *a swapped `dbg` mux*: invisible to the refinement, SAT in the `dbg` claim; a `phase` pin tied to
  0 or 1: SAT in the refinement; a stale `IR` read at a boundary (a byte mux swapped): SAT;
* *a wrong `length(b1)`* (`JUN` one byte, `SRC` two bytes, all one byte): SAT at `(b)` or `(b')`;
* *a `step_A` that differs on one opcode*: all 29 `ingot4_isa::Defect` rules are SAT at W = 12; at
  W = 8 two of them (`JcnPageOfCurrent`, `JumpDropsHighNibble`) change only bits above bit 7 and are
  shown harmless;
* *hostile receipts*: every field of a refine row altered, a wrong `mach=`, `init=`, `abs=`, a
  refine row citing a missing or foreign invariant, a missing second-form reset, rows swapped,
  widened budget: all refused (`HW09` from `check`, `HW10` from the closure).

**The model is independent of the proof.** `tests/cpu_layout.rs` reads the layout from the symbol
table and compares, on random programs at both widths, the abstract state with `TopCpu` (the
`hardware-vm` simulator, with the kit's own `oracle_stack` rotation) and with `step_scalar` (the
ISA model on numbers) at every instruction boundary, and the fetch address at every clock with
`PC` and `PC + 1`.

**What it does not say.** The ISA model is Rust, not a Warrant machine (`gate.isa-model.rust-not-warrant`);
the ROM is an over-approximation (free inputs: sound for UNSAT); the reset of the
async flops is the engine's second form, not a timing statement; the `dbg` pins and the `phase` pin
are not compared; and `Inv` is, with this ISA model, **not needed** for the refinement to hold: the
model says what the netlist does at pointer 3 as built (`sp = 3` indexes like 2), and a run with a
trivial `Inv` is also UNSAT. It is stated because VER18 12.3 asks for it and PF46's own pointer has
no value 3.

## Release-gate evidence: the receipts as assurance claim rows (VER18 8.8, 14.6; #20808)

The receipts say what each obligation reached. The release gate reads *claims*. `src/evidence.rs`
translates the one into the other, deterministically, and the translation is committed as
`evidence/hw-claims.json`:

```text
  receipts/blocks.txt  --+
                         +--> gen-evidence --> evidence/hw-claims.json --> ca-assurance-report --check-hw-claims
  receipts/cpu.txt    ---+       (check-evidence regenerates it and compares byte for byte)
```

```bash
cargo run --release -- gen-evidence     # write evidence/hw-claims.json from the committed receipts
cargo run --release -- check-evidence   # regenerate in memory, compare byte for byte (HW09-style: first differing line)
cargo run --manifest-path ../../../packages/rust/Cargo.toml -p coding_adventures_ca_assurance_report -- \
  --check-hw-claims evidence/hw-claims.json --repo-root ../../../.. --package-dir . \
  --receipts receipts/blocks.txt,receipts/cpu.txt
```

**One claim row per receipt row** (48 for the two receipts), each with:

| Field | Meaning |
|---|---|
| `method` | `enumerated` (a `domain: full` or restricted enumeration), `sat-drat` (miter, reset, refine), `induction(1)` (the base and step of an invariant) |
| `rung` | `exhaustive` (full enumeration), `tested` (restricted enumeration), `checked` (a DRAT certificate accepted by our own `drat-check`). A row that cites others ranks no higher than its weakest cited row. Nothing is above `checked` |
| `cites` | the rows a step claim or a refinement rests on |
| `assumptions` | catalogue ids from VER18 section 9.3, all open: the encoder and checker ids (`tcb.bitblast.encoding-correct`, `tcb.drat.checker-correct`) on every certificate-backed row, `gate.*` ids by kind, and for the refinement rows `gate.isa-model.rust-not-warrant` and the memory, ROM and clocking ids |
| `exhaustive` / `proof` | the enumeration's case count, or the SAT row's label (`checked`), the digest of its CNF and whether the miter collapsed |

The count: 8 enumerations (7 `exhaustive`, 1 `tested`), 30 `sat-drat` and 10 `induction(1)` rows, the
last 40 all `checked`.

The manifest records the SHA-256 of each receipt it was made from, so a receipt that changes without
`gen-evidence` makes `check-evidence` fail, and a hand-edited rung, method or assumption makes
`ca-assurance-report --check-hw-claims` fail: it recomputes every rung from the row's own method, domain,
proof block and citations, refuses an assumption id that is in neither the signed catalogue nor the unsigned
proposal `code/assumptions/ingot4-ids.proposed.json`, and refuses a certificate-backed row that omits the two
open tool-trust ids. The nine ids of the proposal are reported on every row that uses them as **open and
unsigned**; signing them is the owner's step (`code/assumptions/PROPOSED-ingot4-hardware-ids.md`).

The reader does not trust the manifest alone: it reads `receipts/blocks.txt` and `receipts/cpu.txt` with its own,
separately written parser, checks their SHA-256 and requires every row to equal its receipt line (so a manifest
edited consistently, domain and method and rung together, is refused). It also requires a kind to use its method
(`bmc` only with `bounded(N)`), at least the minimum assumptions of the row's kind and module, a closed citation
set, and reads the signed catalogue and the unsigned proposal only from the explicit `--repo-root`. The emitter
refuses the same rows itself.

### What the reader's answer rests on, and what a release gate must run

The reader re-runs no proof. A receipt file is text; what makes it true is `check` (for
`receipts/blocks.txt`) and `check-cpu` (for `receipts/cpu.txt`) regenerating it byte for byte, which
re-solves every SAT instance and re-checks every DRAT proof. So the reader's result means something
**only for receipt files that those two verbs regenerated in the same run, on the same checkout**.

That is why the reader does not let the manifest choose its receipts. The caller pins them with
`--receipts`, and the manifest's own list must equal the pinned list exactly:

```text
  attack                                                   why it fails
  ------------------------------------------------------   ---------------------------------------------
  add receipts/blocks-v2.txt with a row edited to          the manifest lists a file that is not pinned;
  `domain full`, point the manifest and its rows at it     `check` never regenerates blocks-v2.txt
  list only receipts/blocks.txt and drop the cpu rows      the manifest lists fewer files than are pinned
  keep the list, drop some rows                            every row of every pinned receipt must appear
  edit receipts/blocks.txt itself, consistently            the reader agrees with it; `check` is red
```

The last line is the point: an edit of a pinned receipt is caught by `check` or `check-cpu`, never by
the reader. The four steps are one unit. A release gate that relies on `evidence/hw-claims.json` must
run, in this order and from this directory, exactly what `BUILD` runs:

```bash
cargo run --locked --release -q -- check            # re-proves; receipts/blocks.txt byte for byte
cargo run --locked --release -q -- check-cpu        # re-proves; receipts/cpu.txt byte for byte
cargo run --locked --release -q -- check-flatten    # flattener output check (hnl-flat-check), rung tested
cargo run --locked --release -q -- check-evidence   # the manifest is the translation of those two files
cargo run --locked -q --manifest-path ../../../packages/rust/Cargo.toml -p coding_adventures_ca_assurance_report -- \
  --check-hw-claims evidence/hw-claims.json --repo-root ../../../.. --package-dir . \
  --receipts receipts/blocks.txt,receipts/cpu.txt
```

with no `--receipt` override on `check` or `check-cpu` (they must verify the files that `--receipts`
names), and with all three reader flags present: none has a default. `--repo-root` is the one trust
root. It must be strictly above `--package-dir`, and a `code/assumptions` directory in this package or
between it and the root is refused, so the package cannot supply the catalogue it is judged by.

The certificate is the digest of the obligation's CNF, not of the DRAT file: the DRAT digest depends on
`cdcl-sat`'s source (VER18 8.1), so a committed file holding it would go red on every solver edit. That a DRAT
proof of that CNF was accepted is what `check` and `check-cpu` establish on every build.

## Mutation adequacy and vacuity: is the proof suite blind anywhere? (VER18 7.6; #22224)

The receipts above say each claim holds. This section says the claim **set** is not vacuous: every
single-gate fault of the eleven block netlists and of the two CPU tops is either caught by at least one
claim or shown equivalent (`gen-mutation`, `receipts/mutation.txt`), and the constraints and start sets
the claims lean on are satisfiable and depend on the outputs they name.

| Receipt or manifest | Verb | What it holds | Cost |
|---|---|---|---|
| `receipts/mutation.txt` | `gen-mutation`, `check-mutation` | every mutant of every target: counts, who killed how many, every equivalent with its justification, vacuity rows | about 16 min on one core |
| `receipts/mutation-sample.txt` | `gen-mutation --sample`, `check-mutation --sample` | every 16th mutant: the same rows, the part BUILD re-runs | about 85 s on one core |
| `evidence/hw-adequacy.json` | `gen-adequacy-evidence`, `check-adequacy-evidence` | schema `hw-adequacy-v1`: one row per target and per vacuity row, translated from the full receipt | instant |
| `receipts/cpu-frame.txt` | `gen-cpu-frame`, `check-cpu-frame` | the first-byte frame claims (below), the claim the audit made necessary | 3 s |

The result of the full run (every mutant is killed, justified equivalent, or the run fails; there are no gaps and no unknowns):

| Target | Mutants | Killed | Equivalent |
|---|---|---|---|
| ALU | 977 | 967 | 10 |
| decoder | 828 | 821 | 7 |
| JCN condition | 44 | 44 | 0 |
| PC, W = 8 / 12 | 256 / 388 | 256 / 388 | 0 / 0 |
| accumulator + carry | 80 | 80 | 0 |
| stack, W = 8 / 12 / depth 3, W = 3 | 729 / 985 / 409 | 704 / 960 / 384 | 25 / 25 / 25 |
| register file 16 x 4 / 4 x 1 | 3008 / 264 | 3008 / 264 | 0 / 0 |
| CPU, W = 8 | 6707 | 6243 | 464 |
| CPU, W = 12 | 7191 | 6727 | 464 |

How a mutant is justified, strongest first (a justification the run cannot give makes the mutant a **gap**,
which fails `gen` and `check`; nothing is relabelled):

| Form | Meaning | Rung |
|---|---|---|
| `dead` | the edited gate reaches no output and no flop | checked (structural) |
| `exhaustive` | mutant and original agree on every input and state (small netlists) | checked |
| `sat-equal` | the same, as a SAT miter with a DRAT certificate our checker accepted | checked |
| `inv-equal` | the same wherever `Inv(s)` holds **or** the input asserts reset (`Inv OR Rst`), for the CPU's stack-pointer invariant or its frame invariant, named with the digest of the predicate asserted | checked |
| `abs-equal` | a seeded lockstep run from reset, every output and flop compared each clock, only declared don't-care flops tolerated | **tested**, not checked |

Every `equivalent` line prints its rung (`exhaustive`, `checked` or `tested`). Each CPU has 464 equivalents: 20
`dead`, 436 `sat-equal` and 8 `inv-equal` (2 under the stack-pointer invariant, 6 under the frame invariant),
and **no `abs-equal`**: the first run had six per CPU, and the frame claim (below) retires them, because the
frame invariant makes them DRAT-checked `inv-equal`. The audit offers no lockstep to any Ingot-4 netlist (the
CPU has no don't-care flop now that the frame claim compares the instruction register), so a survivor that no
checked form justifies is a gap and not a sample. Every row of the full receipt, CPU rows included, is
`checked` (blocks: `dead`, `exhaustive`, `sat-equal`).

| Target | Equivalents by form |
|---|---|
| ALU, decoder | 10 and 7 `exhaustive` |
| stack W = 8 / 12 / depth 3 W = 3 | 20 `dead` + 5 `sat-equal` each |
| CPU, W = 8 and W = 12 | 20 `dead`, 436 `sat-equal`, 2 `inv-equal` (stack pointer), 6 `inv-equal` (frame) |

### What the audit found: the first-byte frame

The first run left one survivor per width, `c96/in0-const1`. Replacing the `phase` input of the gate that
gates a register write with a constant 1 made the CPU overwrite the register pair of an `FIM` on its **first**
byte; the second byte overwrites the same pair, so no instruction boundary and no port ever differed, and the
boundary refinement of `cpu.txt` (one or two clocks equal one ISA step) is right not to fail. It was a gap in
the claim set, not an equivalent mutant. It is closed by one more claim, not by a weaker justification:

```text
gate/ingot4/cpu-w{8,12}/frame     refine, K = 1, over ANY fetch phase
   Inv:  stack pointer != 3  and  (phase = 1  ->  IR is a two-byte first byte and not halted)   (gate/ingot4/cpu-w{8,12}/frame/inv)
   one clock from any state satisfying Inv, for any ROM byte, equals
       phase 0, two-byte first byte, not halted : pc := PC + 1, phase := 1, ir := byte, everything else unchanged
       phase 0, otherwise                       : the ISA step, phase := 0, ir held
       phase 1                                  : the ISA step of (IR, byte) from PC - 1, phase := 0
```

`FrameMachine` is a one-clock wrapper **written in this crate** around `Isa::step_with`; the ISA model has no
state between the two bytes, so the first-byte frame is stated here, not by the model. Its rows say so
(`LABEL_REFINE_WRAPPED`: "one-clock step refinement of the netlist to a machine built on the ISA model ... the
first-byte frame is stated by the client, not by the ISA model") and are not a basis for
`gate.isa-equivalence`. The instruction length is the ISA's own `done_1`, not a local table (a test compares
the local table with the ISA over all 256 bytes; the table remains only for the wrong-rule tests of the test).
The frame is read off the ISA model and the design (`top.rs`: phase 0 of `JCN FIM JUN JMS` is `IR <- rom_data,
phase <- 1, PC <- PC + 1` and nothing else, and `IR` is loaded only when `next_phase` is high). It has its own
receipt so `cpu.txt` and `evidence/hw-claims.json` do not change; `ca-assurance-report` reads neither the
frame receipt nor the adequacy manifest yet (a follow-up). All six rows are UNSAT with a DRAT certificate and a
sabotage control, and `tests/cpu_frame.rs` shows that every claim of `cpu.txt` holds on the mutant while the
frame claim kills it.

### What the vacuity rows say

| Row | Checks | Result |
|---|---|---|
| `vacuity inv` | the invariant is satisfiable, **each conjunct** is falsifiable, `Rst` is satisfiable, the invariant holds at the reset image and along a 4096-clock walk that visits at least 512 distinct states (the walk resets a machine that sits idle after 4 unchanged clocks, and every 512 clocks, and prints the count as `resets`; the CPU visits 4038, the depth-3 stack model 1248); a clock with no input inside the environment is skipped and counted (`skipped`), never run on an excluded input | pass for the 4 stack-pointer invariants and the 2 frame invariants |
| `vacuity rst` | the reset predicate is satisfiable | pass for every reset claim |
| `vacuity start-set` | every start-set witness is non-empty: reset and not-reset, boundary, invariant, premise, each specification class (`case-first-byte-two-byte`, `case-first-byte-one-byte`, and `case-second-byte`, the `phase = 1` start, for the frame claim) and each clock count (`clock-1`, `clock-2` for the boundary claim) | pass for the 4 CPU refinements and 4 reset claims |
| `vacuity dependence` | for each claim (looked up **by id**) and each group it names: tying a named output bit or flop `D` to a constant fails the claim for at least one constant; for every reset claim (blocks, CPU, frame), dropping a flop's reset pin fails it; a group with no bits tested fails | pass for every claim and group, reset and reset-all claims included |

These are statements about the claims, not about the design: a mutation score bounds how blind the suite
is to a single faulty gate, it does not enumerate faults of other shapes.

**What BUILD re-derives, and what is by hand.** BUILD runs `check-mutation --sample` (about 90 s on one core),
which regenerates the sample receipt (every 16th mutant and all the vacuity rows), byte-compares it, and then
cross-checks it against the committed **full** receipt: the same `module`/`netlist`/`cells`/`flops`/`claims` per
target, a `mutants` count equal to the size of the netlist's whole mutant list as derived now, `killed + equivalent`
accounting for all of them with 0 gaps and 0 unknown, every `equivalent` line of the sample (form, rung, invariant
digest) present in the full receipt, and a **byte-equal** vacuity section. A sample row says "every sampled mutant
(1 in 16)", never "every single-site mutant". BUILD also runs `check-adequacy-evidence`, and the manifest is
written only from a complete full receipt (`mode full stride 1 offset 0`, a verifying `end` digest, 0 gaps, 0
unknown, no failed vacuity row, the full-run labels). What BUILD does **not** re-derive is the verdict of each
mutant outside the sample: the full audit is by hand, `cargo run --release -- check-mutation` (about 16 minutes on
one core), run before a release and whenever a netlist or a claim changes.

## Is the CNF the right CNF? (VER18 6.7; #22226)

The DRAT checker shows a CNF is unsatisfiable; it does not show that it is the CNF of the circuit. Two tests
close part of that gap, with no solver in either:

* `hw-proof/tests/cnf_encoding.rs` enumerates every assignment of every variable of the CNF of every cell kind,
  flip-flop kind and gate form (rung `exhaustive`).
* `tests/cnf_composition.rs` takes the 28 real SAT obligations of `receipts/blocks.txt`, rebuilds each CNF
  gate by gate from `hw_proof::obligation_aigs`, and requires it to be the encoder's CNF clause for clause, every
  clause owned by one gate, and the SHA-256 of its DIMACS to be the committed `cnf` digest (rung `tested`).

This narrows `tcb.bitblast.encoding-correct`; it does not discharge it (VER18 6.7 lists what stays open).

## The sweep of the specification: does anything notice an edit of `step`? (VER04y slice 9)

The netlist sweep above edits gates. `gen-step-mutation` edits the **specification**: the Warrant ISA machine of
`code/specs/hardware/ingot4-isa.warrant`, one small change at a time. The catalogue (`src/step_sweep.rs`, module header)
is: dual operators (parenthesised, so they cannot re-associate), negated and stuck conditions, each operand of `and`/`or`
negated or stuck, removed `not`s, flipped literal bits, moved `bit` indices and `extract` windows, exchanged arguments,
each parameter or field replaced by every other in scope of its type, and each call replaced by a call to every other
model of the same signature. It is a catalogue, not every possible specification fault. Each edit of it ends in one of:

| outcome | how it is shown |
|---|---|
| ill-typed | the checker refuses the edited document with W0301 (any other refusal is a survivor) |
| equivalent | a miter of the two `step` functions is UNSAT and `drat-check` accepts the proof (`sat-equal`; `inv-equal` where `isa_inv` holds; `ext-equal` where also the absent second byte is 0), **and** the full discharge of the edited document accepts it |
| caught by the claim, rung `tested` | at a solver witness the edited document's micro-architecture no longer matches it (run by the evaluator), or the full discharge of the edited document gives W0818 |
| caught by the netlist, rung `tested` | no claim refutation; at the witness, one point, the CPU netlist (`hnl-aig` `step64`) does not do what the edited `step` says. This is not the Warrant engine. The line records what the discharge said |
| **survivor** | none of the above, including a solver budget that ran out. The sweep fails |

The netlist is asked only after the discharge of the edited document answered `ok` or W0820. Any other code (a budget, a
fault of the engine, an unknown code) is no verdict, and the edit is a survivor.

The full discharge matters on both sides. Equivalence is judged on `isa_step` alone, and helpers such as `two_byte` also
feed the micro-architecture (`done1`, `fetch_only`), so an edit can leave `step` unchanged and break the claim. And an
edit of a helper both machines call can pass at the solver's one witness and still be refuted by the whole claim.

The committed `receipts/step-mutation.txt` holds the totals, a digest of the per-edit table, a sample of the full
discharge (every 64th catch at a point, each exactly W0818) and every line that is not a claim catch at a point. Totals:
5,730 edits, 5,674 well-typed (56 ill-typed), 5,599 caught by the claim (57 of them only by the full discharge), 60 by the
netlist (59 the claim accepts; one the discharge refuses with W0820, not a counterexample), 13 `sat-equal`, 2 `inv-equal`,
no survivor. Bounds: 8,192 edits, 10,000 conflicts per solve, 200,000 AND nodes per miter. The whole sweep takes about
4 minutes on one core; BUILD runs it once, in `check-step-mutation`. The tests check the committed receipt's document
digest, edit count, survivor count and ids without sweeping again.

## The physical boundary: one clock, reset from `rst` (A5, #22228)

`gate.single-clock-domain` and `gate.reset.async-controls-state-independent` were declared. They are now `checked` per netlist.
`hw_proof::boundary` (the generic checker, in `hw-proof` so every chip inherits it) is run by `src/boundary.rs` on **every
netlist the two proof receipts cite**: the eleven blocks, the two CPUs (`cpu-w8`, `cpu-w12`) and their two state-cut copies
(`cpu-w8-dbg`, `cpu-w12-dbg`), fifteen in all. `gen-boundary` writes `receipts/boundary.txt` (two rows a netlist, `method
structural`, `rung checked`); `check-boundary` regenerates it, compares byte for byte, and requires the set of `hnlf-sha256` ids it checked to
equal the set `blocks.txt` and `cpu.txt` cite, in both directions. BUILD runs it after `check` and `check-cpu`.

What it says: one `clk` input reaches every flop's CLK pin and nothing else reads it (no gated, derived, ripple or second clock); every
asynchronous reset or set pin is `rst` itself, a constant, or a chain of single-input `BUF`/`NOT` cells ending at one of those
(nothing with two inputs on the path, so `AND(rst, NOT rst)` is refused; no flop and no data input in its cone). In the committed
netlists every flop is a `DFF_R` whose `R` pin is the `rst` input directly (113 flops in `cpu-w8`, 129 in `cpu-w12`; a test reads the cells). The five state-free netlists (the ALU, decoder,
JCN condition and the two cut CPUs) pass vacuously, and their rows say `vacuous yes`. Vacuity is per claim: the clock row is vacuous iff
there is no flop, the reset row iff there is no `R` or `S` pin (a plain `DFF` is vacuous on the reset row only). Every row carries
`label assumes-the-boundary-checker`.

Sabotage controls (`tests/boundary.rs`, on copies of the real netlists, ten sequential ones, each must be refused):
a gated clock (an AND on `clk`), a second clock input, a flop clocked from another flop's Q, an async reset driven from a flop, an async reset
driven from a data input, a reconvergent function of the reset (`AND(rst, NOT rst)`); each is refused for its own reason (the test asserts the message); and the generic ones in `hw-proof/tests/boundary.rs` (constant clock, clock read as data, reset from the clock, a
flop hidden in the reset cone, the set pin, malformed values).

What it does not say: a statement about the netlist value, not the physical chip. The clock tree and its skew
(`gate.sequential.ideal-dff`), the board's reset timing (`gate.reset.single-clock`) and the Tiny Tapeout wrapper's 2-flop reset
synchroniser (hand-written Verilog, tested only) stay declared. `evidence/hw-claims.json` is unchanged: the release-gate reader's
tables are closed, so those rows still list both ids as open assumptions, and the boundary receipt is the evidence for them.

### The ROM latency condition (`gate.rom.latency-zero`)

Still a declared floor, not discharged. It also assumes that the hand-written Tiny Tapeout wrapper passes `rom_addr` and `rom_data`
through unregistered, and that wrapper is not in this repository. The documented condition for the demo board: the board reads the address the core presents,
presents the byte for it on the data pins, and only then drives `clk`; the byte is stable across the rising edge and the hold time, `clk` stays low
until then, and every address is answered. No firmware enforces this yet.

### The max-slew warnings

They do not come from `hnl-verilog-votes`: its `sky130_postmap` vote is a Yosys technology-mapping equivalence check with no timing
or slew analysis, and none of its records mentions slew. They come from a Tiny Tapeout GDS CI run of the wrapper `tt_um_ingot4` (since renamed `tt_um_adhithyan15_ingot4`)
(sky130A, OpenLane 2 / OpenROAD, 2026-12-21; the log is not committed). In it: global-placement `repair_design` found 15 slew and 21 fanout
violations and fixed them by inserting 55 buffers in 24 nets; `repair_timing` inserted 99 hold buffers for 103 hold-violating endpoints; the
final checkers report **no setup violation, no hold violation and no max-capacitance violation**, but `Checker.MaxSlewViolations` warns of
residual max-slew violations in the ss_100C_1v60 and tt_025C_1v80 corners (min, nom and max variants), none in the ff corners. The Tiny Tapeout flow
treats it as a warning, not an error. A max-slew violation means a net's transition time exceeds the library's `max_transition`:
a slow edge on a clock or an asynchronous reset pin is the case that matters for the ideal-flip-flop model (`gate.sequential.ideal-dff`), a slow data
edge is not harmless either: a max-transition violation puts cells outside their characterised tables, so the STA delays in the ss and tt corners are
extrapolated and the no-setup, no-hold result is weaker in exactly those corners. **Unresolved:** the log does not name the nets or the size of the excess (the `max_slew` reports were not
kept), so it is not known whether `clk` (it drives the 113 flops of the core and the flops of the reset synchroniser) or `rst` (in the wrapper the core's `rst` is driven by the synchroniser, which fans out to the 113 flops) or a data net is involved. If it is `clk` or `rst`, the fix is
in the layout flow (clock-tree or buffering configuration), not in the netlist; no design change is indicated by what is known. Keep the run's
`55-openroad-stapostpnr/*/max_slew.rpt` with the STA evidence in the wrapper slice (A5b).

## Honest status words

Boundary rows (`receipts/boundary.txt`) use the word `checked` in a **structural** sense: a total, deterministic decision by our own (uncertified) structural checker; no certificate and no independent checker; trust rests on `hw_proof::boundary` and its sabotage tests. They are not SAT rows. Every
boundary row says so with `label assumes-the-boundary-checker`, the id `tcb.hw-proof.boundary-check-correct`.

The strongest words a row can carry are `checked` (a SAT miter whose DRAT certificate our own
`drat-check` accepted) and `exhaustive` (every input of the full domain). The labels say what
they assume: the Tseitin encoder, the checker, and that the specification is a faithful reading
of PF46. Nothing here claims more, and a test scans the labels, messages, sources and this
README for the words the engine forbids (VER18 8.6).

What is **not** covered: `bmc` claims; the register-file, stack and PC claims are about the blocks (the whole CPU has its own receipt, above); the specifications are this program's
reading of PF46, written independently of the netlist but by the same author as the claims;
the oracle disagreements (PF46 makes the opcodes `0x02..0x0F`, `0xFE`, `0xFF`, `SRC` and `ISZ`
one-byte no-ops, unlike `intel4004-gatelevel`) are decided by PF46.

## Usage

```bash
cargo run --release -- gen                       # run every claim, write receipts/blocks.txt
cargo run --release -- check                     # run every claim again, compare byte for byte
cargo run --release -- check --receipt <path>    # another receipt file
cargo run --release -- gen-cpu                   # the whole-CPU refinement, receipts/cpu.txt
cargo run --release -- check-cpu                 # ... and the byte-for-byte check of it
cargo run --release -- gen-evidence              # receipts -> evidence/hw-claims.json (assurance claim rows)
cargo run --release -- check-evidence            # ... and the byte-for-byte check of it (no proof is re-run)
cargo run --release -- gen-cpu-frame             # the first-byte frame claims, receipts/cpu-frame.txt
cargo run --release -- check-cpu-frame           # ... and the byte-for-byte check of it
cargo run --release -- gen-mutation [--sample]   # the mutation audit, receipts/mutation[-sample].txt (minutes)
cargo run --release -- check-mutation [--sample] # ... and the byte-for-byte check of it
cargo run --release -- gen-step-mutation          # the sweep of the Warrant `step`, receipts/step-mutation.txt
cargo run --release -- check-step-mutation        # ... and the byte-for-byte check of it
cargo run --release -- gen-adequacy-evidence     # receipts/mutation.txt -> evidence/hw-adequacy.json
cargo run --release -- check-adequacy-evidence   # ... and the byte-for-byte check of it
cargo run --release -- gen-boundary              # clock/reset structural checks, receipts/boundary.txt
cargo run --release -- check-boundary            # ... regenerated, compared byte for byte, and bound to the cited netlists
```

Exit 0: every gate passed (and the receipt is current). Exit 1: a finding (`HW03` counterexample,
`HW09` stale receipt, ...). Exit 2: bad arguments or file trouble. `check` never trusts the file:
it regenerates the receipt (rebuild the AIG, re-solve, re-check the DRAT, re-run the controls)
and compares text; a tampered, truncated, padded, non-UTF-8 or oversized receipt is refused, not
parsed.

Measured on the committed receipt, release build, one core: `check` takes about 0.8 s and
12 MB of resident memory (the largest miter is the 16 x 4 register file's, 1603 AND nodes, 1690
variables and 4810 clauses, with 875 conflicts and 1.2 million units of checker work; the W = 8
counter's enumeration of 2^19 patterns is the next cost). `check-cpu` takes about 3.4 s and 14 MB (2.3 s measured for the first four rows a width, on a machine of
unknown relative speed; the two first-form `reset-all` claims cost about 0.4 s each: one DRAT-checked obligation per
flop). The refinement miters are 5,173 / 5,837 ANDs,
about 1 s each; the `dbg` miter 1,363 / 1,471 ANDs, about 40 ms. The debug build's `check` takes about
3.4 s. (The 4 x 2 sibling that was tried first cost 0.4 s more in release.)

## Tests

* `tests/engine.rs`: the committed receipt is current and has the rows above; **every** single-gate
  edit of each block (the whole catalogue: 514 ALU, 372 decoder, 24 JCN candidates, no cap) must be caught, none equivalent, judged against an exhaustive evaluation and each counterexample is
  replayed independently; a specification with one op's carry inverted (every op, 1 to 12) is
  caught by SAT and by enumeration, which agree on the failing pattern and on exactly 512 failing
  patterns; the same for a decoder with `halt` inverted; a wrong native form is `HW08`.
* `tests/cpu_frame.rs`: the frame receipt is current and every row is UNSAT with a control; a wrong frame (ACC cleared, PC kept, the second byte stepped from PC instead of PC - 1 in phase 1) and three wrong length rules are counterexamples; the weak invariant (stack pointer only) breaks the claim; every class, the clock and the `phase = 1` start are witnessed; the local length table agrees with the ISA over all 256 bytes; the frame rows carry the wrapped-machine label; every claim of `cpu.txt` holds on the mutant `c96/in0-const1` and the frame claim kills it.
* `tests/mutation.rs`: the verbs parse; the committed mutation receipts are closed (their `end` digest), have no gap or unknown, add up per target and name the frame claim among the killers; the adequacy manifest is the translation of the full receipt, tested for the CPUs and checked for the blocks; malformed receipts do not translate; only a complete full receipt translates (a sample, a bad `end` digest, a gap, an unknown, a failed vacuity row or a sample label is refused); the sample is cross-checked against the full receipt and every kind of staleness is refused; and a small real audit (`gen`, then `check`, which also cross-checks against the committed full receipt) is byte-exact and `check` refuses a stale or non-UTF-8 receipt.
* `tests/evidence.rs`: the committed manifest is exactly the translation of the committed receipts; every row is a claim row in receipt order; a changed receipt makes the manifest stale; no forbidden word and no rung above `checked`; the method and rung of every row against its receipt line; citations rank a row with its weakest cited row; the assumption groups of VER18 9.3; hostile receipt lines, truncated receipts and inconsistent citations are refused; the two command-line verbs, their exit codes and the usage line.
* `tests/differential.rs`: the ALU native form against `intel4004-gatelevel` (the whole CPU as the
  oracle, one instruction per ALU op) on all 8192 inputs; the decoder's `next_phase` against the
  oracle's instruction length. The oracle exposes no ALU function and its decoder flags are not
  the Ingot-4 control lines (PF46 wins by design), so the decoder is not compared line by line.
* `tests/hostile.rs`: tampered bytes, edited verdicts, truncated, extended, CRLF, non-UTF-8,
  huge-line and control-character receipts (all `HW09`, one short printable line); the file layer
  (`..`, symlink, directory, oversize, missing, unwritable); the command line.
* `tests/seq.rs`: the sequential rows and the rung each gets; port names, widths and flop counts of
  the new netlists; the flop order against the netlist's symbols; every single-gate edit of the
  W = 8 counter (99), the W = 12 counter (151) and the accumulator (20) caught, none equivalent;
  wrong specifications (load/count priority reversed at both widths, carry written every clock)
  caught by SAT and, where enumerable, by enumeration with the same failing patterns; a wrong
  native form is `HW08` and a two-form claim at W = 12 is refused.
* `tests/mem.rs`: the five memory rows and the rung each gets; ports, widths and flop counts;
  the flop order against the netlists' symbols, and a two-flops-swapped netlist fails each claim;
  every single-gate edit of the stack at W = 8 (246 candidates), W = 12 (318), the scaled stack
  (156), the register file (1052) and the scaled register file (109) is caught, the single
  exception being one equivalent mutant per stack, listed and explained in the test (the stuck-at-1
  of `NOT sp0` in `at_last`: it only changes the pointer value 3, where the increment is 0 either
  way); wrong specifications (pop beats push, a pop reading slot `p`, port 0 winning a
  same-register write) caught by SAT and, where enumerable, by enumeration with the same failing
  patterns; a wrong native form is `HW08` and a two-form claim on a real block is `HW10`; and the
  literal PF46 vectors (four pushes wrap and overwrite, the pops come back in order, push beats
  pop, a reset clears everything, `XCH` and `FIM` writes, pair reads, write-enable off keeps the
  registers, reset clears all 64 bits), each run on the netlist and the native form.
* `tests/reset_inv.rs`: the slice-2 claims. The `rst` pin of each block is the port named `rst`;
  every reset claim holds and each has an all-zero init; a wrong initial value (first and last
  flop) fails on that bit; a flop with its reset removed (first, middle, last, every block) fails; a flop set instead of reset fails; the invariant holds at W = 3, 8,
  12; a stack with no wrap on `+1` makes the invariant step SAT with `ptr = 2, push = 1` (and
  still resets); the pure stack holds under the invariant, rows cite the invariant and the reset,
  and rank through the closure; the necessity control above; a pure spec with pop removed is
  caught under the invariant (the claim has teeth); dropping the invariant or the reset from the job
  list refuses the citing claim (`HW10`).
* `tests/cpu_layout.rs`, `tests/cpu.rs`, `tests/cpu_hostile.rs`, `tests/cpu_reset_dbg.rs`,
  `tests/cpu_sweep.rs`: the whole-CPU claims above (`cpu_reset_dbg.rs`: `reset-all`, the stale `IR`,
  `phase`, the `dbg` cut and claim, the printed rung, constant-true `Inv`, `Init_A`). The sweep runs every single-gate edit of the cone of `Bad` at W = 8 (2,594 edits in four
  shards: 2,536 caught, 58 equivalent and shown to differ only on states no program reaches) and every sixth at W = 12.
* `tests/pf46_semantics.rs`: the decoder lines re-derived from instruction semantics (see above).
* `tests/specs.rs`: hand-written rows of PF46 against the models. `tests/words.rs`: forbidden
  words.

```bash
cargo test --locked --release     # about 3 s of tests, plus the 4004 oracle sweep
cargo clippy --locked --all-targets -- -D warnings
cargo run --locked --release -- check
```

## `check-flatten`: the flattener output check (A4, #22227)

The flat netlists the receipts cite are built in memory by `from_netlist`, which calls `flatten()`. That
is the open assumption `tcb.hnl.from-netlist-correct`. `check-flatten` rebuilds the hierarchical source of
each, runs `hnl-flat-check` (its own elaboration, no call to `flatten()`; checks instance paths, cell for
cell correspondence, port bindings and top ports) and binds every `netlist hnlf-sha256:` citation in all seven
files of `receipts/` (`claim` and `mutation` lines, the boundary receipt's rows included) to a checked identity. The rung is tested; the assumption stays open. The Yosys vote on the same
flattener is `hnl-flat-votes`.

* **Every cited identity is bound or refused (#22657).** On a `claim` line an identity may only be the
  value of `netlist` or `module-sha`, on a `mutation` line only of `netlist`, and it may not appear on any
  other line. An unknown or misspelled key is refused, and so is a line that writes more identities than
  were read. A claim line may omit `module-sha` only in the boundary receipt, which the command knows by
  its place in the fixed list of seven receipts, not by the header the file writes about itself.
* **13 netlists are checked.** Only 2 of them have any hierarchy (the CPU tops, one level deep); the
  eleven blocks are written flat, so for them the check confirms the converter's numbering and naming
  but gives the flattener nothing to rename or bind. The report line of each netlist prints the number
  of primitives below a module instance. Deeper hierarchies are exercised by `hnl-flat-check`'s
  randomized differential test, not by these netlists.
* **The two `*_dbg_cut` netlists are not flattened and not checked as flattenings.** They are
  recomputed as `dbg_cut` of the checked tops and accepted as exactly two `(identity, module)` pairs;
  `dbg_cut` itself is covered by its own tests only.
* **Tie to the Yosys vote.** `tests/flatten.rs` reads `../hnl-flat-votes/results/*.json`; the twin test
  in that program reads `receipts/blocks.txt` and `receipts/cpu.txt` here. Neither side can drift alone.
