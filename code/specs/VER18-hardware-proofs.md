# VER18: Hardware proofs (netlist semantics, miters, transition systems, evidence)

**Layer:** Verification, a sibling of [VER10](VER10-bit-blasting.md) (bit-blasting) and
[VER11](VER11-drat-proofs.md) (DRAT). It is the first *target* those two serve.
**Status:** Draft for review. Specification only; no code lands with this document.
**Issue:** #20796 (epic #20816, "Ingot"). Every later Ingot proof item (#20799 to #20808, #21016 to #21021)
cites this file for its definitions and its rules.
**Read first:** [VER00](VER00-verified-shipping-program.md) section 7.6.1 (this is the VER18 it names),
[VER13](VER13-assumption-catalogue.md) sections 3.7 and 4.4, [VER31](VER31-tiered-release-standard.md)
section 4, [gate-netlist-format](gate-netlist-format.md), [PF46](PF46-nibble-4-cpu.md).
**Model pipeline:** `vos-model-sat` and [VOS31](VOS31-host-model-sat.md). This specification copies
that lane's discipline (SAT with a DRAT certificate, a mandatory SAT control, a committed table of
solver-independent fields, `gen` and `check`) and does not reinvent it.

---

## 0. How to read this document

MUST, MUST NOT, SHOULD and MAY are used as in RFC 2119. A paragraph with none of those words is
explanation. Sections 3 to 11 are **normative**. Section 12 (Ingot-4) is a **worked example** and
non-normative: where it disagrees with sections 3 to 11, sections 3 to 11 win. Section 13 lists what
this document does not claim.

Notation. `s` is a state vector (the value of every flip-flop), `i` an input vector (every primary
input bit except the clock), `d(s,i)` the next state ("delta"), `o(s,i)` the outputs ("omega"). `s_k`
is the state after `k` clocks. `A` is the set of states of the specification (the ISA machine) and
`abs` maps netlist states to `A`. All bit vectors are LSB-first (`x[0]` is the least significant bit).

This document teaches as it goes. Section 3.8 builds one tiny circuit (a 2-bit counter that counts
0, 1, 2, 0, ...) and every later section returns to it, because the three ideas that matter (cut at
the flip-flops, ask a SAT solver whether the two sides can disagree, break the circuit on purpose and
watch the solver notice) fit in six gates.

---

## 1. Purpose and the one-page picture

VER00 section 7.6.1 says gate-level netlists *are* Boolean formulas, so no semantics has to be built.
A formula that is true exactly when "the netlist and the specification disagree" is a **miter**. If
the miter has no satisfying assignment, the two never disagree, for **every** input, not only the ones
a test tried. What the repository lacks is the precise contract between a netlist file and that
formula, the discipline that keeps the result honest, and the file format of the evidence. This is
that contract.

```text
  HNL (hierarchical: builder or JSON)                   spec side: Rust, word-level
        |  from_netlist (hnl-flat, #21039; uses flatten) (bit-blaster bv ops, NOT the same recipe)
        v                                                       |
  HNLF file --- hnl-aig (#20799) ----> AIG  (state bits and input bits are AIG inputs)
        |                              |   with  d(s,i), o(s,i)  as AIG edges
        |                              |                        |
        |                  +-----------+------------+-----------+
        |                  |                        |
        v                  v                        v
  cycle simulator     AIG simulation           miter  Bad(s,i)  = "they can disagree"
  (hardware-vm,       (64 patterns / word)         |  Tseitin, assumption-free CNF
   #21017)                 |                        v
        |                  |                  cdcl-sat --UNSAT--> DRAT --> drat-check (default limits)
        +---- must agree --+                        |   SAT -> counterexample -> permanent failing test
          (differential test, section 4)            |   Unknown / over budget -> NO verdict
                                                    v
                                    receipts (committed, deterministic)  --> ca-assurance-report
```

Three words are used with exact meaning throughout:

| Word | Meaning here |
|---|---|
| **claim** | A statement about one netlist, one module, one specification, with one method. Section 5. |
| **obligation** | One CNF (or one enumeration). A claim has one or more. One receipt row per obligation. |
| **control** | A deliberately broken variant of an obligation that MUST be SAT (or must fail), proving the pipeline can say "no". Section 7. |

The honest ceiling. A SAT-miter UNSAT result whose DRAT certificate our own `drat-check` accepts is
`checked` (VER31 section 4), **never `proved`**. The tool-trust ids `tcb.drat.checker-correct` and
`tcb.bitblast.encoding-correct` stay open until LRAT certificates are checked by a verified kernel
(#20814). Nothing in this document, in a receipt, or in a label is allowed to say otherwise (section 8.6).

---

## 2. Vocabulary: claim kinds, methods, rungs

### 2.1 Methods

A **method** is how an obligation is discharged. There are three in v1 and one reserved name.

| Method | What it does | Evidence it leaves | Strongest VER31 rung it can reach |
|---|---|---|---|
| `enumerated` | Evaluates the AIG on **every** assignment of its inputs with 64-pattern bit-parallel simulation and compares with the specification on each. | case count, `domain` | `exhaustive` (only if `domain` is `full`, section 2.2) |
| `sat-drat` | Builds a miter, encodes it to CNF with no assumptions, solves with proof logging, checks the DRAT with `drat-check` under `Limits::default()`. | CNF digest, DRAT (on request), certificate id | `checked` |
| `induction(k)` | Two `sat-drat` obligations, a **base** and a **step**, for a property over a transition system (section 5.5). | two rows | `checked` (all time) |
| `kernel` (reserved) | A proof term checked by a verified kernel (VER11a, #20814). Not defined here. | n/a | `proved` |

`bmc(N)` (bounded model checking, section 5.5) is **not** a fourth method but a use of `sat-drat`
whose unrolling depth `N` is part of the claim; it reaches only `bounded(N)`.

### 2.2 The `domain` of an enumeration

An `enumerated` obligation emits `domain: "full"` if and only if **all** of these hold, and
`domain: "restricted:<constraint-id>"` otherwise:

1. every AIG input bit of the module under test (primary inputs **and** state bits) was enumerated, so
   the number of patterns is exactly 2^n for n input bits;
2. no constraint (an invariant, an environment assumption) removed any pattern;
3. the comparison was against a specification evaluator that is a *separate* function from the
   circuit (section 7.5), for every output bit and every next-state bit.

VER31 section 4 makes `exhaustive` reachable only when a claim states `"domain": "full"`, and says
the gate never infers it from a case count. This document is what makes the statement true: the tool
computes `full` from conditions 1 to 3, and a test asserts that dropping one pattern or
adding one constraint changes the string. A restricted enumeration is still useful evidence, ranks as
`exhaustive-sampled` in VER29 section 6.1, and MUST NOT be printed as `exhaustive`.

### 2.3 Claim kinds

| Kind | Statement (informal) | Section | Methods allowed |
|---|---|---|---|
| `comb-equiv` | A combinational block computes its specification for every input. | 5.1 | `enumerated`, `sat-drat` |
| `step-equiv` | One clock of a sequential block (next state and outputs) equals its specification for every state and input. | 5.2 | `enumerated`, `sat-drat` |
| `reset` | From **any** state, asserting reset for one clock reaches the initial state. | 5.3 | `sat-drat` (`enumerated` if small) |
| `invariant` | A predicate is inductive: it holds after reset and is preserved by every clock. | 5.5 | `induction(k)` |
| `bmc` | A predicate holds for the first N clocks after reset, for all inputs. | 5.5 | `sat-drat` |
| `refine` | Running `c` clocks (1 to K) equals one step of the specification machine, under an abstraction, for every state in the invariant and every external input. | 5.6 | `sat-drat` |
| `partition` | A set of case predicates covers (and does not overlap on) a domain. A coverage obligation for a case split. | 11.2 | `enumerated` and `sat-drat` |

### 2.4 The rung each result lands on

The claim ladder of VER31 section 4 is `tested < bounded(N) < exhaustive < checked < proved`. The
mapping is fixed here so that no tool decides it ad hoc:

| Result | Generator row written | Computed rung (VER31) | Why |
|---|---|---|---|
| differential simulation agrees (section 4) | `example` / `property` | `tested` | sampled inputs |
| `enumerated`, `domain: "full"`, equals spec | `exhaustive: {cases, status, domain: "full"}` | `exhaustive` | the whole finite domain was checked |
| `enumerated`, restricted | `exhaustive: {cases, status}` with no `domain` | `tested` | VER31 never infers `full` |
| `bmc(N)`, UNSAT, DRAT accepted | `proof.label = "bounded(N)"` | `bounded(N)` | nothing past N clocks |
| `sat-drat` or `induction(k)` (base **and** step) UNSAT, DRAT accepted | `proof.label = "proved"` (VER31 vocabulary, see below) | **`checked`** | open `tcb.*` ids force `checked` (VER31 section 4, "tool-trust ids are always assumed") |
| any of the above with a failed control, rejected DRAT, `Unknown` | **no claim row** | n/a | section 6.5 |

The generator label `proved` is the vocabulary word VER31 and `ca-assurance-report` already expect for
"a certificate covers every input"; the **computed** rung is `checked` because the gate itself adds
the five `tcb.*` ids. The two are printed side by side (VER31 section 4, "the generator label is
printed beside the computed rung"). This is a deliberate use of the existing mechanism, not a new
claim; see open question HQ2 (section 14) for the alternative of a dedicated `checked` generator label.
Receipts (section 8) never contain the word `proved` (section 8.6); only the manifest emitter writes
it, because the report grammar requires it.

`proved-to-gate-level` (VER13 section 5.4) is **not** reachable by anything in this document: it needs
every assumption above `gate.primitives.correct` discharged, and section 9 shows several remain open
by construction.

---

## 3. Netlist semantics and the AIG

### 3.1 What `hnl-aig` accepts

`hnl-aig` (new Rust crate, #20799) turns **one HNLF file** ([hnl-flat-format.md](hnl-flat-format.md),
read by the `hnl-flat` reader) into a `bit_blaster::Aig`. It implements the semantics of this section,
which are those of HNLF section 1.5, not the semantics of any simulator, so that it is an independent
witness (section 4).

HNLF cannot express most of the rejected inputs below (a user-module cell, a second driver, an
undriven bit), and its reader refuses the rest. The table stays normative: it is what the format
excludes and why, and `hnl-aig` re-checks the rows marked "itself" without trusting the reader.

**Accepted cell types** (the BUILTIN registry of `gate-netlist-format`, "Built-in primitive cell
types"): `BUF`, `NOT`, `AND2..4`, `OR2..4`, `NAND2..4`, `NOR2..4`, `XOR2`, `XOR3`, `XNOR2`, `XNOR3`,
`MUX2`, `CONST_0`, `CONST_1`, `DFF`, `DFF_R`, `DFF_S`, `DFF_RS`.

**Rejected** (each is a finding `HW01`, never a silent approximation, never a partial import):

| Input | Why it cannot be encoded |
|---|---|
| `DLATCH` | Level-sensitive state. There is no clock edge to cut at, and "one step" has no meaning. |
| `TBUF`, and any `INOUT` port | Tri-state needs a value `Z`. The model is two-valued (section 3.6). |
| a cell whose `cell_type` is a user module | The input is not flat. Convert with `from_netlist` first (section 3.2). |
| an input pin with no connection, or a net bit with no driver | There is no `X`. An undriven bit is a design error (rule R9), not a free input. |
| a net bit with two drivers | Rule R8. Wired-OR is not modelled. |
| a combinational cycle | Rule R10. In HNLF this is one comparison per pin: a cell reads only ids smaller than its own (HNLF section 1). `hnl-aig` MUST re-check that comparison itself while building the AIG, and MUST NOT rely on the reader or a validator having run. |
| a clock pin connected to anything but one primary input, or a clock net that also feeds a non-`CLK` pin or an output | One clock, used only as a clock (section 3.5). `hnl-aig` re-checks this itself. |
| a flip-flop reset or set pin whose combinational fan-in cone reaches a flip-flop `Q` (except a designated derived reset on a reset pin, section 3.9) | Section 3.5: the asynchronous controls must be state-independent (HNLF section 1.4). `hnl-aig` re-checks this itself. |

A cell type that is valid HNL but not listed (a future registry addition) is rejected as unknown. The
importer fails closed.
In `hnl-aig` the HNLF cell and flip-flop kinds are closed enums, so an unknown kind cannot be written in
the input value at all, and the cell table is an exhaustive `match` with no wildcard arm: a kind added
to `hnl-flat` is a build failure of `hnl-aig`, not a runtime guess. Resource limits (counts and an AND
budget) are refusals too (`TooLarge`, finding `HW01`).

### 3.2 Hierarchy: convert to HNLF first

The importer reads HNLF only. A hierarchical HNL netlist reaches HNLF through `from_netlist` of the
`hnl-flat` crate (HNLF section 5.1, #21039). That converter calls `flatten()` of `gate-netlist-format`
(#21016), which inlines user-module instances and joins hierarchical names with `_`
(`parent_instance_cell`, with `_1`, `_2` suffixes where a name would repeat). The converter's port,
flop and cell orders are normative, so the same HNL netlist always gives the same HNLF bytes. Three
consequences are normative:

1. **The bound artefact is the HNLF file.** The `netlist` field of a receipt (section 8.2) is
   `hnlf-sha256:<hex>`, the SHA-256 of the HNLF file the claim was run on. That file is committed, so
   a reviewer hashes the file they can see. The HNL source it came from is committed too, and `check`
   mode re-runs `from_netlist` and requires byte-identical output.
2. **Each block has its own HNLF file.** A block claim binds to the HNLF file `from_netlist` produces
   with that block's module as the top. Its identity is the claim's `module-sha` (section 8.2).
3. **`from_netlist` is in the trusted base** for any claim that relates an HNLF file to its HNL source.
   Its correctness is the open id `tcb.hnl.from-netlist-correct` (section 9.2). It is attacked by the
   HNLF section 5.3 lock-step tests, and the converted design MUST at least read back through the
   HNLF reader, which enforces rules R8, R9, R10 and R13 by construction. A claim about the HNLF file
   alone does not depend on it.
   Slice A4 (#22227) narrows the exposure without discharging it: section 14.8.

Hierarchy preserved as data (#20798) is what makes compositional proofs possible later
(section 10); it changes nothing in the flat semantics here.

### 3.3 Combinational cells as AIG edges

Every combinational cell becomes edges of the AIG using only `and`, `or`, `xor`, `mux` and negation.
The table is **normative**: it is the cell semantics this document defines, and it must also be the
table `hnl-aig`'s cell-conformance test (section 4.3) checks against.

| Cell | Pins | AIG edge for `Y` | Truth (inputs listed) |
|---|---|---|---|
| `BUF` | A | `A` | Y = A |
| `NOT` | A | `!A` | Y = !A |
| `AND2/3/4` | A B [C [D]] | `and(and(A,B),C)...` | 1 iff all inputs 1 |
| `OR2/3/4` | A B [C [D]] | `or(...)` | 1 iff any input 1 |
| `NAND2/3/4` | | `!and(...)` | complement of AND |
| `NOR2/3/4` | | `!or(...)` | complement of OR |
| `XOR2` | A B | `xor(A,B)` | A ^ B |
| `XOR3` | A B C | `xor(xor(A,B),C)` | parity of three: 1 iff an odd number are 1 |
| `XNOR2` | A B | `!xor(A,B)` | complement |
| `XNOR3` | A B C | `!xor(xor(A,B),C)` | complement of the parity |
| `MUX2` | A B S | `mux(S, B, A)` | **Y = S ? B : A** (S = 0 selects A, S = 1 selects B) |
| `CONST_0` | none | `Edge::constant(false)` | 0 |
| `CONST_1` | none | `Edge::constant(true)` | 1 |

The `MUX2` operand order is the one most often transposed, so the table states it twice and the
conformance test pins it with the single row `(A=0, B=1, S=0) -> 0`, `(A=0, B=1, S=1) -> 1`. Note that
`aig.mux(s, t, e)` takes the *then* edge first, so the call is `mux(S, B, A)`.

Multi-input cells are folded left to right. Any fold order is logically equal; the order is fixed so
that the AIG, hence the CNF and its digest, is deterministic (section 3.7).

### 3.4 Names, widths and order

Nets have widths; the AIG has single bits. In the HNL source a net `n` of width `w` has bits
`n[0]..n[w-1]`, LSB first, and slices follow the HNL `NetSlice` convention (`range(net, msb, lsb)`
selects `lsb..=msb`). In HNLF every bit is already an integer id (HNLF section 1).

The AIG **input order is canonical**, because it fixes the variable numbering and therefore the CNF
digest in the receipts. It is the HNLF id order:

```text
  AIG inputs, in this order:
    1. the input ids in ascending order, skipping the clock id       the vector  i
       (the clock is NOT an input, because one AIG step is one clock edge;
        a reset input, if any, IS)
    2. the flop Q ids in ascending order (HNLF flop order)           the vector  s
```

Port order and flop order are fixed by `from_netlist` (HNLF section 5.1): ports in the order of the
HNL top module's `ports` list, flops sorted by flattened instance name. Primary outputs are the HNLF
output ids in file order, and are edges `o(s,i)`. Next-state edges are listed in the same order as
the state bits and are `d(s,i)`.

### 3.5 The flop cut

A clocked netlist is a circuit with feedback through flip-flops. Cut every flip-flop: its output `Q`
becomes a fresh AIG **input** (a bit of the state vector `s`), its `D` (after the asynchronous rules
below) becomes an AIG **output** (a bit of the next state `d(s,i)`). What remains is purely
combinational. One clock edge is one evaluation of that combinational function.

```text
        +------------------------------ cut here --------------------------------+
        |                                                                         |
   i -->|     +-------------------------------+                                   |
        |     |   combinational cloud (AIG)   |--> o(s,i)       primary outputs   |
   s -->|---->|                               |                                   |
 (the Q |     |                               |--> d(s,i)       the D pins        |
  pins) |     +-------------------------------+      |                            |
        |                                            v  one rising edge          |
        +----------------------------------  s' = d(s,i)  <----------------------+
```

**Cycle convention** (it matches the cycle simulator of `hardware-vm.md`, "HNL front end": inputs are
set, the network settles, the rising edge samples, the clock falls):

1. the inputs `i` are applied and held for the whole cycle;
2. the combinational logic settles; the outputs are read: `o(s,i)`;
3. at the rising edge every flip-flop samples its `D` from the state *before* the edge (sample, then
   update; a shift register moves one stage per edge);
4. the new state is `s' = d(s,i)`.

**The asynchronous controls.** `DFF_R`, `DFF_S` and `DFF_RS` have level-sensitive reset/set. While
`R = 1`, `Q = 0` and `D` is ignored, edge or not; `DFF_RS` gives `R` priority. In the cut model a
flip-flop `f` therefore has an **effective output** `q_eff` that the combinational cloud and the
outputs read, and a next-state function:

```text
  cell     q_eff (what the logic sees)       next state d_f
  -------  --------------------------------  -------------------------------
  DFF      Q                                  D
  DFF_R    !R & Q                             !R & D
  DFF_S    S | Q                              S | D
  DFF_RS   !R & (S | Q)                       !R & (S | D)
```

where `D` is the value of the `D` pin computed from `q_eff` and `i`, and `R`, `S` are the values of
the reset and set pins computed from `i`. Truth table for `DFF_RS` next state:

```text
   R S D | d_f           R has priority: R=1 forces 0 whatever S and D are.
   ------+------         S=1 (R=0) forces 1.  Otherwise the flop loads D.
   1 x x |  0
   0 1 x |  1
   0 0 0 |  0
   0 0 1 |  1
```

**Why `q_eff` and not `Q`.** If reset is asserted at the start of a cycle, the flip-flop is already
0 *during* the cycle, so every other cell that reads it sees 0 (this is what the cycle simulator's
delta propagation does). A model that fed the stale `Q` to the logic and only forced 0 at the edge
would disagree with the simulator on flip-flops without a reset pin that sit behind a reset one, and
the differential test of section 4 would catch it.

**Restrictions that keep the cut sound** (each violated is `HW01`):

* **One clock.** Every `CLK` pin is connected to the same primary input, which feeds no other kind of
  pin. A gated or divided clock is a second clock domain; the single `d(s,i)` would not exist.
* **State-independent asynchronous controls.** The fan-in cone of every `R` and `S` pin contains only
  combinational cells over primary inputs and constants. If an internally generated signal could assert `R`, then `R`
  depends on `Q` and `q_eff` is defined by a loop; the cut model has no meaning. (A synchronous
  internal reset is fine: it is ordinary `D` logic.)
  **One exception (#23051):** the output of a designated reset synchroniser may drive reset pins, as a
  second stratum of the cut. It reads state, but no loop. Section 3.9 is the whole rule.
* **Rising edge only.** HNL has no falling-edge flip-flop; none is invented.

**The initial predicate.** The power-up value is 0 in the simulator (`gate-netlist-format`, "Power-up
value is 0"), but a proof MUST NOT use that: silicon has no such guarantee, and a netlist that works
only because the simulator starts at all-zero is exactly the bug the reset claim (section 5.3) exists
to find. The initial predicate `Init` is therefore **defined through reset**, not through power-up:

```text
  Init-image  =  { d(s, i)  |  s any state,  i any input with  Rst(i) }
```

Section 5.3 proves this set is inside the intended initial region; sections 5.5 and 5.6 use it as the
base case. No claim anywhere starts from "the all-zero state".

### 3.6 The ideal-DFF assumption and the two-valued model

The cut model is exact only if flip-flops are ideal: no metastability, no setup or hold violation, no
glitch on a clock or an asynchronous pin, no ambiguous reset. This is the assumption
`gate.sequential.ideal-dff` (VER13 section 3.7), already in the catalogue as a floor. Every
`step-equiv`, `reset`, `invariant`, `bmc` and `refine` claim depends on it. A `comb-equiv` claim over a
purely combinational module does not.

Signals are two-valued. There is no `X` and no `Z`: an uninitialised flip-flop is not "unknown", it is
an **arbitrary** state (the claim quantifies over all of them, section 5), which is strictly stronger.
What the model therefore cannot see is whether a design is *safe* under X-pessimism. That is
a non-goal (section 13).

### 3.7 Determinism

The same HNLF bytes MUST produce the same AIG, the same CNF and the same digest on every machine and
every run: no hash-map iteration order, no timestamps, no thread-dependent ordering. All orders above
are HNLF id orders, and every name-based order inside `from_netlist` is by byte order of the name.
The AIG builder's structural hashing is deterministic.

### 3.8 Running example: a mod-3 counter

A 2-bit pointer that counts 0, 1, 2, 0, ... (this is Ingot-4's stack pointer, section 12). State
`q1 q0`; reset forces 0.

```text
                 +--------+
   rst --+-------|R       |       D0 = NOR2(q1, q0)     (1 only in state 0)
         |  D0 --|D DFF_R |--q0-->
         |       +--------+       D1 = BUF(q0)          (1 only in state 1)
         |       +--------+
         +-------|R       |       clk drives both CLK pins
            D1 --|D DFF_R |--q1-->
                 +--------+
```

```text
   state  q1 q0 | D1=q0  D0=NOR(q1,q0) | next q1 q0
   -------------+----------------------+-----------
     0     0  0 |   0        1         |   0  1      (0 -> 1)
     1     0  1 |   1        0         |   1  0      (1 -> 2)
     2     1  0 |   0        0         |   0  0      (2 -> 0)
     3     1  1 |   1        0         |   1  0      (3 -> 2: unreachable state, still defined)
```

Cut: state `s = (q1, q0)`, input `i = (rst)`, and with both flip-flops `DFF_R` (`R = rst`):
`d1 = !rst & q0`, `d0 = !rst & NOR(q1_eff, q0_eff)` where `q_eff = !rst & q`. The invariant
"the pointer is never 3", `Inv(s) = !(q1 & q0)`, is inductive: from 0, 1, 2 the next state is 1, 2, 0.
The row for state 3 is why an invariant is needed at all in section 5.6: the netlist does something
for state 3, and it is not what a mod-3 specification would do. Sections 5.5, 7.2 and 12 reuse this.

### 3.9 Derived reset domains (amendment, #23051)

Added 2026-12-26 by owner decision on #23051. **Specification only: no tool implements this yet.** Until
the slices of section 14.10 land, every netlist described here is still refused with `HW01`.

**The problem.** A reset button does not know when the clock ticks. A reset synchroniser (the ING05
`reset-sync` brick) asserts its output at once and releases it in step with the clock, but that output
comes from a flip-flop, so section 3.5 refuses it on any `R` pin. The most important reset path of a chip
then sits in a wrapper outside every claim.

**The amendment.** The output of **one designated reset synchroniser** MAY drive asynchronous **reset**
pins. The nets it drives are the **derived reset domain**. No other flip-flop output may drive an
asynchronous pin, directly or through logic. Every rule of this section applies **only when a
designation is present** (3.9.1). Without one nothing changes: a netlist with the same chain whose output
is read as data only is legal today, with the raw `rst_in` on the core flip-flops.

```text
                  +------ the synchroniser (designated) -------+
   rst_in ---+----|---R-----------------R                      |
             |    |   |                 |                      |
             |    1 ->[D DFF_R Q]------>[D DFF_R Q]---> NOT ---|---+--> rst_out = derived reset
   clk ------+----|----^-----------------^---------------------|   |
                  +---------------------------------------------+  |
                                                                   v R
                                              D ------------> [  core flops  ]
```

#### 3.9.1 Designation

A netlist has a derived reset domain only when the claim's job **designates** it. A designation is
`(instance, module-sha, stages)`: a direct instance of the top module, the module digest
`hnlf-sha256:<hex>` of the brick (section 8.2), and its stage count. It is accepted only when all of the
following hold; each failure is `HW01` with its own typed reason.

1. **Registered brick.** `module-sha` is the digest named by the chip's `bricks.lock` line for brick
   `reset-sync` at that parameter set (ING05 2.5), and `check` has re-verified that brick's claim.
2. **Digest of the instance.** The module of `instance`, converted module-as-top from the hierarchical
   netlist, hashes to `module-sha`. This is composition condition 10 (section 10.2).
3. **Shape in the flat netlist** (3.9.2), re-checked on the HNLF bytes the claim is about.

**Why the digest and not the name.** A module name is chosen by whoever writes the netlist. #23056 records
that brick builders reused any existing module of the right name, whatever its body, so
`reset_sync_s3` could name a circuit that releases combinationally, or that misses a flip-flop on assert.
The digest is taken over the module's bytes and every submodule it instantiates.

**What carries soundness.** HNLF is flat, so instance boundaries and module names are gone from the file a
claim binds to. The flop symbols only *locate* the candidate chain. Soundness rests on the shape check
(3), which reads structure and no names: a wrong locator can point only at a real synchroniser or be
refused. Items 1 and 2 enforce the owner's rule that the synchroniser is *the registered brick*, and tie
it to that brick's receipt: the digest is **provenance**, not soundness. A flat file with no
hierarchical source cannot satisfy items 1 and 2, so **it cannot be designated**.

**Who enforces what.** The shape alone would let any reader of HNLF inherit a weaker section 1.4 without
asking, and a driver that calls `hnl-aig` directly would skip the digest. So:

| Where | Duty |
|---|---|
| HNLF reader and validator (and `from_netlist` and the simulators) | **refuse the shape by default**; accept it only through an explicit option that the caller sets |
| `hnl-aig` | the opt-in (a designation: chain locator and `stages`), the shape of 3.9.2 and that `stages` equals the `n` found. It cannot see `bricks.lock` and checks no digest |
| `hw-proof` only | the `bricks.lock` line, the instance digest (items 1 and 2) and the brick's receipt; it writes the `derived-reset` structural row |
| every receipt row on such a netlist | **MUST cite** the `derived-reset` structural row, which binds the netlist digest, `module-sha` and `stages` |
| `check-boundary` (section 14.9) | **MUST fail** when a netlist that a receipt cites has a state-driven `R` pin and no `derived-reset` row |

The last two lines are what stop a driver that calls `hnl-aig` directly (`brick-proofs`, a future chip
crate) from emitting rows without the digest check. The row and its citation form do not exist yet; DR4
writes their grammar into this document before implementing them.

#### 3.9.2 The shape (mandatory)

With `n` stages (`2 <= n <= 8`), flops `f_0 .. f_{n-1}` and clock `clk`:

* every `f_k` is a `DFF_R` on `clk`, and all their `R` pins are one net `rho`;
* `rho` is one primary input bit other than the clock (`rst_in`), or a `BUF`/`NOT` chain from it (for
  `rst_n`);
* `D(f_0)` is the constant 1 id **itself** (not a `BUF` of it) and `D(f_k) = Q(f_{k-1})`;
* `Q(f_k)` for `k < n-1` is read by that one `D` pin;
* `Q(f_{n-1})` is read by exactly one `NOT` cell; that cell's output is the **derived reset** `delta`;
* `rst_in` is read only by the first cell of the chain to `rho` (by the `R` pins when `rho` is `rst_in`),
  each cell of that chain only by the next, and `rho` only by the `R` pins of `f_0 .. f_{n-1}`.

"Read only by" is exhaustive. `rst_in`, every cell of the chain from it to `rho`, and every stage `Q`
have **no other reader**: no cell input, no flip-flop `D`, `CLK`, `R` or `S` pin, and no output port,
beyond the ones listed.

The designated `stages` MUST equal the `n` found.

And over the rest of the netlist:

* every other flop's `R` pin is `delta`, a `BUF` chain from `delta`, or a constant. A `NOT` or any
  multi-input cell on the path is refused (two `NOT`s are equal in value and refused by rule), as is the
  raw `rst_in`;
* every `S` pin is a constant. The derived reset drives reset pins only;
* `delta` reaches no `CLK` pin, and MAY also be read as ordinary data (`D` logic, outputs).

This check is **mandatory on every netlist that uses the domain**, whatever the step claims say. A
netlist whose assert misses a *middle* flop equals the right one in whole clocks (the middle flop takes 0
from its predecessor, and the last flop is cleared anyway), so no miter rejects it; a reset pulse shorter
than the chain's refill would expose it in silicon.

**Stage count (advice, not a rule).** A real chip SHOULD use `stages = 3`: `n = 2` leaves one clock
period for the first stage to settle.

#### 3.9.3 Semantics: the cut, in two strata

No new input and no new constraint is added. `delta` is what the circuit computes: a function of `rst_in`
and the synchroniser's last state bit. Section 3.5 is applied to the synchroniser first and to everything
else second:

```text
  stratum 1 (reset from a primary input, as in 3.5)
      r        = rho(i)
      q_eff_k  = !r & Q_k
      next Q_0 = !r
      next Q_k = !r & q_eff_{k-1}

  derived reset
      delta(s,i) = !q_eff_{n-1} = rho(i) | !Q_{n-1}

  stratum 2 (every other flop whose R is delta)
      q_eff    = !delta & Q
      next Q   = !delta & D
```

The dependency order is acyclic: `delta` reads only `i` and stratum-1 state, and stratum-1 flops read
nothing from stratum 2 (their `D` pins are the constant and each other). So `d(s,i)` is still one
function, computed with no fixed point. The cycle convention of 3.5 is unchanged: at the edge where the
last stage becomes 1, the core samples with `delta = 1` (the value before the edge); the first edge at
which the core loads `D` is the next one.

**Alternative not taken.** `delta` could be a fresh AIG input. Left free, it is a sound over-approximation
but loses the fact that the core is released `n` edges after `rst_in` falls, and cannot support the
release claim of 3.9.5. Constrained to "may rise in any cycle, falls only in step with the chain", it
needs a two-cycle constraint over the chain's state that restates the gates. Using the gates is shorter
and exact.

**Example**: two stages and one core flop `t` with `D = NOT t`, `R = delta`. The state starts arbitrary
(`?`).

```text
  cycle  rst_in | Q0 Q1 t (before edge) | delta  t seen  | next Q0 Q1 t
    0      1    |  ?  ?  1             |   1      0     |      0  0  0    asserted at once
    1      0    |  0  0  0             |   1      0     |      1  0  0    held
    2      0    |  1  0  0             |   1      0     |      1  1  0    held
    3      0    |  1  1  0             |   0      0     |      1  1  1    released: first load
    4      0    |  1  1  1             |   0      1     |      1  1  0    running
    5      1    |  1  1  0             |   1      0     |      0  0  0    asserted again, same cycle
```

#### 3.9.4 Why it is sound, and what is checked and assumed

**A legal assert is a jump to a state the claims cover.** Take any assert of `rst_in` that meets the
minimum pulse width, at any moment between or on clock edges. It leaves silicon in the state "chain all
0, every `delta`-reset flip-flop 0, everything else *some* value". The claims quantify over every such
state. From there on, with `rst_in` low, silicon and the model agree edge for edge. So an assert between
edges needs no exact input trace; the "arbitrary state" quantifier covers it.

**"Some value" is an assumption.** A flip-flop outside the domain, or a memory, whose input changes
inside its setup window because of the assert may go metastable, and a metastable capture is not a model
state. `gate.reset.async-assert-settles` (section 9.2) assumes that it holds a definite 0 or 1 before the
derived reset is released; it has at least `n-1` clock periods. Two consequences bind every claim and
specification:

* outputs and memory strobes **may glitch** at an assert, so a cut memory may have been written **at any
  address with any data**. No claim of retention across reset follows from this section;
* `Init_A` **MUST NOT** constrain memory contents, or any flip-flop outside the derived domain, unless a
  synchronous load during the held clocks sets it.

**The two strata (an argument on paper).** The strata are the equations of 3.5 for these flip-flops,
evaluated in the only order in which each right-hand side is already known. So they give the same `q_eff`,
outputs and next state as zero-delay evaluation of the netlist, for every state `s` and input `i`, and an
UNSAT miter over all `s` and `i` covers every run whose inputs are held for whole cycles. This paragraph
is reasoning, not a tool result; the checked part is the differential of slice DR3 (`exhaustive` for
`n = 2, 3`, once it exists). On release `delta` is glitch-free by the shape: one inverter on one
flip-flop.

**How `gate.sequential.ideal-dff` is read.** Its signed statement says flip-flops have no metastability,
setup or hold violation, glitch or ambiguous reset. That is false **by design** of the first stage, and
of flip-flops sampling during an assert. On a netlist with a derived reset it is read as holding **except
where one of these ids states otherwise**, each of which the dependency row carries:
`gate.cdc.async-input-synchronised` (the first stage), `gate.reset.recovery-removal-met` (a recovery miss
at the chain) and `gate.reset.async-assert-settles` (captures during an assert). The signed text is not
edited.

| Point | Status |
|---|---|
| Shape of 3.9.2; one domain; one clock | **checked** per netlist, structurally (our own uncertified checker, `tcb.hw-proof.boundary-check-correct`) |
| Digest of the instance against `bricks.lock` | **checked** by `hw-proof` only (3.9.1) |
| Assert clears the core in the same cycle; release exactly `n` edges after `rst_in` falls | **checked** by the claims over the cut model (`exhaustive` on small instances) |
| The staged evaluation means what an asynchronous reset does, asserts between edges and power-up chain states included | **tested** only: against an event-driven reference (slice DR6) |
| Release of `delta` and of `rst_in` meets recovery and removal | **assumed**: `gate.reset.recovery-removal-met` |
| Every `rst_in` pulse is wide enough to clear every stage; no runt pulse | **assumed**: `gate.reset.min-pulse-width` |
| Captures during an assert settle before the release | **assumed**: `gate.reset.async-assert-settles` |
| The first stage's metastability settles before the next stage samples it | **assumed**: `gate.cdc.async-input-synchronised` |
| The clock is running and stable when `rst_in` is released | **assumed**: `gate.reset.derived-environment` (outside the model) |

A pulse on `rst_in` that lies wholly between two edges has no exact trace in the model: the closest one
(`rst_in = 1` for that cycle) releases one edge later than silicon would. The states the machine passes
through are still states the claims quantify over, but a claim that counts clocks from the pulse counts
from a sampled `rst_in`.

#### 3.9.5 Effect on the claim kinds

* **`reset` (first form).** Unchanged: `Rst(i)` is over `rst_in`, and one clock of it clears the chain and
  (through `delta = 1`) every core flop, from any state.
* **`reset` (second form).** It cannot hold as written: right after the reset clock the chain is all 0, so
  the core is not yet released and is not at an instruction boundary. A netlist with a derived reset
  replaces it with the **release obligation** (receipt row kind `reset-release`), a fixed unrolling of
  `n` further clocks:

```text
  for all s, i_0 .. i_n with  Env(i_k), k = 0..n,  and  Rst(i_0)  and  not Rst(i_k), k = 1..n :
      Idle( outputs at (s_k, i_k) ),  k = 1..n                      (nothing happens while held)
      and  Boundary(s_{n+1})  and  Inv(s_{n+1})  and  Init_A( abs(s_{n+1}) )
  where s_1 = d(s, i_0)  and  s_{k+1} = d(s_k, i_k)
```

  * **`Idle`.** The machine is outside `Boundary` during clocks `1..n`, so no `refine` step covers them.
    Every output and memory port that the refinement observes MUST be idle in `s_1 .. s_n`. The claim
    declares each port's idle value (the inactive level, for a write strobe or enable); the values are
    part of the receipt and no observed port may be left out. Without this conjunct a netlist that writes
    memory during the held clocks would pass.
  * **`n` is not chosen by the claim.** It MUST be the designated `stages`, taken from the
    `derived-reset` structural row, or a claimant could pick a large `n` to hide a slow start.
  * **Same edges, same inputs.** The rules of section 5.3 apply as they do to the second form: the same
    `Boundary`, `Inv`, `abs` and `Rst` cones as the `refine` claim that cites it (`HW10` otherwise), and,
    when a memory port is observed, `Rst` reads reset inputs only and `Env` no declared data input
    (`HW10`).
  * **`Env`** is conjoined at every clock `k = 0..n`. Its witnesses (section 6.4): `Rst and Env` is SAT,
    `Env and not Rst` is SAT, and the whole constraint set without the negated property is SAT and
    replayed.
  * **`released`.** `Boundary` includes the conjunct `released` (every stage is 1), a `boundary-only`
    conjunct (section 5.6) established by this obligation and kept by (b) under `not Rst`.
  * **Closure.** On a netlist with a derived reset, `refine` cites the release obligation. A second-form
    row is **not accepted** in its place, by the writer and by the reader. The obligation has its own
    control.
* **`invariant`, `bmc`.** Unchanged in form. An invariant MUST hold in the held clocks too, so it cannot
  assume `released`. `bmc(N)` counts from the `rst_in` clock; `N <= n` says nothing about the core and is
  refused.
* **`step-equiv`, block claims.** The state is arbitrary, so the specification states the chain: a claim
  about the core alone conditions on `delta = 0` in its specification, not in `Env` (5.4 keeps `Env` over
  inputs only).
* **Non-vacuity (6.4).** In addition: `delta = 0` is witnessed **inside the constraint set** of every
  obligation that speaks about the running core (`refine`, `step-equiv`, `invariant` step, `bmc`), so a
  core held in reset for ever cannot pass. `delta = 1` is witnessed only for `reset` and for `invariant`
  base and step: under `Boundary` (which includes `released`) and `not Rst` it is unsatisfiable, so
  asking for it on a `refine` row would fail every row with `HW07`.
* **Controls (7.1, 7.6).** A mutant that the derived-reset import refuses is not a candidate: it is
  skipped deterministically and never counted as killed by a miter. In a 7.6 adequacy row of a designated
  netlist such mutants are reported **in their own field**, `refused-by-shape`, outside `killed` and
  `equivalent`, and the score is `(killed + equivalent) / (mutants - refused-by-shape)`. The cells of the
  chain are therefore covered by the shape check and the brick's receipt only. A `drop-reset` on a core
  flop (R tied to constant 0) still imports and must be caught by the claim.

#### 3.9.6 Scope limits

* **One clock.** `gate.single-clock-domain` is unchanged; a synchroniser on a second clock is refused.
* **Exactly one derived reset per netlist.** Two chains would be exact in this zero-delay model, but they
  release or assert at different moments, so a flip-flop of one domain can change asynchronously while a
  flip-flop of the other samples it (a reset domain crossing). The model has no time and would not see
  it. A second domain needs its own amendment.
* **No chaining** (`rst_in` of the synchroniser is a primary input), **no set pins**, **no gating** (a
  software or watchdog reset of part of a chip is synchronous `D` logic).

#### 3.9.7 Decided questions (2026-12-26, from the soundness review)

| Question | Decision |
|---|---|
| Reword `gate.reset.async-controls-state-independent` and `gate.reset.single-clock`, or add ids? | **Add new ids** (section 9.2). The old statements stay: rows on netlists without a derived reset rely on them, and they would be false of a derived one |
| May the HNLF reader accept the shape while the digest is checked later? | **Yes, split**, with refusal by default in the reader and a mandatory cited `derived-reset` row (3.9.1) |
| Raw `rst_in` on a core flip-flop? | **No**, once a derived reset exists: it releases that flop without regard to the clock and makes a second reset domain. Flip-flops with a constant `R` stay legal |
| A new receipt row kind for the release obligation? | **Yes** (`reset-release`). `ca-assurance-report` fails closed on unknown kinds before any writer emits one, the row binds `stages` from the `derived-reset` row, and the closure rule lives in the reader as well as the writer |

---

## 4. Two independent engines must agree

A proof about an AIG is a proof about the importer's reading of the netlist. If the importer
misreads a cell, the proof is about the wrong circuit and the solver will happily agree with itself.
The defence is a second, independent reading, and a test that compares them.

| Engine | Where | Reads the netlist how |
|---|---|---|
| **E1: cycle simulator** | the Rust `hardware-vm` HNL simulator (#21017) | its own cell evaluation and clock-edge kernel, following `hardware-vm.md` ("HNL front end") |
| **E2: AIG evaluator** | `hnl-aig` plus `Aig::simulate` (64 patterns per word) and `Aig::eval` | the tables of section 3 |

The Python `HnlSimulator` stays untouched and nothing new depends on it (owner decision, #20816). It
MAY be run as a third vote in a developer's tests; it is never a gate.

### 4.1 The differential test (MUST exist before any `sat-drat` row is trusted)

For every netlist module with a receipt row, a test MUST run E1 and E2 on the same stimulus and
compare, at every cycle, **all outputs and all state bits**. The compare points are fixed: **outputs
are read during the cycle** (after the inputs are applied and the logic has settled, before the
rising edge: `o(s,i)`); **state is read after the edge** (`s' = d(s,i)`). A flip-flop whose reset or
set input is asserted by the loaded inputs reads back its **effective** value (`q_eff`, section 3.5):
`load_state` on a flop with `R = 1` yields 0, exactly as the async control forces it:

* **combinational module:** every input assignment if the input width is at most `MAX_ENUM_BITS`
  (section 5.1), else `2^20` assignments from a fixed-seed SplitMix64 stream;
* **sequential module:** at least 10,000 cycles from each of at least 16 starting states, with random
  inputs including the reset input (asserted with probability about 1/8), the starting states
  including the reset image, the all-zero state, the all-one state and random ones;
* the starting state is **loaded**, not reached: E1 MUST expose a way to set every flip-flop to an
  arbitrary value (`load_state`), a requirement on #21017. A simulator that can only start from
  power-up 0 cannot test the claim section 5 makes (it quantifies over all `s`) and the differential
  corpus would never leave the reachable states. If E1 lacks `load_state`, the test degrades to
  reset-reachable states and the receipts MUST say so by the row field `diff-start reachable-only`,
  which the gate treats as `tested`, not as support for a `sat-drat` row.

Any disagreement is finding `HW02`. Neither engine is "right": the cell tables of section 3.3 are the
arbiter, and the bug is fixed in whichever engine departs from them.

### 4.2 Both engines against the oracle ISA

The three-way lock-step of PF46 section 10.1 (netlist on E1, `intel4004-simulator`,
`intel4004-gatelevel`) is the *behavioural* cross-check and stays. It compares **reachable** behaviour
on golden programs; the proofs here quantify over **all** states and inputs. They are complementary,
and a disagreement between the proofs and the lock-step (a proved claim about a model that does not
match the oracles) is an `isa-model` gap, recorded as an id (section 9.2), not hidden.

### 4.3 Cell conformance

A test MUST enumerate the full truth table of every accepted cell type (at most 2^4 rows each) through
E1 (a one-cell netlist) and through E2, and compare both with the table of section 3.3. That fixes
`gate.primitives.correct`'s *consumers* (our reading of the cell) but not the assumption itself, which
is about the primitives implementing Boolean functions and is discharged only by exhaustive truth
tables of the `logic-gates` crate (VER13 section 3.7); this test says so in its output.

---

## 5. Claim kinds, defined

All quantifiers are over **every** assignment to the variables named, unless a constraint is written.
Each claim is stated, then given a miter (section 6). `spec` is the specification function the claim
cites; section 7.5 says how it must be written.

### 5.1 Combinational equivalence (`comb-equiv`)

```text
  For a combinational module M with input bits x and output bits y = M(x):
      for all x :   M(x) = spec(x)
  Miter:   Bad(x) = OR over output bits j of  ( M(x)[j]  XOR  spec(x)[j] )        assert Bad
  UNSAT  <=>  the claim holds.
```

Methods: `enumerated` (when the input width `n <= MAX_ENUM_BITS = 30`: at most 2^30 patterns, 2^24
words of 64) **and** `sat-drat`. For blocks small enough to enumerate, **both MUST be run** and MUST
agree (section 7.6, the calibration rule).

A module with internal flip-flops is `step-equiv`, not `comb-equiv`.

### 5.2 One-step sequential equivalence (`step-equiv`)

```text
  For a sequential module M with state s, inputs i, specification pair (spec_next, spec_out):
      for all s, i :   d(s,i) = spec_next(s,i)    and    o(s,i) = spec_out(s,i)
```

`spec_next` is a *specification of the block's behaviour* (for a register file: "the written
register takes the new value, all others hold"), written over the same state bits. The state is
**universally** quantified, including unreachable states. That is stronger than needed for the whole
CPU and usually *false* for blocks that rely on an invariant (a stack pointer of 3). The claim then
carries an invariant constraint `Inv` (section 5.5) and is stated over `Inv(s)`:

```text
      for all s, i with Inv(s) :   d(s,i) = spec_next(s,i)    ...
```

A `step-equiv` under `Inv` is only as meaningful as `Inv`: it MUST cite the `invariant` claim that
establishes it, and the receipt row records that id (section 8). Its `domain` is `restricted:<inv-id>`
when enumerated (section 2.2).

### 5.3 The reset claim (`reset`)

A two-valued simulator that powers up at 0 cannot show this claim: if a flip-flop lacks a reset and
the simulator starts it at 0, the design *looks* reset. The claim quantifies over **all** states:

```text
  Let D be the declared set of don't-care state bits (possibly empty; for Ingot-4 a candidate is
  the instruction register, whose value is irrelevant when the fetch phase is 0, though PF46
  section 9 resets it; each member MUST be justified, below).
  Let init be the intended initial value of every bit outside D.

      for all s, i with Rst(i) :     d(s,i)|not-D  =  init|not-D
```

and, in the **second form**, which is a **MUST** for every chip that has a `refine` claim:

```text
      for all s, i with Rst(i) :   Boundary(d(s,i))  and  Inv(d(s,i))  and  Init_A( abs(d(s,i)) )
```

`Rst(i)` is the **claim-declared reset predicate**, a predicate over input bits only (Ingot-4 may
use `rst_n = 0`; the netlist may invert it internally). It is hashed into the receipt (`iface`,
section 8.2) and has its own non-vacuity witness (section 6.4: `Rst` is satisfiable, and `Env and
not Rst` is satisfiable). `Init_A` is the specification's set of initial states (a single state for
Ingot-4); writing it as a predicate on `abs(d(s,i))` rather than `abs(d) = A0` lets a spec with
several legal initial states say so.

**`Rst` MUST read reset inputs only, in a memory-observing refinement (soundness requirement).** The
`refine` claim that cites the second form assumes `NOT Rst(i_k)` at every clock (section 5.6), so
`Rst` is an environment assumption stated by its negation. If `Rst` could read the byte the cut
memory supplies, a claimant could write `Rst = rst_pin OR <the ROM bytes my netlist gets wrong>`:
the refinement would never see those bytes, and the second form would only require that the
netlist really reset on them, which a hostile netlist does. A control pin does the same harm:
`Rst = rst_pin OR test` removes every clock with TEST high from the refinement. Therefore, when the
shared refinement observes at least one memory port, the cone of `Rst` MUST contain only bits of
inputs the claim declares **reset inputs** (section 5.6), and the cone of `Env` MUST NOT contain
any bit of a declared data input; the second-form claim is refused (`HW10`) exactly as the `refine`
claim is. For Ingot-4 the reset inputs are the `rst` pin alone.

The second form MUST be built from the **same edges** (the same `Boundary`, `Inv`, `abs` and `Rst`
cones, equal structural digests) as the `refine` claim that cites it; a reset claim proved for a
different `Boundary` or `abs` says nothing about the one the refinement uses (finding `HW10`, the
citation rule of section 8.8). The same rule applies to `step-equiv` claims stated under `Inv` and
to split claims (section 11.2). The miter is `Bad(s,i) = Rst(i) AND NOT(property)`, so
a flip-flop with no reset path is found by the solver as "there is a starting state from which one
reset clock does not reach `init`", exactly the case the simulator hides. For the mod-3 counter
(section 3.8): both next-state bits are `!rst & ...`, so with `rst = 1` the next state is 0 and the
miter is UNSAT. Now give the design a flip-flop `halted` with no reset pin and `D = OR2(halted, hlt)`
(sticky once set): a simulator that powers up at 0 and is reset sees `halted = 0` and calls the design
reset, but the miter is SAT with `halted = 1, rst = 1, hlt = 0`, because one reset clock leaves
`halted` at 1. **This is also why the citation closure exists**: a `refine` row whose cited reset
claim is missing or failed would otherwise be reported while the `HALTED`-as-plain-`DFF` bug (the
example just given) sat undetected, because the refinement alone starts from `Boundary and Inv` and
never asks how the machine gets there.

**Row identity (slice 2).** The first form is a one-obligation claim: its single row has the claim's
own id, kind `reset`, and the label of section 8.6 for `sat-drat`. The miter's constraints are `Env(i)`
and `Rst(i)` (unit clauses), `s` is free, and `Bad = OR_k (d_k XOR init_k)`; the control is a netlist
mutation, plus the whole-reset-network mutation of section 7.1 (`M-sibling` applied to every reset
pin at once) is appended to the candidates of the reset, base and bmc obligations: an invariant's base row
can be robust to any single wrong reset value (for `P = !(q1 & q0)` on the mod-3 counter, one flop reset
wrongly gives `(1,0)` or `(0,1)`, and both satisfy `P`; only the whole network sabotaged is detected). A non-empty D is
**refused with `HW10`** on the first form (its justification is the `refine` claim: see 14.5). The second
form is implemented by `Claim::reset_second_form_of` (slice 3, 14.5); the shell without a refinement is
`HW10`.

**Each member of D is justified, not asserted.** A bit may be a don't-care only if no claim that
reads it can observe it: concretely, the abstraction `abs` (section 5.6) MUST NOT read D bits on
`Boundary` states, and the refinement claim quantifies over *all* values of D bits (they are ordinary
free state variables in its miter), so a D bit that mattered would make the refinement SAT. The
reset claim states D; the refinement claim is what justifies it, so the two cite each other (section 8.8: a mutual citation is one closure group, emitted together or not at all). The receipt records `dont-care <id>`.

**Reset is asynchronous, held for the whole cycle** (section 3.5). The release of reset relative to the
clock edge is a physical matter and is assumed (`gate.reset.single-clock`, section 9.2). With a derived
reset domain the release of the *derived* reset is timed by structure in the cut model, the second
form is replaced by the release obligation (section 3.9.5), and `gate.reset.derived-environment` takes the
place of `gate.reset.single-clock`.

### 5.4 The environment

Some claims need constraints on the inputs: the reset input is 0 while an instruction runs; an input
pin is a valid bit. Every such constraint is an **environment predicate** `Env`, written in the claim,
listed in the receipt (`env <id>`), and mapped to an assumption id (section 9.2). `Env` MUST be a predicate over **input bits only**, checked structurally (the cone of `Env` contains no state bit; finding `HW10`). A constraint on the state enters only through a proved `Inv` or `Boundary`, never through `Env`: a state constraint smuggled in as an environment is an unproved assumption that makes the claim vacuous on the states it removes. A constraint the
claim relies on and the receipt does not list is a defect of the claim. An `Env` that is
unsatisfiable makes every claim under it vacuously UNSAT; section 6.4 forbids that.

### 5.5 Inductive invariants (`invariant`, `bmc`)

An invariant is a predicate `P(s)` that holds in every reachable state. The tool does not enumerate
reachable states (too many); it proves `P` **inductive**.

**1-induction** (the first target):

```text
  base : for all s, i with Rst(i) :     P( d(s,i) )                 (P holds after reset, from ANY state)
  step : for all s, i with P(s) :          P( d(s,i) )                 (P is preserved by every clock,
                                                                         the reset input free)
  Miters:  Bad_base(s,i) = Rst(i) AND NOT P(d(s,i))        Bad_step(s,i) = P(s) AND NOT P(d(s,i))
```

Both UNSAT implies `P` holds in every state reachable from the reset image, for all inputs, forever.
Note that the base uses the reset image of section 3.5, not the zero state, and the step has the reset input
free: a reset in the middle of a run is covered by the step (and by the base).

**Why the negated property is derived from the transition.** `P(d(s,i))` is the property evaluated on
the *next-state edges of the same AIG*, not a restatement of what the next state "should" be. The
lesson `a-sat-miter-must-derive-its-negated-invariant-from-the-transition` records the failure this
prevents: an arena miter that fixed the link target to the append index, excluded every out-of-range
index, then asked whether the same link could be out of range. It was UNSAT, and it proved nothing
about the append transition. In these miters `s` and `i` are shared free variables, `Inv`/`P(s)` and
`Env` are the only constraints, and `P` is asserted false on `d(s,i)`, so a transition that breaks `P`
is the satisfying assignment. Section 7.2 gives the control that checks it.

**Worked example.** `P(s) = !(q1 & q0)` on the counter of section 3.8. Step: `P(s)` leaves states
0, 1, 2; their successors are 1, 2, 0 (and 0 when `rst`), all with `P`. UNSAT. The mutant that
replaces `NOR2(q1,q0)` by `OR2(q1,q0)` sends 0 to 0, 1 to 3 (`D0 = 1, D1 = 1`): `Bad_step` is SAT with
`s = (0,1)`, `rst = 0`, whose successor `(1,1)` violates `P`. That is the control of section 7.

**Strengthened invariants (several conjuncts).** If the invariant is a conjunction
`P = P_1 and ... and P_n` (an auxiliary conjunct added because `P_1` alone is not inductive), each
conjunct gets its own rows, and **every row uses the same conjunct set `P`** as its premise:

```text
  base_j : for all s, i with Rst(i) :     P_j( d(s,i) )                     (each P_j on the reset image)
  step_j : for all s, i with P(s) :       P_j( d(s,i) )                     P(s) is the WHOLE conjunction
```

A row MUST NOT assume any other conjunct on `d(s,i)` (that would be circular: the strengthening would
be proved from its own conclusion), and MUST NOT drop a conjunct from the premise `P(s)` of another
conjunct's row (the premise is the same in every row, so the rows together prove `P` inductive). The
receipt's `iface` carries a digest of the conjunct set (the SHA-256 of the sorted per-conjunct cone
digests, with the count) so that adding or removing a conjunct changes every row's identity. The row ids
of an unnamed single predicate are `<claim>/base` and `<claim>/step`; a named conjunct's are
`<claim>/<name>/base` and `<claim>/<name>/step`. For `k > 1` the conjunction is proved **as one `P`** (one `base(k)`, one
`step(k)`), not conjunct by conjunct.

**k-induction** (later; the definition is fixed now so the vocabulary is stable):

```text
  base(k): for all s, i_0 .. i_{k-1} with Rst(i_0):   s_0 = d(s,i_0), s_j = d(s_{j-1}, i_j) :
                                                          P(s_0) and ... and P(s_{k-1})
  step(k): for all s_0, i_1 .. i_k :   P(s_0) and ... and P(s_{k-1})  ==>  P(s_k)
```

`k = 1` is 1-induction. Both UNSAT gives `checked` for all time. A "path" (all-different-states)
constraint MAY be added for completeness on finite systems but is not needed for soundness.

**Bounded model checking** (`bmc(N)`): only `base(N)` with `N` the number of clocks after reset
(the `N` states `s_0 .. s_{N-1}`, `s_0 = d(s, i_0)` being the state after the reset clock; there is one
`Rst(i_0)`, one `Env` per clock, and `Bad = OR_t NOT P(s_t)`). It
proves `P` for the first `N` clocks, labelled `bounded(N)`; it is never presented as an unbounded
result. Where induction fails (the invariant is not inductive and no strengthening is known), BMC is
the honest fallback (VER00 section 7.6.1, last row).

### 5.6 Variable-cycle refinement (`refine`)

This is the headline claim: the netlist, clocked, implements the specification machine. It is
**not** a one-clock claim, because the netlist is not one-clock-per-instruction (Ingot-4 spends 1 or
2 clocks, PF46 section 6.1; later chips spend more). The general form is chip-generic with a bound
`K`.

**The ingredients** (each is a committed, hashed artefact: the receipt row binds all of them):

| Name | Is | For Ingot-4 |
|---|---|---|
| `A`, `step_A(a, e)` | the specification machine: state set, and one step under external input `e` | the ISA model: `ACC, CY, R0..R15, PC, stack, ptr, HALTED`; `e` = the instruction bytes fetched and the `TEST` pin |
| `Boundary(s)` | the netlist states that are instruction boundaries | fetch phase = 0 |
| `Inv(s)` | an inductive invariant (section 5.5) | stack pointer `!= 3`, plus whatever else the proof shows it needs |
| `abs(s)` | the abstraction map, defined on `Boundary(s) and Inv(s)` | wiring: `PC`, `ACC`, `CY`, `R`, stack slots, pointer, `HALTED` |
| `ext(i_1..i_c)` | how the specification's external input is read from the per-clock netlist inputs | `e.b1 = i_1.rom`, `e.b2 = i_2.rom`, `e.test = i_c.test` |
| `done_k(abs(s), i_1..i_k)` | the **specification's** statement that the instruction is complete after `k` clocks; causal (depends only on inputs up to clock `k`) | `done_1 = halted or (len(b1) = 1)`, `done_2 = true` |
| `obs_k` | the specification's observation at clock `k`: **every port the core drives to a cut memory** (address, enables, write data) is MANDATORY; other observable pins are optional | `addr = PC` at clock 1, `PC + 1` at clock 2 |
| `Rst(i)`, `Init_A` | the claim-declared reset predicate over input bits, and the specification's initial states (section 5.3) | `rst_n = 0`; the reset state of the ISA model |

`c` is the least `k` in `1..K` with `done_k`. It is computed **on the specification side**, from
`abs(s)` and the inputs, not read off the netlist: otherwise a netlist that never finishes an
instruction could choose its own `c`. `done_k` and `obs_k` are checked **structurally** for causality
(finding `HW10`): the cone of `done_k` contains no input `i_j` with `j > k`, and the cone of `obs_k`
contains no input `i_j` with `j >= k` (see "memory ports" below for why `obs_k` excludes `i_k` too).

**The statement.** Let `s_0 = s` and `s_k = d(s_{k-1}, i_k)`.

```text
  for all s, i_1 .. i_K with  Boundary(s) and Inv(s) and Env(i_1..i_K) :

      (a)  done_1 or ... or done_K                                    the instruction completes within K clocks
      (b)  Boundary(s_c)  and  Inv(s_c)                               and lands on a boundary, invariant kept
      (b') for 1 <= k < c :  NOT Boundary(s_k)                        and is NOT on a boundary before that
      (c)  abs(s_c)  =  step_A( abs(s), ext(i_1..i_c) )               the abstract state commutes with one ISA step
      (d)  for k = 1..c :  o(s_{k-1}, i_k)|obs  =  obs_k(abs(s), i_1..i_{k-1})
                                                                       MANDATORY for every memory port
```

**Why (b') is needed.** (b) says the instruction ends on a boundary; it does not say the netlist was
*not* on a boundary earlier. If `Boundary` is wired to a flop that is stuck at 0 while the real phase
lives in another flop, every mid state looks like a boundary and (b) is trivially true at the end. (b')
forces the mid states to be recognised as mid: `c` is then the netlist's true clock count, not merely
the spec's wish. (b) and (b') together are the evidence for the clock-count assumption
`gate.clocking.bounded-cycles-per-instruction` (section 9.2); (a) alone only says the specification
finishes.

For Ingot-4 `K = 2`; the first byte decides `c`: a one-byte instruction executes in clock 1, a
two-byte instruction latches the first byte and executes in clock 2.

```text
  boundary state s          clock 1                clock 2
  +----------------+      +------------+         +--------------+
  | phase = 0      | -i1->| s_1        | --i2--->| s_2          |
  | abs(s) = a     |      | c = 1: done|         | c = 2: done  |
  +----------------+      |  (1-byte)  |         +--------------+
                          +-----+------+                |
                                |  c=1                  |  c=2
                                v                       v
              Boundary(s_1) and abs(s_1) = step_A(a,e)   NOT Boundary(s_1), then
                                                          Boundary(s_2) and abs(s_2) = step_A(a,e)

  between the two bars the netlist is in a "mid" state (phase = 1): (b') says it is recognised as mid;
  the claim says nothing else about it except that the second clock leads out of it.
```

**Why this is sound as a refinement.** By induction over instructions: the reset claim
(5.3, second form) puts the netlist in `Boundary and Inv` with `Init_A(abs)` (the specification's
initial states), over the same edges; the
statement above maps every such state to its next boundary after exactly `c` clocks with the
specification's next state. So every reset-started run, sampled at the boundaries, is a run of
the ISA machine, and the number of clocks between samples is the specification's own `c`. The
inputs after clock `c` are not mentioned (they belong to the next instruction), and the reset input
inside a run is covered by the reset claim, which is quantified over all states including mid states
(the refinement puts `not Rst(i_k)` in `Env`, `gate.reset.single-clock`).

**ROM cut at the port.** For Ingot-4 the program memory is external (PF46 section 7.2): the ROM data
byte is a primary *input* of the core. Each clock `k` gets its own fresh free input vector `i_k`, so
"for all ROM contents" is part of the quantification. Two things about this are normative:

1. **Over-approximation is sound for UNSAT.** The real ROM answers with a *function of the address*.
   Treating the data byte of each clock as an independent free variable allows more behaviours than
   any real ROM (for example, different bytes at the same address in two clocks). More behaviours can
   only make a miter easier to satisfy, so an UNSAT result about the free-input model holds for every
   real ROM. The cost is possible *spurious* SAT counterexamples; they are reported with a
   "realisable" flag (the two addresses differ, so a ROM can supply the stimulus), but a failing
   replay is a failure regardless (section 6.5).
2. **ROM latency zero.** The model supplies the byte in the same clock as the address. That is
   `gate.memory.abstraction` (VER13 section 3.7); a ROM that answers late is a different machine.

**Memory ports MUST be observed (soundness requirement).** For every memory cut at its port
(program ROM, RAM, I/O), every port the **core drives** (address bus, read and write enables, write
data) MUST appear in `obs_k`, and obligation (d) is **mandatory** for those ports at every clock
`1..c`. A refinement that checks only the abstract state `abs` proves "the core computes the right
next state *given whatever bytes the environment supplied*", not that it asked for the right bytes:
a netlist whose address output is tied to `CONST_0`, or is `PC xor rom[0]`, fetches the wrong
instructions and still passes (c) for the bytes it was handed, because the bytes are free inputs.
Both are counterexamples the miter must find, and both are found only if the address is observed.
A refinement without the memory-port observations MUST NOT be cited for `gate.isa-equivalence`, and
its label MUST say what it is: **"correct given supplied bytes"** (section 8.6).

**`obs_k` for a memory address MUST be a function of `abs(s)` and `i_1..i_{k-1}` only, never of
`i_k`.** The ROM is cut with zero latency (the byte of clock `k` is a free input of that same clock).
If the address of clock `k` could depend on the byte of clock `k`, the model would contain a
combinational loop through the memory that the free-input cut hides (the real ROM would have to
return a byte that determines the very address it is read at). The structural check of the cones
(above) rejects such an `obs_k`; the netlist side is checked by the same mechanism: the cone of each
memory-address output over the AIG inputs MUST NOT contain that clock's data inputs, or the claim is
refused (`HW10`).

**Every input port MUST be classified (soundness requirement).** The netlist-side check above is
only as good as the list of data inputs it is run against. A claim that observes at least one
memory port MUST therefore classify **every input port** of the netlist, exactly once, as a *data
input* (a pin the cut memory drives), a *reset input* (a pin `Rst` reads) or a *control input*
(anything else: a TEST pin, an interrupt line), exactly as every output port is classified. A port left unclassified, declared
both ways, declared twice, or not in the netlist is refused (`HW10`). The pure clock pin carries no
value and is exempt. Without this rule a claim could declare a spare pin its data input, leave the
real ROM byte unnamed, and pin that byte with an `Env`: the memory-port rule would pass over a
combinational loop through the memory. The data and the reset inputs are written in the refine
row's `iface` (`data=`, `reset=`); the control set is the remaining input ports. A claim
that observes no memory port need not classify its inputs (its row is "correct given supplied
bytes" and is never a basis), but any control input it declares is still validated.

**No assumed predicate may narrow an input (soundness requirement).** A refinement that
observes a memory port is a statement about *every content of the cut memory*, that is, about every
value of the declared data inputs at every clock. The obligation of this section *assumes* exactly
four predicates: `Boundary(s)`, `Inv(s)`, `Env(i_k)` and `NOT Rst(i_k)`. The first two read state
bits only and are re-established by (b) and by the second form of the reset claim, so they exclude
no input. The last two read input bits, and either could silently drop memory contents: `Env`
directly, `Rst` through its negation (`Rst = rst OR rom[3]` leaves only the bytes with `rom[3] = 0`,
and the second form then merely asks that the netlist reset on the others). A control input in
`Rst` is the same defect (`Rst = rst OR test` leaves only `test = 0`; for a CPU whose conditional
jump reads TEST, no taken-on-TEST branch is checked), and unlike an `Env` it would show in the row
only as a digest. Therefore, in a claim that observes at least one memory port, at any clock:
**the cone of `Rst` MUST contain only bits of declared reset inputs**, and **the cone of `Env` MUST
NOT contain any bit of a declared data input**; the claim, and the second-form reset claim built
from the same refinement (section 5.3), are refused otherwise (`HW10`). The reset inputs are
listed in the refine row (`reset=`). Nothing else the claimant
supplies is an assumption: `done_k` selects `c` but excuses no input (an input sequence on which no
`done_k` holds violates (a), and (b), (c), (d) are compared at the `c` it selects); `ext`, `obs_k`,
`step_A` and `Init_A` are compared against the netlist; the class predicates of 6.4 (ii) occur only
in non-vacuity witnesses. Those functions are the specification and are *expected* to read the
memory byte (that is what decoding is); the specification's identity is the row's `spec`. A claim
that observes no memory port is exempt from this rule: it is "correct given supplied bytes" and may
assume what it likes about the bytes.

A declared reset input of a memory-observing refinement MUST be one bit wide, and the netlist's
input ports are bounded by the same limit as its output ports (`max_refine_ports`): classes are
given per port and the row names reset ports, so a wider reset port could hide a second pin behind
the name a consumer checks.

**The consumer MUST name the memory's ports and the reset pins, and check the absence of `Env`.** The engine cannot
know which input *is* the memory's data; only the client that cites the row does. A row is a basis
for `gate.isa-equivalence` only if (a) the client names at least one memory port and the row
observed each of them, (b) the client names at least one data input and the row's `data=` list
contains each of them (for Ingot-4: the ROM data bus), (c) the client names at least one reset
input and the row's `reset=` list is **exactly** that set (an extra name is a pin `Rst` may read,
hence a pin whose values the refinement may not cover), and (d) the row carries no `Env`: an `Env`
narrows the inputs the obligation ranges over, and can pin exactly the data input whose
combinational path to a memory port the rule exists to expose. An **empty** list of required memory
ports, data inputs or reset inputs MUST be answered `false`: the rules above protect the inputs the
row lists, so a row taken at its own word could have declared a spare pin the data input, or the
real memory byte a reset input.
`Row::supports_isa_equivalence(required_memory, required_data, required_reset)` is this predicate.
It is per-row: it does not resolve citations, and is meaningful only on rows produced by `gen` or
accepted by `check`. The row carries the digest of `Rst` and the names of the inputs it may read;
that its cone lies within them is enforced by the engine when the row is generated and again
whenever it is checked. What remains the client's to judge is the *function*: `Rst` is some
satisfiable, falsifiable (6.4) function of the named reset pins, which for a single one-bit pin is
its polarity; a client that names several reset pins accepts any function of them.

What a row accepted by the predicate therefore means: *for every value, at every clock, of every
input that is not a named reset pin (every memory content, every level of every control pin), with
the reset pins where `Rst` is false, from every state reachable from reset, the netlist refines the
machine of the row's `spec`, and the named memory ports carry what the machine says.*

**The cut at the memory ports in general** (RAM, I/O, later chips) follows the same rule: a port the
core drives is an *output* `o` and part of `obs_k`; a port the core reads is a *free input* `i_k`.
The memory model is a verified-by-inspection byte array, outside the claim.

**Chip-generic form.** Nothing above is specific to 4 bits or `K = 2`. A multi-cycle chip (an
8080-class core with wait states, a GPU with lane-serial phases) supplies its own `Boundary`, `abs`,
`ext`, `done_k` and `K`. A pipelined core needs a different relation (refinement under flush,
Burch-Dill), which is outside v1 and will be a new claim kind, not an edit of this one.

**Obligations on the abstraction (structural, checked by the tool; findings `HW10`).**

* **Completeness.** Every state bit is in exactly one of: *mapped* (an `abs` field), *control* (phase,
  fetch latches), or *don't-care* (the set `D`, justified by 5.3). No flip-flop is unaccounted for. A
  flip-flop added to the netlist with no entry in the map fails the check; this is what stops a
  silently dropped state element.
* **Coverage of `A`.** Every bit of every specification field is mapped from exactly one state bit,
  and widths match.
* **No reading of D bits.** The cone of `abs` over `Boundary` states contains no D bit.
* **Cone discipline.** `Env` and `Rst` contain input bits only; when a memory port is observed, `Rst` contains bits of declared reset inputs only and `Env` no bit of a declared data input (above); `done_k` and `obs_k` obey the causality rules above.
* **Boundary-only conjuncts** (HQ8). A conjunct that is part of `Boundary` but not of the all-state inductive `Inv` is allowed only if it is established solely by the reset claim (second form; on a netlist with a derived reset, the release obligation of section 3.9.5) and by (b), and is listed individually in the receipt as `boundary-only`; it gets its own conjunct control (section 7.2). `phase` is such a conjunct. It is not folded into `Inv`.

**Generalised driver (VER04y 7.2).** The `refine` driver is not tied to a netlist:
it runs over a `TransitionSystem` (state, input, next-state and output edges, an
identity digest, a control provider and an optional replay engine). `NetlistSystem`
is the path described above; a Warrant `machine` is the second implementation
(`WarrantSystem`, VER04y). Two obligations are added for systems that have them:
**(e)** `A.inv(abs(s_c))`, the specification's own invariant, if it has one, and
**`init`**, `for all s with I.init(s): Boundary(s) and A.init(abs(s)) and
A.inv(abs(s))`, which for a system with no reset pin takes the place of the
second-form reset claim of 5.3. The netlist system keeps the (a) to (d) of this
section unchanged and has no (e) or `init` row. Section 14.7 records what moves
into the netlist system.

### 5.7 What `step-equiv` and `refine` do not cover

Outputs at clocks the claim does not observe, the order of internal events within a clock, and
anything in mid states other than the transition out of them. They are not part of the specification.

---

## 6. The miter, and what each outcome means

### 6.1 Shape (VER13 section 4.4)

Both sides are built **over the same AIG inputs**: one set of input and state variables, the netlist's
cut circuit and the specification's circuit both reading them. The miter is one edge `Bad`, true
exactly when they can disagree:

```text
   x (shared inputs, and for sequential claims the state s and the K input vectors i_1..i_K)
     |
     +----> netlist circuit  (hnl-aig)  ------\
     |                                           XOR bitwise, OR together  ---> Bad
     +----> specification circuit  (bv ops) --/
```

For refinement the netlist circuit is instantiated `K` times (copy `k` reads `s_{k-1}` and `i_k`), the
specification circuit once, and `Bad` is

```text
   mid_k  =  NOT done_1 and ... and NOT done_k            "the instruction is still running after clock k"
   Bad    =  NOT(done_1 or ... or done_K)                                              (a)
          or  OR_{k=1..K} ( c = k  and  NOT( Boundary(s_k) and Inv(s_k) ) )            (b)
          or  OR_{k=1..K-1} ( mid_k  and  Boundary(s_k) )                             (b')
          or  OR_{k=1..K} ( c = k  and  NOT( abs(s_k) = step_A(abs(s), ext) ) )       (c)
          or  OR_{k=1..K} ( (k = 1 or mid_{k-1})  and  NOT( obs_ok_k ) )              (d)
```

with `c = k` expressed as `done_k and not done_1 ... and not done_{k-1}`, and `obs_ok_k` the equality
of (d) at clock `k`. The clause `(k = 1 or mid_{k-1})` says "clock `k` is executed", i.e. `k <= c`.

### 6.2 The negated property is derived, never restated

This is the rule of the lesson above, in one sentence: **`Bad` MUST be computed from the transition
edges (`s_k = d(s_{k-1}, i_k)`), with the assumptions and the invariant as separate constraints on the
free variables, never by fixing a variable to the value the property wants and then excluding the
bad region.** Section 7.2 adds a control that targets exactly this mistake.

### 6.3 Assumption-free, one CNF per obligation

`cdcl-sat` produces DRAT proofs only for assumption-free UNSAT (an UNSAT under
`solve_with_assumptions` is not a refutation of the CNF alone). Therefore:

* the invariant, the boundary predicate, the environment and any case predicate are **built into the
  AIG as edges** and **asserted as unit clauses** (`Tseitin::assert_true`) in the CNF; they are never
  solver assumptions;
* `Bad` is asserted true as a unit clause;
* one fresh CNF per obligation (route A of VOS30 section 6.1), solved with proof logging.

The certificate id is the length-prefixed digest of VOS31 section 7.1:
`sha256( u64be(len(DIMACS)) || DIMACS || u64be(len(DRAT)) || DRAT )`. The DRAT file is not committed
(section 8.1).

### 6.4 Non-vacuity: the constraint set must be satisfiable

A miter is UNSAT for free if the constraints contradict each other: `Inv and Env and Boundary and case`
unsatisfiable makes every claim under it hold vacuously. This is the hardware form of VOS31's premise
witness (rule 4, VOS30 section 4.6). For every obligation that has constraints, the tool MUST also
solve the CNF **without `Bad`**: it MUST be SAT, and the model MUST be replayed through `Aig::eval`
(every constraint true) and, when `load_state` exists, through E1. The receipt records
`witness witnessed`. An unsatisfiable constraint set is finding `HW07`. Four additions. (i) `Rst` is satisfiable, and `Env and not Rst` is satisfiable. (ii) For a `refine`
claim the witness is required **per ISA class even when the claim is not split**: for every class
`case_j` of the specification (the same classes section 11.2 would use), `case_j and Boundary and
Inv and Env` is SAT with a replayed model. Without it, a class that `Inv` or `Env` accidentally
excludes (an opcode that cannot occur) is silently proved vacuously. (iii) A claim with an `Inv`
witnesses `Inv` itself. (iv) For a case split (section
11.2) the witness is required **per case**: a case no state can satisfy is a hole in the case list or
a mis-written predicate, and the proof of an empty case is worthless.

### 6.5 Outcomes (fail closed)

| Result | Meaning | What the tool does | Finding |
|---|---|---|---|
| UNSAT, DRAT accepted by `drat-check` under `Limits::default()`, within budget | The obligation holds. | Records the row. | none |
| UNSAT, DRAT **rejected** (or limit exceeded) | Not a proof. The obligation is too big or the solver/checker is wrong. | No row; the limit is never raised (VOS30 section 6.3). | `HW04` |
| **SAT** | A counterexample: a state, inputs and K-clock run on which the two sides disagree. | Print it; write it as a **permanent failing test** (below); no row. | `HW03` |
| `Unknown` (conflict budget exhausted) | No verdict. It is **never** a pass and never a weaker "probably". | No row. | `HW05` |
| over the checker budget (`check_work`) | no verdict | no row | `HW05` |

A SAT counterexample on a *real* claim (not a control) becomes a permanent test in the chip's
test suite: a Rust test that loads the state and inputs into E1 and into the AIG evaluator and
asserts the specification and the netlist disagree *until the bug is fixed*, after which the test
asserts agreement. It is not deleted when the fix lands; it is the regression test that the bug
cannot return.

### 6.6 Collapse

A miter between a netlist and a specification built from the same recipe can collapse during AIG
construction (structural hashing proves `Bad` is the constant false before any CNF exists). That is
not a lie, but it is not independent evidence. As in VOS31 section 7.5, the row records
`collapsed <no|constant-fold|propagation-only>`; a collapsed row maps to
`certificate_kind: "trivial-miter"` in the report (VER01), not `"miter"`. The control (section 7) is
still mandatory and still must be SAT.

### 6.7 The encoding, gate by gate, and why it composes (amendment, assurance epic #22223, slice A3 #22226)

Everything above trusts `tcb.bitblast.encoding-correct`: that the CNF which `cdcl-sat` refutes says
what the AIG says. The DRAT checker (`tcb.drat.checker-correct`) shows the *CNF* is unsatisfiable; it
cannot show that the CNF is the right CNF. This amendment makes the second half checkable. It does not
discharge the assumption; it narrows it to the statements at the end of this section.

**The one encoder.** Every obligation of this crate reaches a clause through exactly one function,
`bit_blaster::tseitin::Tseitin::lit` (called by `Tseitin::assert_true`, which `Miter::encode`, the
induction builder, the refine builder, the vacuity witness and the adequacy audit all use). There is
no second encoder to compare it with, so the checks below test *that* function, not a copy.

**The clause set of one node** (`Tseitin::lit`, the `match` on `Aig::node`). Let `v(n)` be the SAT
variable of AIG node `n`, and let the literal of an edge `e` be `v(e.node)` negated when `e` carries an
inverter. Then:

```text
  node n                   clauses emitted                 models over (v(n); v(a), v(b))
  -----------------------  ------------------------------  -----------------------------------
  False (constant, once)   [ -v(n) ]                       v(n) = 0
  Input k                  (none)                          v(n) free
  And(a, b)                [ -v(n),  la ]                  v(n) = la AND lb, whatever la, lb are
                           [ -v(n),  lb ]
                           [  v(n), -la, -lb ]             la, lb in {0,1}: 4 rows, one v(n) each
  where la, lb are the literals of the two operand EDGES (each may be inverted: 4 forms, and the
  root edge handed to assert_true may be inverted too: 2 more).
```

**Per-cell statement (exhaustive).** For every one of the 19 combinational cell kinds that `hnl-aig`
imports (`CellKind::ALL`, arity 1 to 4, so every width 1 to 4 that a pin list can take), and every
flip-flop kind (`DFF`, `DFF_R`, `DFF_S`, `DFF_RS`, section 3.5), the test `hw-proof/tests/cnf_encoding.rs`
builds the one-cell (or one-flop) netlist, imports it, encodes the cone of **every port edge** through
`Tseitin::lit`, and enumerates **every** assignment to **every** CNF variable, auxiliary ones included
(the solver is not used). It then requires, for the satisfying assignments projected onto the ports:

1. every row of the cell's truth table (written in the test from section 3.3, not from `cells.rs`) is
   the projection of some satisfying assignment (completeness);
2. no other port assignment is the projection of a satisfying assignment (soundness);
3. each row has exactly **one** extension to the auxiliary variables (the clauses define the gate
   variables, they do not merely allow them; this is what lets a miter assert `Bad` as a unit).

For a flip-flop the ports are the state variable `q` (a bit of `s`, an AIG input), `R`, `S`, `D`, the
effective output `q_eff` and the next state `d_f`, and the table is the one of section 3.5. Reset is
therefore not a clause of the CNF at all: it is the AIG function `!R & (S | x)` of section 3.5, and
what is checked is that its encoding is the table row by row. The same enumeration is repeated through
the real claim path (`hw_proof::obligation_aigs`, replayed through `Tseitin`, equal to `obligation_cnf`,
on a comb claim whose specification is the cell's table as a sum of minterms), by unit propagation from every
input row (a routine the test first checks against the enumeration on every row of every cell): the CNF
has no model at all, and the CNF of the complemented table has exactly one model per row. The bit-vector
operations `and or xor add sub eq ult ite` of `bit_blaster::bv` that the specification side uses are checked the
same way at widths 1 to 4 against their integer meaning.

Also enumerated: the four operand-inversion forms of `And`, the inverted root edge, the constant node,
and an input node, which are the only node forms `Aig` has (`Node::{False, Input, And}`).

**Composition (why the whole CNF is the conjunction of the node clause sets).** Let `R` be the list of
root edges a miter asserts (`Env`, `Inv`, `Bad`, in that order, those that exist), and `N` the set of
nodes in their cones. The claim is

```text
  CNF(R)  =  U over n in N of clauses(n)   U   { [ lit(r) ] : r in R }          (as a multiset)
```

with one variable per node of `N` and no other variable. The reasons, each of which the code makes
visible and `ingot4-proofs/tests/cnf_composition.rs` checks on the real Ingot-4 netlists:

* **Shared variables.** `Tseitin` keeps one `var_of[n]` per node and encodes a node only when it is
  `None`, so two gates that read the same node read the same variable, and a node reached by two roots
  (or by `Env` and again by `Bad`) is encoded once. `v` is injective by construction (each is a
  `fresh_var`), and its domain is exactly `N`.
* **No clause spans two gates except through shared net variables.** A clause emitted for node `n`
  mentions `v(n)` and the variables of `n`'s two operand nodes, nothing else. Two different gates meet
  only in a variable that both name, which is a net.
* **Constants.** Node 0 is encoded once, as its own variable pinned false by a unit clause. The edge
  `Edge::TRUE` is that variable's negative literal, `Edge::FALSE` its positive literal; neither costs a
  gate. A cone that never reaches the constant never creates it.
* **Outputs.** `assert_true(e)` adds the unit clause `[lit(e)]` after the cone, nothing more; an
  inverted edge adds the negative literal. A property with several roots is the conjunction of the
  units.
* **Semantics.** By induction in node order (operands before gates, which `Aig` guarantees): given any
  assignment to the input variables there is exactly one extension that satisfies every `clauses(n)`,
  it gives `v(n)` the value `Aig::eval` gives node `n`, and the units then select exactly the inputs on
  which every root is 1. That is the equisatisfiability the miter needs, and the model read back from
  the solver (`Tseitin::input_value`) is the input the AIG evaluates to a counterexample.

**What the composition test checks, and what it does not.** On each of the 28 SAT obligations of the committed
Ingot-4 block receipt (`comb-equiv` and `step-equiv` miters, reset claims, invariant base and step rows, and the
step claims stated under an invariant, so that `Inv` or reset-constraint roots exist), it (a) re-encodes the obligation's AIG
(`hw_proof::obligation_aigs`) through `Tseitin` and requires the SHA-256 of the DIMACS of that CNF to equal the
`cnf` field of the committed row of the same id (and `hw-proof/tests/obligation_aigs.rs` requires the same of the row
`prove` writes), so the CNF analysed is the CNF that was solved; (b) derives `N` by its own depth-first walk and
requires `v` to be a bijection from `N` onto the variables `1..=num_vars`; (c) rebuilds the clause multiset gate by
gate from the node table above, in the test, and requires it to equal the encoder's multiset, modulo the renaming
`v`; (d) requires every clause to have exactly one owner gate (its topologically last node), to mention that
gate's variable and no variable outside the gate's two operands, and the unit clauses to be exactly the constant pin
and the roots; and (e) checks, on 256 random input vectors per obligation, that the circuit's own node values
(`Aig::simulate`) satisfy every gate clause. It also refuses a missing, a duplicate, a cross-gate and a
polarity-flipped clause (a manual one-clause mutation of the real encoder failed it when it was written; no committed test does that). It is a structural check on the
obligations listed, rung `tested`; it is not a statement about every AIG, and it does not look at the solver, the
DIMACS writer or the DRAT checker.

**What stays open.** `tcb.bitblast.encoding-correct` still covers: that `Aig::and` (structural
hashing and the simplifications) builds the function it is asked for (`bit-blaster` tests, and the
differential of section 4 for the netlist side); that the AIG lowering of each cell is its table
(`hnl-aig/tests/cell_conformance.rs`, section 4.3: that is the AIG-level twin of the per-cell statement
above, and the per-cell statement here is the CNF-level one); the DIMACS writer; the proof-carrying
solver path. Neither the composition test nor the ABC vote touches the whole-CPU `refine` obligations
(`receipts/cpu.txt`, `cpu-frame.txt`): `obligation_aigs` refuses them, so their encoding is covered by the per-cell
statement alone. The word for the per-cell statement is `exhaustive`, for the composition test `tested`;
neither raises a row's rung.

### 6.8 An independent vote on the miters: ABC (amendment, slice A3 #22226)

`yosys-abc` (ABC from the Yosys distribution) shares no code with `bit-blaster`, `cdcl-sat` or `drat-check`. The
program `code/programs/rust/ingot4-abc-votes` writes each SAT obligation that `ingot4-proofs` checks (the 28 of
section 6.7: miters, reset claims, invariant base and step rows; the `refine` receipts are out of scope because
`obligation_aigs` refuses them) as a **binary** AIGER file (ABC reads no other spelling) whose single output is the
AND of the edges the CNF asserts (`Env`, `Inv`, `Bad`; `hw_proof::obligation_aigs` gives them, before Tseitin), and
has ABC decide it:

```text
  yosys-abc -c "read_aiger <file>.aig; strash; iprove"      combinational: every one of these is a
  yosys-abc -c "read_aiger <file>.aig; strash; dsat"        one-clock transition obligation, so the
                                                            state is part of the input vector and no
                                                            sequential engine (pdr, dprove) is needed
```

`iprove` (combinational equivalence of the output with constant 0) and `dsat` (a SAT call on the output) are two
separate ABC engines; the vote needs both to say the same thing as our solver. Every obligation also has a
**control**: the first sabotage (section 7.1 mutants; for an obligation that starts from the reset image, the
flip-flop edits first and then the whole reset network at once, as the prover offers it) that our own pipeline
reports SAT, exported the same way, which ABC must also report SAT. A vote that cannot say "no" is not a vote.

The file is decoded again and compared with the AIG it was written from before it is hashed (the exporter is
new code): every decoded gate must be the operand pair of the AIG node it was written from, and its value must equal
that node's value on 64 x 6 input vectors. The comparison is per gate because a miter's output is 0 on every input
by design, so an output-only comparison would compare 0 with 0 and let a slip inside the circuit through. The receipt `receipts/abc-votes.txt` (56 rows: a `miter` row and a `control` row per obligation, each
with the SHA-256 of the AIGER file, the SHA-256 of the DIMACS of the CNF, our verdict and ABC's two) is committed and
**byte-checked** by `check`, which needs no ABC (CI does not have it): it regenerates every AIGER file in memory,
hashes it, re-solves it with the in-repository solver, requires a `miter` row's `cnf` to equal the committed block
receipt's, and fails when any hash, count or verdict differs, when a row is missing, extra or reordered, or when any
committed ABC verdict differs from ours. `gen` writes the files; `votes.sh` runs ABC locally; `record` reads ABC's
logs and refuses to write if anything disagrees. The words for the receipt are *agree* and *disagree*; an ABC vote is
an **external vote** and does not raise any row's rung (section 2.4). `check` cannot tell whether ABC was ever run; it shows only that
the recorded rows are for exactly these bytes (each control being the first sabotage the search finds, and the tool
line an ABC banner) and match the in-repository verdict. `votes.sh` must be rerun locally.

---

## 7. Controls: sabotage, and calibration

A result that cannot be wrong is not evidence. Every UNSAT obligation has a **control**: a
deliberately broken variant of the *same* obligation, built by the *same* code path, that MUST be SAT.
If the control is UNSAT the obligation proved nothing (the miter, the constraints, or the property is
vacuous) and the row is not written (`HW06`).

### 7.1 The mutation catalogue

A mutation is a deterministic, named edit. v1 has these:

| Id | Edit | Targets |
|---|---|---|
| `M-sibling` | replace one cell's type by its logical sibling: `AND`/`OR`, `NAND`/`NOR`, `XOR`/`XNOR`, `AND`/`NAND`, `OR`/`NOR`; swap `A` and `B` pins of a `MUX2`; flip a `DFF_R` to `DFF_S` | a flipped gate |
| `M-invert` | insert a `NOT` on the output net of one cell | an inverted net |
| `M-stuck` | replace one cell by `CONST_0` or `CONST_1` | a stuck net |
| `M-spec` | edit the specification side (a model function off by one, a flag with the wrong polarity) | a wrong spec |
| `M-relax` | drop one constraint (a conjunct of `Inv`, an `Env` predicate) | a missing precondition |

`M-sibling` and `M-invert` and `M-stuck` are netlist edits (the mutant netlist is a new HNL module,
imported by `hnl-aig` like any other). `M-spec` edits the spec circuit. `M-relax` edits the miter.

### 7.2 The rules

1. **Every UNSAT row has a control, and the mandatory control is a netlist mutation.** For
   `comb-equiv`, `step-equiv`, `reset`, `refine` and `invariant` the mandatory control is a
   mutation of the **netlist** (`M-sibling`, `M-invert`, `M-stuck`; for an `invariant`, of the
   transition, e.g. `NOR2 -> OR2` in section 5.5). `M-spec` (editing the specification side) and
   `M-relax` (dropping a precondition) are **additional** controls, never a substitute: a pipeline
   that only ever sabotages its own specification could not notice that the netlist import is blind.
   `M-relax` is a second control for rows whose constraints are load-bearing, as the lesson prescribes
   ("relax an actual precondition or mutate the transition").
2. **Deterministic selection.** Candidate mutations are tried in a fixed order: cells by hierarchical
   name in UTF-8 order; for each cell, the `M-sibling` options in the order of the table above, then
   `M-invert`, then `M-stuck`. **Candidates are restricted to the cone of influence of `Bad`** (a
   cell with no path to `Bad` cannot change the verdict, and trying it only produces a useless
   UNSAT). The control is the **first candidate that makes the obligation SAT**. The receipt records
   its index and the mutation id. A candidate that stays UNSAT is not a failure; it marks redundant
   logic (listed in the uncommitted report). **A candidate that returns `Unknown` is `HW05`** (no
   verdict), never skipped: skipping on a budget would make the recorded index depend on the solver.
   UNSAT and SAT are definitive, so the index is solver-independent. If none of the first 256
   candidates in the cone yields SAT, the row is `HW06`. **For the reset, base and bmc obligations, up to half of the
   256 slots are reserved for flop edits, plus one for the whole-reset-network edit.** The cell
   edits keep the rest, at least half. A reset on `DFF_R` flops cannot be broken by a cell edit in
   the `D` logic, because the reset pin overrides `D`; only a flop edit, a reset-network edit or a
   cell in the reset path (an `rst_n` inverter, for instance) can. Without the reservation, the
   Ingot-4 16 x 4 register file (64 flops) was `HW06` with a correct netlist. Comb, step and
   invariant-step obligations keep the plain order. A list strictly under the cap is the same
   either way.
   **Per-conjunct controls (MUST).** Beyond the first-kill control, **for each compared conjunct**
   there MUST be a control whose counterexample differs in *that* conjunct: each `abs` field (and each
   bit group of it), `Boundary`, `Inv`, the clause (b'), each `obs` port, and `done` (clause (a)). A
   spec-side flip of that field (or negation of that conjunct's property edge) suffices; the model
   is checked to violate that conjunct and no other. The receipt records `conj-controls k/n`
   (`k` killed of `n` conjuncts, which MUST be equal). One control proves only that *something* is
   compared, not that *each* thing is.
   **Do not over-trust this field.** The per-conjunct control is a MUST because it is cheap and it
   catches a builder that drops a conjunct; it is **not independent evidence** that the conjunct is
   necessary. Once the obligation is UNSAT and its premise is witnessed, the negated conjunct is
   satisfiable by logic alone, so `k = n` holds on every emitted row (sections 8.2 and 14.4). The
   control whose outcome is not implied by the proof is the netlist mutation of rule 1; the necessity
   of a precondition is `M-relax`, which is additional and may legitimately stay UNSAT.
3. **The control uses the real pipeline.** It runs the same miter builder, Tseitin encoding and solver
   as the obligation, on the mutant. It does not reuse the obligation's CNF, and it does not skip
   proof logging.
4. **The counterexample MUST replay.** The control's model is decoded into `(s, i_1..i_K)` and:
   (a) checked against the control's CNF (`model_satisfies`, a plain re-evaluation that trusts neither the
   solver's flag nor `cdcl-sat`'s own evaluator, as in `vos-model-sat`);
   (b) replayed through `Aig::eval` on the **mutant** AIG and the spec circuit: they disagree;
   (c) replayed through the cycle simulator E1 on the **mutant** netlist (state loaded, inputs
   applied for `K` clocks): it disagrees with the specification;
   (d) replayed through E1 on the **unmutated** netlist: it agrees. (This shows the disagreement is
   caused by the mutation, not by a fault in the harness.)
   A control that is SAT but whose model does not replay is `HW06`.
5. **Both engines.** (b) and (c) are the two independent engines of section 4 turned on the
   counterexample; a model that only one of them confirms is `HW02`.
6. **Controls are the weak point of every proof pipeline** (a green proof with a vacuous miter looks
   exactly like a green proof). The control is therefore a gate on writing the row, not a
   separate optional report.

SHOULD (the full sweep; the first-kill control and the per-conjunct controls above are MUST): a *mutation sweep* for blocks of at most 256 cells: apply every mutation of the catalogue
and report how many were killed (SAT) and which survived. Survivors are listed in the uncommitted
report. Mutants that survive indicate redundant logic or an under-specified claim and are worth
reading; they are not failures.

SHOULD: a **necessity control** for every conjunct of `Inv` used by a `step-equiv` or `refine` claim:
drop the conjunct; the claim SHOULD become SAT. A conjunct whose removal leaves the claim UNSAT is
unnecessary and should be dropped or justified; it is reported, not an error.

### 7.3 Worked example: the mod-3 counter

```text
  claim   : inductive step of  P = !(q1 & q0)             Bad_step = P(s) and !P(d(s,i))         UNSAT
  control : M-sibling on cell NOR2(q1,q0): NOR2 -> OR2.   Bad_step SAT with s = (q1,q0) = (0,1), rst = 0
  replay  : mutant AIG: d = (q1',q0') = (1,1) => P violated. E1 on the mutant, load (0,1), clock once: (1,1).
            E1 on the original from (0,1): (1,0): P holds. => the mutation, not the harness, broke P.
  relax   : drop P(s) from the step miter (state 3 allowed). Original netlist: 3 -> 2 keeps P. UNSAT, so this
            relaxation does NOT show P(s) is necessary for the step; correct, P is inductive without the premise
            at this width, and the report notes P(s) as unnecessary for this obligation.
```

(The last line is a deliberate teaching point: a necessity control can *fail*, and that is information.)

### 7.4 Calibration: enumeration and SAT must agree

For every block small enough to enumerate (**input width at most `MAX_ENUM_BITS`**; the ALU and the
decoder at 4 bits are the first two), the `enumerated` verdict and the `sat-drat` verdict MUST both be
computed and MUST agree, on the original **and on the control**:

```text
                           enumerated            sat-drat
  original                 all cases equal       UNSAT                 (agree: both "holds")
  control (mutated)        some case differs     SAT                   (agree: both "fails")
```

and, on a control, the set of failing inputs found by enumeration MUST contain the SAT model.
A disagreement is finding `HW08`: *neither* result is trusted, and the bug is in the encoder, the
solver path or the specification. This is where the solver path is calibrated against ground truth
(#20801): enumeration is simple enough to be believed, and it makes the SAT path earn its credit on
every block where both can run. For blocks too big to enumerate (a register file, a stack, the whole
CPU) only the SAT path exists, and the controls carry the weight.

### 7.5 Independence of the specification side

A miter between two circuits built from the same gate recipe tests nothing. Rules:

* The specification MUST be written in a different style from the netlist: word-level operations
  from `bit_blaster::bv` (`add`, `ite`, `eq`, `ult`), or native Rust integer arithmetic for the
  enumerated path, never a copy of the gate builder.
* For an `enumerated` obligation the specification is a **native Rust function** over integers. For a
  `sat-drat` obligation it is a `bit_blaster::bv` circuit. The **two specification forms are
  themselves compared**: a test enumerates the `bv` circuit on every input of the block (when small)
  and compares with the native function. That is the evidence for the encoding of the specification
  that `tcb.bitblast.encoding-correct` would otherwise leave to trust (it remains open, but this
  narrows it for each calibrated block).
* A collapse (section 6.6) means the independence rule was not met; it is allowed only with the label.

### 7.6 Mutation adequacy and vacuity (amendment, assurance epic #22223, slice A1 #22224)

Section 7.2 gives every UNSAT row **one** control (and one per compared conjunct). That shows the
pipeline *can* fail; it does not show that the **claim set as a whole** would notice a wrong gate
anywhere in the design. This amendment adds the two checks that do, both run over the same claims,
the same netlists and the same budgets as the rows they audit. Neither adds a trusted component:
a "kill" below is a counterexample that the engine replays on two evaluators exactly as in 7.2
rule 4, and every "equivalent" carries a justification that is itself a checked or exhaustive
statement.

#### 7.6.1 The mutants

A **mutant** is the netlist value with exactly one single-site edit. The id of a mutant is
`<site>/<operator>`, where the site is the HNLF index of the thing edited and the whole id is a
pure function of the netlist (an HNLF file has no cell names, so the index is the name):

| Site | Form | Meaning |
|---|---|---|
| a combinational cell | `c<j>` | cell `j`, in file order |
| a flip-flop | `f<k>` | flop `k`, in file order |
| an observed output bit | `o<port>[<b>]` | bit `b` of output port `port` |

| Operator id | Edit | Applies to |
|---|---|---|
| `kind-<kind>` | the kind becomes its same-arity dual: `AND`/`OR`, `NAND`/`NOR` (arity 2, 3, 4) | a cell of that family |
| `compl-<kind>` | the kind becomes its complement: `AND`/`NAND`, `OR`/`NOR`, `XOR`/`XNOR`, `BUF`/`NOT` | every cell but `MUX2` |
| `mux-swap` | pins `A` and `B` of a `MUX2` are exchanged | `MUX2` |
| `in<p>-invert` | a `NOT` cell is inserted on input pin `p` (ids after it shift by one; the value stays valid HNLF) | every non-constant pin |
| `in<p>-const0`, `in<p>-const1` | input pin `p` is replaced by constant 0 or 1 | every pin not already that constant |
| `d-invert` | a `NOT` cell is appended and the flop's `D` reads it | every flop |
| `drop-reset` | `R` is tied to constant 0 (inactive) | a flop with an `R` pin |
| `drop-set` | `S` is tied to constant 0 (inactive) | a flop with an `S` pin |
| `const0`, `const1` | the observed bit (an output port bit, or a flop `D`, which is the next-state bit) is tied to constant 0 or 1 | every output bit, every flop `D` |

An edit that leaves the value unchanged is not a mutant (a pin that is already that constant). The
list is the cells in file order, each cell's operators in the order of the table, then the flops,
then the observed bits. The inserted `NOT` cell is placed immediately before the cell it feeds, so
the topological rule of HNLF holds and `hnl_flat::write` accepts the mutant. The mutant is a new
HNLF value and is imported by `hnl-aig` like any other design.

The `const` operators on observed bits are the **output-dependence** check of 7.6.4: they cut a
compared bit loose from the logic that drives it.

#### 7.6.2 What "caught" means

A **claim set** for a netlist is the list of claims of the receipt that run on it, in receipt
order (for a CPU also the claim on its cut netlist, `dbg`, whose mutant is the cut of the edited
netlist). A mutant is **killed by claim C** if running C against the mutant gives one of:

1. **SAT**: the obligation that was UNSAT on the original is SAT on the mutant, and the model
   replays (7.2 rule 4: `Aig::eval` and the cycle model E1 both see the disagreement);
2. **an enumerated check fails**: a full enumeration of the claim against the mutant finds a
   failing pattern (the exhaustive row of C would not be written); or
3. **a concrete counterexample**: a seeded, deterministic sample of concrete patterns (the same
   concrete evaluator the enumeration uses) finds a pattern on which the mutant disagrees with C's
   specification under C's constraints.

Forms 2 and 3 are concrete evaluations and cost no solver time, so they are tried first, over all
claims of the set, before any SAT call (cheapest first). Where a claim has an exhaustive form,
form 2 is conclusive in both directions; form 3 is conclusive only when it kills. The attribution
is therefore deterministic: *the first claim, in receipt order, whose concrete check kills; else the
first claim, in receipt order, whose SAT check kills.* The receipt records the method.

A SAT call runs under the claim's conflict budget. **A mutant that only times out is `unknown`**,
reported as such and never as killed. The target is 0 unknown.

#### 7.6.3 Equivalent mutants, and the gap

A mutant that no claim kills is **a survivor**. A survivor is either *equivalent* (the edit changes
nothing the design is entitled to be judged on) or *a gap in the claim set*. A survivor is never
dropped: it is justified by the first of these that applies, and the receipt names the form.

| Form | Statement | Evidence |
|---|---|---|
| `dead` | the edited cell has no path to an output bit or a flop pin (the cone of 7.2 rule 2 excludes it) | structural; a test walks the cone |
| `exhaustive` | on every state and input the mutant and the original agree on every output and every next-state bit (at most `enum_bits` AIG input bits) | enumeration of both |
| `sat-equal` | the same statement, as a SAT miter of original against mutant over the cut AIGs: UNSAT with a DRAT certificate accepted by `drat-check` | rung `checked` |
| `inv-equal` | the same statement restricted to the states and inputs where **`Inv(s)` holds or `Rst(i)` is asserted** (a state outside the invariant is allowed only where the input resets the machine), for the invariant claim cited by id: UNSAT with an accepted DRAT. The row records the id and the digests of the predicate asserted, **in the scheme of the invariant's own rows** (`under=<id>,inv=<hex>,rst=<hex>`: `inv` is the set digest of the per-conjunct cone digests and `rst` the cone digest of the reset predicate, `none` if absent, exactly the `inv=`/`rst=` of the `iface` of that invariant's rows, so a reader matches the two receipts by eye). The usability guard solves `Inv` alone and replays the model on the predicate before the comparison is run. An invariant with no model (`Inv` unsatisfiable) is refused: it would make every comparison vacuous. A netlist may offer several invariants; they are tried in order and the first under which the mutant is equal is cited | rung `checked`: the invariant's own rows are `checked` rows of their own receipt |
| `abs-equal` | the claim-set argument plus a lockstep run: the original and the mutant run side by side on the cycle model E1 from the reset image under seeded random inputs (the reset predicate held false: 64 draws are tried per clock, and a clock on which none avoids reset applies the reset and is counted) for `N` clocks, comparing **every output bit and every flop each clock**; only differences in the declared don't-care flops of the abstraction are tolerated and counted. The row records `N`, the distinct states visited, the resets applied and the differences tolerated (`lockstep-clocks=N,distinct-states=D,resets=R,dont-care-diffs=I`) | rung `tested`: a run is a sample, not a check |

Every `equivalent` row also prints its **rung**: `exhaustive` for `exhaustive`; `checked` for
`dead`, `sat-equal` and `inv-equal`; `tested` for `abs-equal`.

A survivor of `abs-equal` is the weakest form and the one to shrink: it means "the product miter
finds a difference only in states the run does not reach". It is tried **last**, after `sat-equal`
and `inv-equal`, and **a lockstep difference in any flop or output that is not declared don't-care
makes the survivor a gap, not an equivalent**: no relabelled, weaker comparison (for example, one
that compared only at instruction boundaries) is accepted in its place. A client offers the lockstep
only for a netlist that has declared don't-care state: the Ingot-4 audit offers it to **no**
netlist (the frame claim of 7.6.6 compares the instruction register, so the CPU has no don't-care
flop), so for Ingot-4 a survivor that no checked form justifies is a gap, never a sample.

If none applies, the survivor is a **gap**: the claim set accepts a design the original is not
equivalent to. A gap is a finding to be closed by strengthening a claim or adding one (and
re-running); it is never relabelled. The committed receipt for a netlist therefore contains zero
gaps, or it is not committed.

#### 7.6.4 Vacuity checks

A claim that cannot fail says nothing. The kit checks, per claim, and writes a row for each:

The row names are the receipt's (`vacuity <check> <id> ...`).

| Row | Statement | Method |
|---|---|---|
| `inv` | `satisfiable`: `Inv` has a model. `falsifiable`: **each conjunct** has a falsifying model, so none is the constant true inside a larger conjunction. `rst`: `Rst` (with the environment) has a model. `reset-image`: one clock with an input that satisfies `Rst`, from the all-zero state, reaches a state where `Inv` holds. `walk N distinct D resets R skipped K violations V`: `Inv` holds at every state of a seeded random walk of `N` clocks from the reset image; `D`, the distinct states visited, must be at least the floor of the chip (one eighth of `N`, 512 of 4096; the lowest observed is 1248); the walk applies a deliberate reset (an input with `Rst` true inside the environment) after 4 clocks in which the state did not change and every 512 clocks, so a machine that halts keeps being explored, and `R` counts them; a clock for which 64 draws find no input with `Rst` false and the environment true is **skipped and counted** (`K`), never run on an input outside the environment | SAT, models replayed on the concrete predicates; the walk is the cycle model E1 and is `tested` |
| `rst` | for a `reset` claim, `Rst` is satisfiable | SAT, replayed |
| `start-set` | for a `refine` claim (and the second form of `reset`), every non-vacuity witness has a model, reported by name: `rst`, `not-rst`, `boundary`, `inv`, `premise`; `case-<name>` for each specification class the machine declares (`Machine::cases`: the frame machine declares three, one of them the `phase = 1` start; the CPU boundary machine declares none); and, for a netlist claim, `clock-<k>` for each clock count `k <= K` (**reported, not required**: a netlist claim may name a bound larger than the machine needs, so a `NO` there is information, and the engine's own required witnesses are the rest) | SAT, models replayed (`refine_prove::start_set`) |
| `dependence` | for each compared output group and flop group of a claim, **looked up by claim id**: `bits B depends P both-polarities Q unknown U`; the row passes when `B > 0`, `P = B` and `U = 0`. A group with no bits tested fails (a claim that names no bit of the group it is listed for is shown to depend on nothing). For a `step` or `comb` claim the groups are the output ports and the next-state bits (tying a flop's `D` or an output bit to a constant must make the claim fail for at least one of the two constants); for a `reset` claim (first form of a block or of the CPU, and the second forms) the group is `reset-image`, over the flops' `drop-reset`/`drop-set` mutants (tying `D` cannot show in the image of a reset clock, because the reset overrides it) | the mutants of 7.6.1, run against that claim alone |

`dependence` is the answer to "does the property depend on the outputs it names": a bit that
is cut loose and tied to both constants without any change of verdict is not compared by the claim.
(A bit that is genuinely constant on the claim's domain fails for one polarity only.)

#### 7.6.5 Rows and labels

The adequacy receipt (`receipts/mutation.txt` for Ingot-4) is line-based like 8.2 and is
regenerated and compared byte for byte by `check`. It does not carry one line per mutant: it
carries, per netlist, the totals, the kills per claim and method, **every** equivalent mutant with
its justification, and the SHA-256 of the per-mutant table, **sorted bytewise** (one line per mutant:
`id TAB killed TAB claim TAB method`, or `id TAB equivalent TAB form TAB detail`, or `id TAB gap|unknown TAB - TAB why`), so
that a single changed verdict anywhere changes a committed byte and the order the mutants are run in
does not.

| Row | Fields |
|---|---|
| `mutation <target>` | `module`, `netlist` (HNLF identity), `cells`, `flops`, `claims` (each claim as `id@<spec digest>`, the `spec` column of that claim's rows in its own receipt, so a changed specification under an unchanged id changes the line and `check-mutation --sample` refuses a full receipt that names another), `mutants`, `killed`, `equivalent`, `unknown`, `gaps`, `table` (SHA-256), `label` |
| `kill <target> <claim>` | `killed`, then `enumerated`, `sampled`, `sat` counts |
| `equivalent <target> <mutant id>` | `form` of 7.6.3, `rung`, `detail` (the invariant id and the `inv`/`rst` digests of its `iface` for `inv-equal`) |
| `vacuity <check> <claim id>` | the fields of the check in 7.6.4, `verdict`, `label` |

The header says `mode full stride 1 offset 0` or `mode sample stride N offset O`, and the last line is
`end <SHA-256 of every line before it>`.

The labels are exact strings, `labels.rs` asserts each, and none uses a forbidden word (8.6):

| Row | Printed (before `_` substitution) |
|---|---|
| `mutation`, all equivalents of form `dead`, `exhaustive`, `sat-equal` or `inv-equal` | `mutation adequacy: every single-site mutant was killed by a claim of the set or justified equivalent; kills are replayed counterexamples; equivalents are structural, exhaustive or DRAT-checked; assumes the encoder and the checker` |
| `mutation`, any equivalent of form `abs-equal` | the row above with `; some equivalents are tested, not checked` |
| `mutation` of a **sample** (`stride N > 1`) | `mutation adequacy of a sample: every sampled mutant (1 in N) was killed by a claim of the set or justified equivalent; kills are replayed counterexamples; all equivalents are structural, exhaustive or DRAT-checked; the other mutants were not examined; assumes the encoder and the checker` (`some ... tested, not checked` as above). A sample row **never** says "every single-site mutant" |
| the frame `refine` row | `one-clock step refinement of the netlist to a machine built on the ISA model, including memory-port observations, DRAT certificate checked; the first-byte frame is stated by the client, not by the ISA model; model is Rust, not Warrant; not a basis for gate.isa-equivalence` (`LABEL_REFINE_WRAPPED`, set by `Refinement::wrapped`) |
| `vacuity` | `vacuity check: the constraint or start set is satisfiable and the claim depends on its outputs; a statement about the claim, not about the design` |

The rung of a `mutation` row is `checked` when every kill is a SAT counterexample that replays or a
failed enumeration and every equivalent is `dead`, `exhaustive`, `sat-equal` or `inv-equal`; one
`abs-equal` equivalent caps it at `tested`. (The `vacuity` rows are `tested` in the manifest: the walk is a sample, and a vacuity row is a statement about the claim.) **No row ever says
`proved`**, and a mutation score is the count `(killed + equivalent) / mutants`, never a statement
that the design is correct: mutation adequacy bounds how blind the claim set is to single-site
faults, it does not enumerate faults of other shapes (two gates, a wrong spec shared by both
specification forms, the physical boundary of 3.6).

**What BUILD re-derives, and what is by hand.** The full audit (`check-mutation`, about 16 minutes on
one core) is run by hand: `cargo run --release -- check-mutation`. Every build runs
`check-mutation --sample`, which regenerates the sample receipt (every 16th mutant and **all** the
vacuity rows) and byte-compares it, and then **cross-checks it against the committed full receipt**:
for every target the full receipt has the same `module`, `netlist`, `cells`, `flops` and `claims`; its
`mutants` equals the size of the netlist's whole mutant list as derived now, and `killed + equivalent`
accounts for all of them with `gaps 0 unknown 0`; every `equivalent` line of the sample (form, rung,
detail, digest) is present in the full receipt; and the full receipt's `vacuity` section is
byte-equal to the freshly derived one. What the build does **not** re-derive is the verdict of the
mutants outside the sample: a stale full table is found only by the by-hand run. The adequacy
manifest is written only from a full receipt that says `mode full stride 1 offset 0`, whose `end`
digest verifies, with `gaps 0 unknown 0` on every target and no failed vacuity row, and whose labels
are the full-run labels; a sample receipt is refused.

**The adequacy manifest.** `evidence/hw-adequacy.json` (schema `hw-adequacy-v1`) translates the
committed mutation receipt into one row per target (`gate/<chip>/<target>/mutation`: counts, table
digest, rung, label) and is regenerated and byte-compared like `hw-claims.json`. It is a **separate**
manifest: `ca-assurance-report --check-hw-claims` is strict about reading exactly the two receipts
of `hw-claims.json`, and reading this one is a follow-up (not part of slice A1).

#### 7.6.6 What the audit found: the first-byte frame (Ingot-4)

The first run of the audit left one survivor at each CPU width, `c96/in0-const1`: the mutant
replaces the `phase` input of the gate that enables a register write by constant 1, so the register
pair addressed by an `FIM` first byte is written one clock early. The state in the middle of a
two-byte instruction differs, and neither a boundary state nor any output ever shows it (the second
clock rewrites the same pair), so the boundary-to-boundary refinement of `cpu.txt` could not fail.
It was a gap, not an equivalent: the lockstep run differs in flops `u_regs_r10_q_*` at the first
byte. It was closed by adding a claim, not by weakening a justification. The claim
(`gate/ingot4/cpu-w{8,12}/frame`, receipt `receipts/cpu-frame.txt`, rows invariant `.../frame/inv`,
second-form reset and refinement) is a **one-clock refinement over any fetch phase**, with the invariant
"stack pointer is not 3, and if the phase flop is 1 then `IR` holds the first byte of a two-byte
instruction and the machine is not halted". Its specification is, for the first byte of a live
two-byte instruction, the frame "`pc` becomes the second-byte address (from the ISA model),
`phase` becomes 1, `ir` becomes the byte, every other field (sixteen registers, `ACC`, `CY`, the
three stack entries, the stack pointer, `HALTED`) is unchanged"; for any other first byte or a
halted machine, the one-clock ISA step with `phase` 0 and `ir` held; and for phase 1, the ISA step
of the instruction `(IR, byte)` from `PC - 1`. It states the same of every clock that
`cpu.txt` states of the end of an instruction, so the two together cover each clock of an
instruction, not only its end.

The specification machine of the frame claim (`FrameMachine`) is a one-clock wrapper **written in
`ingot4-proofs` around the ISA step**; the frame ("the first byte changes nothing architectural") is
stated there, not by the ISA model. Its rows therefore carry `LABEL_REFINE_WRAPPED` and not the
label of a refinement to the ISA model, and they are not a basis for `gate.isa-equivalence`. The
instruction length is the ISA's own (`done_1` of the step), not a local table. The frame invariant
is also offered to the equivalence ladder as an `inv-equal` invariant, after the stack-pointer
invariant of `cpu.txt`; under it the six mutants that were `abs-equal` in the first run
(`c68/in1-const0`, `c85`, `c87`, `c91/in0-const1`, `c204`, `c205/in1-const1` at `W = 8`) are
DRAT-checked `inv-equal`, so no CPU equivalent is a sample any more and the CPU rows are `checked`.
The claim has tests of the test for a fault in the first byte's frame, in the second byte's step
(from `PC` instead of `PC - 1`), and for the weak invariant (stack pointer only), which breaks it.

**Cost control.** A receipt for a chip may cover the full mutant set (`mode full`) or a seeded,
deterministic sample (`mode sample`, every `stride`-th mutant of the stable list starting at
`offset`; the sample is part of the receipt header). Both are regenerated and compared byte for
byte; the sample is what fits a per-build budget, the full set is the committed `gen` result.

---

## 8. Receipts: the committed evidence

### 8.1 What is committed and what is not

Following VOS31 section 8.1 (coordinator decision Q4): a DRAT digest and a conflict count depend on
`cdcl-sat`'s source; committing them would turn every receipts file red whenever the solver is edited.

* **Committed, compared byte for byte (solver-independent):** netlist and module digests, method, `k`,
  `domain`, case count, AND/variable/clause counts, CNF digest, verdict, collapse, control verdict and
  index, witness, constraint ids, abstraction and specification digests, label.
* **Gated at `check` but never committed:** conflicts (at most the budget), `check_work`, acceptance
  by `drat-check` under `Limits::default()`, the certificate id, mutation-sweep survivors. They are
  printed to standard output.
* **DRAT files** are written only on request (`check --emit-drat <dir>`). "The manifest is committed,
  the proofs are not."

`enum-bits` in the header records `MAX_ENUM_BITS` (HQ4): it counts **every AIG input bit of the module, state bits included**. `gen` uses 30. A lower value MAY be given to `check` in CI; rows whose width exceeds it are then reported `not-rechecked`, and the run exits 2 (no verdict) unless the caller passes `--allow-partial`, which marks the run non-gating. A partial check never reports a pass for a row it did not re-run.

The CNF digest depends on `bit-blaster`'s variable numbering. A change there regenerates the receipts
and that is intended: it is the trusted encoder.

### 8.2 The file

One file per chip, `code/programs/rust/ingot4-proofs/receipts/ingot4.hwproof` (the crate that owns
the chip's claims, section 8.4). Line-oriented, one **row per obligation**, never parsed as author
text, always regenerated:

```text
hw-proof 1
chip ingot4
budget route conflicts 50000 check-work 2147483648
enum-bits 30
claim <id> netlist <hnlf-sha256> module <name> module-sha <hnlf-sha256> method <m> k <n|-> domain <d> cases <n|-> and <a> vars <v> clauses <c> cnf <sha256|-> spec <sha256> abs <sha256|-> iface <parts|-> inv <id|-> reset <id|-> env <id|-> verdict <v> collapsed <no|constant-fold|propagation-only|-> control <sat|sat-reset-network|killed|-> control-index <n|-> conj-controls <k/n|-> witness <witnessed|none> diff-start <loaded|reachable-only|-> label <label> [kind <k> bounded <n|-> cites <ids|->]
claim ...
end
```

| Field | Meaning |
|---|---|
| `id` | the evidence id, `gate/<chip>/...` (section 8.5). Induction: `.../base` and `.../step`; a case split: `.../case/<name>`. |
| `netlist` | `hnlf-sha256:<hex>`: the SHA-256 of the committed HNLF file the claim was run on (section 3.2). |
| `module`, `module-sha` | the module the claim is about, and `hnlf-sha256:<hex>` of the HNLF file `from_netlist` produces with that module (and every submodule it instantiates) as the top. A block claim and a composition proof (section 10) can then be shown to talk about the same block. |
| `method` | `enumerated`, `sat-drat`, `induction`; `k` the induction or BMC depth. |
| `domain` | `full`, `restricted:<constraint-id>`, or `-` for a SAT row. |
| `cases` | enumerated pattern count (`2^n` for `full`). |
| `and`, `vars`, `clauses`, `cnf` | the miter AIG's AND count, CNF variable and clause counts, the CNF digest. `-` for an enumeration. |
| `spec`, `abs` | SHA-256 of the specification model source(s) and of the abstraction map, so editing either regenerates the row. |
| `iface` | the structural digests of the interface edges the CNF was built from, one `name=<sha256>` part each, comma-separated: `K=<n>`, `boundary`, `inv` (including the conjunct set), `abs`, `rst`, `env`, `ext`, `done`, `obs` (a `refine` or second-form row also `bonly`, `init`, `mach`, and a `refine` row the port lists `memory`, `optional`, `ignored`, `data` and `mem`: 14.5); a case row adds `case=<digest of its case_j edge>`; a coverage row adds `cases=<digest list in case order>`. The digests are of the canonical AIG sub-cone, so they bind the row to the exact predicates it used (the CNF digest alone also binds them, but cannot be compared between rows). `-` for a block row with no interface. |
| `inv`, `reset`, `env` | ids of the invariant claim, the reset claim (second form, section 5.3) and the environment predicate the row depends on. `reset` is **required** on a `refine`, and on a `step-equiv` or split claim that cites an `Inv`. |
| `conj-controls` | per-conjunct controls killed over total (section 7.2). `k = n` on every emitted row. It is a **self-check of the engine** (the builder reads each conjunct, the model replays), not independent evidence that a conjunct is necessary: once the obligation is UNSAT and its premise is witnessed, the negated conjunct is satisfiable by logic alone (section 14.4). |
| `verdict` | `unsat` (SAT-miter holds), `enumerated-equal` (enumeration agrees). A SAT or unknown result has **no row**. |
| `control`, `control-index` | `sat` (the control was SAT, replayed) or, for an enumeration, `killed`; and its index (section 7.2). |
| `witness` | non-vacuity (section 6.4). |
| `diff-start` | whether the differential test could load arbitrary states (section 4.1). |
| `label` | one of the exact strings of section 8.6, spelled with `_` for spaces. |
| `kind`, `bounded`, `cites` | **optional trailer** (slice 2), present only on a row of a new kind or a row that cites, so slice-1 rows are byte-identical. `kind` is `reset`, `reset-second-form`, `invariant-base`, `invariant-step`, `bmc`, `step-equiv` or `refine` (a `comb-equiv` block prints no trailer), or `block` on a brick row only; `bounded` is `N` for a `bmc(N)` row and `-` otherwise, and the three agree: `bounded`, the `bounded model check to N clocks` label (`N >= 1`) and the kind `bmc` go together or not at all; `cites` is the comma-separated sorted ids of the rows the row rests on (section 8.8), or `-`. A `bmc` row has `k N` and the `bounded(N)` label, and a row with `bounded` or `cites` but no `kind` is malformed (`HW10`). **Brick trailer (ING05 2.4, K1b):** a row of a brick claim carries, after `cites`, seven more words `brick <name> v<N> params <canonical> contract <sha256:hex or ->`, all or none, and on such a row `kind` may be `block` (a slice-1 row, which has no kind of its own, so that the trailer is never half there; `block` is refused on any row without the brick words). |

### 8.3 `gen` and `check`

```text
  ingot4-proofs gen   [--chip ingot4]                 build everything, run every gate, write the receipts
  ingot4-proofs check [--chip ingot4] [--emit-drat D] regenerate IN MEMORY, run every gate, byte-diff
  ingot4-proofs cross-check                           the differential test (section 4) and the calibration (7.4) alone
```

`check` MUST regenerate every obligation in memory (rebuild the AIG, re-encode, re-solve, re-check the
DRAT, re-run the control) and compare the table **byte for byte**. It MUST NOT read a status from the
file: a stored `verdict unsat` is a claim about the past, not evidence. The file is output.
Exit code: 0 pass, 1 findings, 2 no verdict (bad arguments, an engine that could not run), as in
`vos-model-sat`.

### 8.4 Crates (informative)

```text
  gate-netlist-format   (exists)  HNL model; flatten() and rules R8/R9/R10/R13 (#21016)
  hnl-flat              (new)     HNLF reader/writer and from_netlist (#21039): the bound artefact
  hardware-vm           (exists)  cycle simulator E1 (#21017); needs load_state (section 4.1)
  hnl-aig               (new)     HNLF -> Aig + state/next-state edges (this document, section 3)
  hw-proof              (new)     the engine: miter builders, solve loop, DRAT check, controls, receipts
                                  format, labels, findings. Chip-generic: no chip names in it.
  ingot4-proofs         (new)     the chip's claims: block specs, Inv, abs, ISA model binding, receipts
                                  (code/programs/rust/ingot4-proofs). Ingot-8, "Ingot-G1", later RISC-V
                                  are siblings that reuse hw-proof unchanged.
```

`hw-proof` depends on `bit-blaster`, `cdcl-sat` and `drat-check` directly and re-implements the small
solve loop (as `vos-model-sat` does; its reasons, VOS31 section 7.3, apply). It does not depend on
`vos-capacity-probe`.

### 8.5 Evidence ids

Following VER13 section 4.4 ("Evidence artefacts"), ids have the form `gate/<chip>/<claim>[/<part>]`:

```text
  gate/ingot4/alu/exhaustive           enumerated, domain full
  gate/ingot4/alu/miter                sat-drat
  gate/ingot4/reset                    sat-drat
  gate/ingot4/inv/stack-ptr/base       induction base      gate/ingot4/inv/stack-ptr/step
  gate/ingot4/step-refinement          the whole-CPU claim (or, when split, .../case/<name> rows plus
                                       gate/ingot4/step-refinement/partition)
```

### 8.6 Labels

The strings are exact, a test asserts each, and a second test asserts that none of the forbidden words
appears in any label (the pattern of `vos-model-sat` `labels.rs`).

| Row | Printed (before `_` substitution) |
|---|---|
| enumerated, `domain: full` | `block, exhaustive over the full input domain; specification checked against a native function` |
| enumerated, restricted | `block, exhaustive over a restricted domain; not a claim about all states` |
| `sat-drat`, not collapsed | `SAT-miter, DRAT certificate checked by drat-check; assumes the encoder and the checker` |
| `sat-drat`, collapsed | the row above plus `collapsed (<reason>)` |
| `induction` base and step | `inductive invariant, DRAT certificates checked by drat-check; assumes the encoder and the checker` |
| `bmc(N)` | `bounded model check to N clocks after reset, DRAT certificate checked by drat-check` |
| `refine` with every memory-port observation | `step refinement of the netlist to the ISA model including memory-port observations, DRAT certificate checked; model is Rust, not Warrant` |
| `refine` without a memory-port observation | `correct given supplied bytes: next state only, memory ports not observed; not a basis for gate.isa-equivalence` |
| `refine` of a Warrant machine to a Warrant machine, `out` observed in full (VER04y 7.5) | `step refinement of a Warrant machine to a Warrant machine; outputs compared: the implementation machine's own declared out; not a statement about any netlist; not a basis for gate.isa-equivalence; DRAT certificates checked by drat-check; assumes the encoder, the lowering and the checker` |
| `refine` of a Warrant machine to a Warrant machine, no `out` (VER04y 7.5) | `correct given supplied inputs: next state only, no outputs observed; not a statement about any netlist; not a basis for gate.isa-equivalence` |
| a control | the row's label is unchanged; the control is the field `control` |

The two Warrant-machine rows take, when the two `step` models share model text, the suffix `; implementation and specification share model text (<names>): the semantics of the shared models rest on the lock-step test (tested), not on this claim` (VER04y 7.5).

**Forbidden words** in any label: `proved`, `verified`, `shipped`, `certified-correct`, `proof of
correctness`, `silicon`, `fabricated`. (`checked` is the word.) `proved` appears in the report
manifest only, as the VER31 generator label (section 2.4), written by the manifest emitter and nowhere
else.

### 8.7 Findings

| Code | Meaning |
|---|---|
| `HW01` | inputs: unsupported or malformed netlist (section 3.1), more than the allowed bits, a symlink or oversize file |
| `HW02` | the engines disagree: cycle simulator vs AIG evaluator (section 4), or one engine confirms a counterexample the other does not |
| `HW03` | an obligation is SAT: a counterexample, the design (or its specification) is wrong |
| `HW04` | the DRAT proof is rejected under `drat_check::Limits::default()` |
| `HW05` | no verdict: `Unknown`, or over the route budget (conflicts or `check_work`) |
| `HW06` | the control is not SAT, or its model does not replay (section 7.2) |
| `HW07` | non-vacuity: the constraints (or a case) are unsatisfiable (section 6.4) |
| `HW08` | calibration: `enumerated` and `sat-drat` disagree (section 7.4) |
| `HW09` | the receipts file is absent or stale (first differing line shown) |
| `HW10` | structural: the abstraction map is incomplete, or a case partition does not cover its domain (sections 5.6, 11.2) |

### 8.8 How rows flow into `ca-assurance-report`

*As built: section 14.6 (#20808). Where it differs, 14.6 wins: the label is `checked`, the certificate is the CNF digest, and the row states a rung the reader recomputes.*

An emitter in `ingot4-proofs` (#20808, after the receipts exist) converts rows into the evidence
manifest that `ca-assurance-report` reads, one **claim row** per evidence id. The VER01 claim row has
the shape

```json
{ "id": "gate/ingot4/alu/miter", "symbol": "alu",
  "exhaustive": { "cases": 4096, "status": "pass", "domain": "full" },
  "proof": { "label": "proved", "assumptions": ["gate.model.is-netlist", "..."],
             "certificate": "drat:sha256:<64 hex>", "certificate_kind": "miter" },
  "evidence": ["gate/ingot4/alu/exhaustive", "gate/ingot4/alu/miter"] }
```

The gate prints the **computed rung beside the generator label**, so the row above reads in the
report as `proved (computed: checked)` for the `proof` and `exhaustive (domain: full)` for the
enumeration. The emitter writes only the manifest fields of VER01; it MUST NOT write the computed rung
(the gate computes it, VER31 section 4) and a test asserts the emitter's output contains no rung word.

* `exhaustive` (with `"domain": "full"`) comes from the `enumerated` row, only when its `domain` is
  `full` (section 2.2). This is the first honest `exhaustive` label in the repository.
* `proof.assumptions` is the id list of section 9.
* `proof.certificate` is `drat:sha256:<digest>` where the digest is the certificate id of section 6.3,
  or, for a claim with several obligations (induction, a case split), the digest of the sorted list of
  those ids, as VER01 specifies ("digest of the sorted certificate ids"). Because the DRAT depends on
  the solver, **this digest is computed when the manifest is emitted and is not in the receipts**; the
  manifest regenerates when `cdcl-sat` changes. (Open question HQ3, section 14.)
* `certificate_kind` is `miter`, or `trivial-miter` when the row is `collapsed` (section 6.6).
* **Citation closure.** A claim is emitted only if **every claim it cites is emitted in the same
  run**: its `inv` (every conjunct row), its `reset` (second form; on a netlist with a derived reset,
  the `reset-release` row instead, section 3.9.5), its `partition` (coverage,
  disjointness and every case row), and the claim that justifies each don't-care bit. The tool
  computes the closure; a citation cycle (the reset claim and the `refine` claim cite each other
  through the don't-care set) is one group, emitted together or not at all. A `refine` whose reset
  claim failed (the `HALTED`-as-plain-`DFF` example of section 5.3) is therefore never emitted, even
  though its own miter is UNSAT. The same rule applies to a `step-equiv` under `Inv` and to every
  split claim. The citation is also checked structurally: the cited row's `iface` parts
  (`boundary`, `inv`, `abs`, `rst`, `env`) MUST equal the citing row's (`HW10` otherwise); `env` is
  equal when both are present and absent when both are.
* **Slice 2 closure.** Implemented for a **step** claim stated under an `Inv` (a comb claim has no state,
  and one stated under an `Inv` is `HW10`; section 14.4): its `cites` are every row of the cited
  `invariant` claim and the cited `reset` claim, all of which must be in the same job list and be emitted
  in the same run. The structural check compares `module-sha` and the `inv`, `rst` and `env`
  parts of `iface`; the citing claim must state its `Rst` (`with_rst`) for that comparison to exist.
  The `rst` part is compared against the invariant rows **and** against the reset row: a reset claim that
  is true under a narrower `Rst` than its citers state is not a citable reset.
  A citing row ranks no higher than its weakest cited row. Cycles cannot occur yet (only `invariant`
  and `reset` claims are cited, and they cite nothing); the group rule above is for `refine`.
* **"Emitted", not "passed".** The closure asks whether the cited claim's rows are **in the emitted
  set of this run**, never whether the cited claim passed its own gates: a claim can pass and still emit
  nothing (its own citation does not close, a row of it cannot be printed), and a claim that rests on it
  must then emit nothing either. The implementation MUST therefore compute the emitted set as a **least
  fixed point** over the job list (a claim enters only after every claim it cites has entered; whatever
  never enters is refused), so that a refusal is transitive for every reason, present and future, and
  MUST resolve a citation to a **job** (a position in the job list), never to a row id. `gen`, `check`
  and the per-claim report (`closure`) MUST decide what is emitted with the same function.
* **The job list has a shape, checked before anything is proved.** Claim ids are unique, and so is every
  **row id any claim of the list could emit** (`<id>/miter`, `<id>/exhaustive`, `<id>`,
  `<id>[/<conjunct>]/base|step`, known from the claim's shape alone). A list that breaks either rule is
  refused as a whole (`HW10`, no row of any claim): refusing only the later of two colliding claims
  would make the receipt depend on the job order, and a claim that cites the one that lost would be
  resolved against rows that are not in the receipt. (A `bmc` claim named `gate/c/inv/base` beside an
  invariant claim `gate/c/inv` is the example.)
* **The emitted set is audited on the rows alone** before anything is printed: no row id twice; every
  cited id is another emitted row of kind `reset` or `invariant-base`/`invariant-step`, at least one of
  each, about the same module, with equal `inv`, `rst` and `env` parts. A violation is an internal
  error for the whole run, not a refusal of one claim.
* **The manifest certificate must come from the same run that passed `check`** (HQ3): the emitter
  runs `check`, and writes the DRAT digests of that run; it never reads a stored one.
* The row is emitted only when every obligation of the claim has a receipt row, its control passed,
  and its witness passed. A claim with a failed control, rejected DRAT or `Unknown` has **no row at
  all**; absence is the fail-closed signal.
* The gate then computes the rung (section 2.4). The release gate sees `checked` printed beside the
  generator label.


#### 8.8.1 Cross-file citations of brick claims: *pinned* and *re-run* (amendment, ING05 K1b)

Section 8.8 closes a citation **inside one run's job list**. A brick claim (ING05 section 2) is
cited **across files**: a chip's receipt names a claim that lives in a brick receipt (chip token
`brick`, ids `gate/brick/<name>/<slug>/<obligation>`), which the chip's own run did not prove. Two
line shapes carry it, both outside the `claim` row grammar because they have **no method, verdict
or CNF**:

```text
  brick-claim <name> v<N> params <p> module-sha <hnlf> kind <comb|seq> requires <ids> claim-sha sha256:<hex>
  brick-cite  <name> v<N> params <p> module <M> module-sha <hnlf> claim-sha sha256:<hex> relies <ids>
```

Order in a receipt: `claim` rows, then `brick-claim` lines (ascending by key), then `brick-cite`
lines, then `end`; each of the two line sections is strictly ascending by key, with no key twice.
`claim-sha` is the SHA-256 of the preimage `brick-claim-sha 1\n`, `kind <comb|seq>\n`, then the
receipt text lines of exactly the listed rows, in ascending byte order of the row id, each followed by
`\n`. The kind is in the preimage so that a pinned `claim-sha` also commits to the completeness rule
the claim was derived under. The reader refuses: a listed id that is
not a row of the key; a claim that does not list what its kind requires (`comb`: `<P>/miter`, and
`<P>/exhaustive` when the receipt has it; `seq`: a `reset` row, a functional step row (a `step-equiv` row, or a block row named `.../miter` that
is `sat-drat`), every `invariant-base` paired **by exact id** (`<S>/base` with `<S>/step`) with its
`invariant-step`, every `step-equiv` row citing a reset row and, with invariants, **every** base
**and that base's step**; a `comb` claim with any row that is not a block row); a `claim-sha` that differs from the listed rows; a row of the key whose module
digest differs from the claim's; and a `brick-cite` whose key has no claim, whose `claim-sha` or
`module-sha` differs from the claim's, or that relies on an id the claim does not list, or on a row without relying on the rows that row cites (`relies` is closed under row cites **and includes the kind's minimum**: `comb`, `<P>/miter`; `seq`, a reset row, a functional step row and every invariant base and step, so a citation cannot rely on one weak row and rank above the brick; the citation's rung is the minimum over the relied rows only). (`P` is
`gate/brick/<name>/<slug>`.) Every head field of a `claim` row has one value grammar that both
readers apply (ids, digests, `k` up to `u32` and at least 1 on an induction row, a case count of at
least 1 on an enumerated row, `domain`, `iface` shape, `collapsed`, `control`, the exact labels), and
the `budget` and `enum-bits` lines have theirs. Completeness is derived from the receipt's own rows:
the kit's lock reader (K1a) must take a brick's kind and declared invariants from its registration
and compare them with what the claim lists, because a generator that dropped a reset or an invariant
row would otherwise look complete. **What the readers do not check:** that the chip's netlist contains
a module `M` whose module-as-top digest is the cite's `module-sha`; that is the chip's own `check`
(K1a and K3), which rebuilds the netlist.

**The manifest-chip rule.** `ca-assurance-report` still requires the manifest's `chip` to equal the
chip of every pinned receipt, with one exception: a pinned receipt of chip token `brick` is admitted
**only if a `brick-cite` in the chip's own receipts reaches it**, and then only the rows that
citations rely on enter the manifest (each equal to its receipt line). A brick receipt that is
pinned and cited by nothing is refused.

**Two labels, one per citation.** A citing row ranks no higher than its weakest cited row (8.8), and
the manifest says how the citation was established:

| Label | Meaning | What the report itself checked |
|---|---|---|
| **pinned** | the chip's `check` re-derived the lock, the module digest and the `claim-sha`; the brick's own rows were **not** re-run for this citation. The brick receipt is trusted to be current because its own CI job re-runs it. | `claim-sha` recomputed from the receipt text, required obligations present, relied rows equal to their lines |
| **re-run** | the chip's `check --deep` (the release gate) also regenerated the cited brick claims in memory (miters, DRAT, enumerations, controls) and they matched. | the same; the report cannot see the re-run, so the label is the chip client's statement, as the receipt itself is |

The manifest lists them in an optional top-level `brick_cites` array (one entry per `brick-cite`
line, in order: `brick`, `version` (the string `"v<N>"`), `params`, `claim_sha`, `relies` (each element
one id), `label`, `requires` (how many rows the claim lists)); a manifest without
citations has no such key and is read exactly as before. The `label` is the chip client's own
statement and **the report cannot verify it**. The report prints one line per citation,
`brick-cite <name> v<N> params <p> | label pinned|re-run (claimed) | <rung> | relies <n>/<m>`, with the rung of the
weakest relied row and `<m>` the rows the claim lists, and a total of each label. Nothing here says `proved`.

---

## 9. Assumptions: which catalogue ids each claim depends on

### 9.1 Existing ids (VER13 section 3.7 and `tcb.*`)

| Id | Role in this document | Open or discharged |
|---|---|---|
| `gate.model.is-netlist` | the object proved about is the HNL file whose digest is in the row | *proposed* discharge, for netlists written *as* HNL (Ingot): the object is the committed JSON and E1 and E2 agree on it (section 4). Only the catalogue records a discharge, not this document. For `riscv-gatelevel` it needs the tracing backend of VER13 section 4.4 and stays open |
| `gate.primitives.correct` | the cell semantics of section 3.3 are the Boolean functions | open (floor of the owned stack until the `transistors` lowering, VER13 section 4.5) |
| `gate.sequential.ideal-dff` | the cut model of section 3.5 | open (declared floor) |
| `gate.memory.abstraction` | ROM/RAM is cut at the port; ROM latency zero (section 5.6) | open until the ports are shown to be the only data-dependent interface |
| `gate.isa-equivalence` | the one-step claim equals the ISA model for every state | the `refine` claim *with every memory-port observation* (section 5.6) is the evidence for it, for a chip, bound to the ISA model of the row's `spec` digest (still subject to the two `gate.isa-model.*` gap ids below) |
| `tcb.drat.checker-correct` | `drat-check` accepts only refutations | open (VER31 adds it automatically) |
| `tcb.bitblast.encoding-correct` | the Tseitin/AIG encoding preserves meaning | open (narrowed per calibrated block by section 7.5) |
| `uarch.fetch.pc-trace` | the fetch address sequence is a visible observation | a `refine` claim with an `obs` part (section 5.6 (d)) supports it |

### 9.2 Proposed new ids (proposals only)

Regeneration of the catalogue and signing happen later (signing is an owner action). #20808 wrote these nine ids as an unsigned proposal, `code/assumptions/ingot4-ids.proposed.json` (section 14.6). Each is
proposed in VER13's entry schema form; the text below is the content, not an edit.

| Proposed id | Meaning | Used by | Discharge |
|---|---|---|---|
| `gate.clocking.bounded-cycles-per-instruction` | Every instruction completes within `K` clocks, and the clock count of an instruction is the specification's `c` (not data-dependent beyond the opcode). Generalises `gate.clocking.one-instruction-per-cycle` (which is the case `K = 1`). | `refine` (a), the clock count of VER13 `StepCount` | the `refine` claim's (b) and (b') with the specification-side `c`, not (a) alone (section 5.6) |
| `gate.reset.single-clock` | Reset is asserted for a whole clock cycle (held across the edge), the release is synchronous to the clock, and reset is not asserted mid-instruction in `refine`. | `reset`, `refine` Env | declared model (floor), with the reset claim quantifying over all states |
| `gate.isa-model.rust-not-warrant` (unchanged by VER04y: it concerns a *netlist* refinement, and a Warrant spec machine can replace the Rust one only in a claim whose impl is the bound netlist, #20812) | The specification machine in these claims is a Rust model (interim, #20805), not a Warrant `machine` (Rust-lane profile, #20811, #21020). Until it is, the refinement is to a model whose own fidelity to the oracles is by lock-step, not proof. | `refine`, `step-equiv` | state the gap; discharge when the model is the Warrant machine and bound to the netlist digest (#20812) |
| `gate.isa-model.warrant-matches-rust` | The Warrant ISA machine (VER04y 11) equals the Rust `ingot4_isa` model on the lock-step corpus. Added by VER04y (#21626); it does **not** retire `gate.isa-model.rust-not-warrant`, which is unchanged. | a `refine` of a Warrant machine (VER04y) | lock-step differential of the Warrant machine against the Rust model: `tested`, never `checked` |
| `tcb.warrant.lowering-agrees` | The lowering of VER04y (aggregates, wiring, `DomainBackend`) computes what the Warrant evaluator computes. Added by VER04y (#21626). | a `refine` of a Warrant machine (VER04y) | the agreement argument of VER04w 8.3 extended to aggregates by the differential of VER04y 14 |
| `gate.isa-model.matches-oracles` | The Rust ISA model agrees with `intel4004-simulator` and `intel4004-gatelevel` on the corpus (PF46 section 10.1) | `refine` | lock-step differential, exhaustive per instruction footprint, sampled elsewhere (#20805) |
| `gate.rom.latency-zero` | Program memory returns its byte in the same clock as the address, and answers every address. (Split out of `gate.memory.abstraction` for the ROM case.) | `refine` | declared model |
| `gate.reset.async-controls-state-independent` | The asynchronous controls of every flip-flop are functions of primary inputs only (section 3.5) | `reset`, all sequential | structural check, `hw_proof::boundary::check_async_controls` (section 14.9; `hnl-aig` also rejects with `HW01`); checked per netlist (the id stays assumed) |
| `gate.reset.async-controls-from-inputs-or-derived-reset` | The asynchronous controls of every flip-flop are functions of primary inputs only, with one exception: reset pins may be driven by the derived reset of the one designated reset synchroniser, in the shape of section 3.9.2. With a derived reset, every reset pin outside the synchroniser is the derived reset, a `BUF` chain from it or a constant, and every set pin is a constant | netlists with a derived reset, in place of `gate.reset.async-controls-state-independent` | structural check `check_derived_reset` (DR4), per netlist |
| `gate.reset.derived-environment` | `rst_in` may be asserted and released at any time relative to the clock. The model reads it as one value per clock. In `refine` it is not asserted mid-instruction. The clock is running and stable when `rst_in` is released and stays so until the derived reset has been released | `reset`, `refine`, `reset-release` on a netlist with a derived reset, in place of `gate.reset.single-clock` | declared model (floor) |
| `gate.reset.recovery-removal-met` | The release of an asynchronous reset or set meets the cell's recovery and removal times relative to the clock edge at every flip-flop it drives, the clock skew across the reset tree included. The one exception is the reset pins of the synchroniser's own chain, where the release of `rst_in` is not timed: there a miss is assumed harmless, disturbing the first stage only, given that every stage was cleared. No timing analysis is run | netlists with a derived reset (and any chip with an asynchronous reset pin) | declared (floor). Proposed by ING05 B9; DR4 brings the proposed text to this one |
| `gate.reset.min-pulse-width` | Every assertion of `rst_in`, the one at power-up included, lasts at least the cell library's minimum reset pulse width at every flip-flop reset pin it reaches, and `rst_in` never carries a shorter (runt) pulse. This binds the external source of `rst_in` | netlists with a derived reset | declared (floor). Proposed by section 3.9; not yet in any JSON file |
| `gate.reset.async-assert-settles` | Every flip-flop without the derived reset, and every memory, that samples while its input is changing because of an asynchronous assert holds a definite 0 or 1 before the derived reset is released (it has at least `n-1` clock periods) | netlists with a derived reset | declared (floor). Proposed by section 3.9; not yet in any JSON file |
| `gate.cdc.async-input-synchronised` | The first stage of a synchroniser (an `input-sync` or `reset-sync` chain), after its input changes or its reset is released near a clock edge, settles to a definite 0 or 1 before the next stage samples it. The remaining failure rate is accepted and not computed | netlists with a derived reset, and every `input-sync` pin | declared model. The proposed statement names `input-sync` only; DR4 widens it to this one |
| `gate.single-clock-domain` | one clock, rising edge only | all sequential | structural check, `hw_proof::boundary::check_single_clock` (section 14.9); checked per netlist (the id stays assumed) |
| `tcb.hnl.from-netlist-correct` | `from_netlist` (including the `flatten()` it calls) preserves behaviour | any claim that relates an HNLF file to its HNL source, including composition condition 10 | lock-step differential of the HNLF file against the hierarchical HNL (HNLF section 5.3); a flattening path independent of `flatten()`, when one exists. Partial, rung tested: `hnl-flat-check` (section 14.8) |
| `tcb.hw-proof.control-faithful` | the control uses the real pipeline (section 7.2 rule 3) | every row | a test: the control path and the claim path share the builder |

An id that a claim depends on and that is not in the catalogue is a refusal at the gate (VER31
section 4, "fail closed"), so the proposal must be accepted into the catalogue before a hardware row
can reach the gate; until then rows carry `unverified::` ids exactly as VER01 allows, which cap the rung.

### 9.3 Per-claim dependencies

| Claim kind | Depends on |
|---|---|
| `comb-equiv` (enumerated) | `gate.model.is-netlist`, `gate.primitives.correct` |
| `comb-equiv` (sat-drat) | the above, `tcb.drat.checker-correct`, `tcb.bitblast.encoding-correct`, `tcb.hnl.from-netlist-correct` (if the claim cites the HNL source), `tcb.hw-proof.control-faithful` |
| `step-equiv`, `reset`, `invariant`, `bmc` | the above, `gate.sequential.ideal-dff`, `gate.single-clock-domain`, `gate.reset.async-controls-state-independent` (+ `gate.reset.single-clock` for `reset`) |
| any of these, or `refine` or `reset-release`, on a netlist with a derived reset (3.9) | `gate.reset.async-controls-from-inputs-or-derived-reset` **in place of** `gate.reset.async-controls-state-independent`, and `gate.reset.derived-environment` **in place of** `gate.reset.single-clock`; also `gate.reset.recovery-removal-met`, `gate.reset.min-pulse-width`, `gate.reset.async-assert-settles`, `gate.cdc.async-input-synchronised`, `tcb.hw-proof.boundary-check-correct`, `tcb.hnl.from-netlist-correct` (the digest check of 3.9.1 relates the HNLF bytes to the hierarchical source). `gate.sequential.ideal-dff` is read with the stated exceptions of section 3.9.4 |
| `refine` | all the above, `gate.memory.abstraction`, `gate.rom.latency-zero`, `gate.clocking.bounded-cycles-per-instruction`, `gate.isa-equivalence` (its discharge), `gate.isa-model.rust-not-warrant`, `gate.isa-model.matches-oracles` |

Nothing a hardware claim can reach discharges `phys.silicon.realization` or `phys.side-channels.out-of-scope`
(section 13).

---

## 10. Composition (VER29 section 14)

The question of VER29 section 14 (and VQ4 there) is whether a stack of proved blocks can replace a
full-netlist miter. This document does both and compares them.

### 10.1 Order: monolithic first

1. **Block miters** (section 5.1, 5.2) for every block: ALU, decoder, program counter, accumulator and
   carry, register file, stack step.
2. **Monolithic whole-CPU miter** (`refine`, section 5.6) over the top-level netlist's HNLF file. This
   is a proof about one concrete netlist and needs **no composition argument**, so VER29 section 14's
   ten conditions do not gate it. It is the first headline result.
3. **Compositional proof, later and compared.** Replace each block instance in the top-level netlist
   by its *specification* circuit (an "abstract block"), prove the top-level `refine` on that abstract netlist, and link: block claims plus the
   top-level claim imply the whole. Then **compare the verdicts** with the monolithic miter on the same
   chip: they MUST agree (VER29 VQ4, "compute the miter for the same layer and compare the two
   verdicts"). **Abstract-block outputs.** An abstract block's outputs are `dom ? spec : fresh free
   variables`, where `dom` is the block claim's own `Inv`/`Env` predicate **evaluated at that
   copy's inputs and state**. Outside `dom` the block claim says nothing, so the abstraction must
   not either; substituting `spec` unconditionally would be unsound exactly where the block proof
   does not apply. The alternative is to require that `Inv(s_{k-1})` at every copy follows from an
   all-state 1-inductive invariant row (section 5.5), which makes `dom` true on every state the
   top-level proof visits. Solver conflicts of the two runs are printed side by side (not committed). A
   disagreement is a bug in the abstraction or the linking.

### 10.2 The ten conditions, applied

| # | VER29 section 14 condition | How this document meets it, or what stays open |
|---|---|---|
| 1 | Every contract in the chain is `proved`/`exhaustive`, none bounded or sampled | block rows are `enumerated`-full or `sat-drat`; a block with only `bmc(N)` or a restricted enumeration is `bounded`/sampled and **caps the chain** (VER29 section 6.1 minimum rule); the claim list in section 12 has none. The chain is **capped at `checked`** (never `proved`): every `sat-drat` row computes to `checked`, and a package's tier is its weakest claim (VER31 section 4), so an enumerated-only block gives `exhaustive` for itself but never lifts the chain |
| 2 | The composition is itself proved | the abstract-block top-level `refine` (section 10.1 step 3) is a `sat-drat` obligation, not a test |
| 3 | No reaching around at call level | the analogue is **glue logic**: every gate at the top level that is not inside a block instance MUST be in a block of its own (a "glue" module with its own claim) or inside the top-level proof's cone; a top-level gate with no claim is a gap. Checked by a structural walk (finding `HW10`) |
| 4 | The coverage kinds are all present | functional (block miters) **and** timing: the clock count is the specification's `c` (`refine` (a)); observation (`obs`) where a claim cites the fetch trace |
| 5 | Stateful layers have trace contracts | the `reset` + `invariant` + `refine` triple is a step claim over explicit state with a closure row (`Inv(s_c)` in (b)), as the amended condition 5 requires |
| 6 | Every caller satisfies each contract's domain | a block claim under `Inv` or `Env` (section 5.2) has a domain; the top-level proof must show the actual connection satisfies it (the invariant at the instance's inputs). A block proved for all inputs has the whole domain |
| 7 | Same build configuration and binary | `netlist` and `module-sha` (both `hnlf-sha256`) bind the block claim and the composition to the same HNLF bytes; a block claim whose `module-sha` differs from the per-block HNLF identity of the instance's module in the top netlist is invalid |
| 8 | Pure in its explicit state; deterministic | an AIG is stateless by construction (state is cut); the receipt's `diff-start` and determinism (section 3.7) are the evidence |
| 9 | Panics and rejections are part of the contract | the netlist has no panics; the importer's *rejections* (section 3.1) are findings, never silent; X is not modelled (section 13) |
| 10 | The netlist is the composition | hierarchy preserved as data (#20798) gives instance boundaries that are the block boundaries; the composition claim is "this netlist's instance of module `M` has `module-sha` equal to the module the block claim cites", plus `tcb.hnl.from-netlist-correct` for the flat form. This is the extraction-fidelity claim VER29 says no contract states: here it is a hash comparison |

Until condition 2 and the composition run exist (a later item), the monolithic miter is the only
whole-CPU evidence, and the report MUST NOT describe the whole as "composed from proved blocks".

---

## 11. Budgets, and the case split

### 11.1 Default budgets

The default budget is the route budget of VOS30 section 8.6.1 as used by `vos-model-sat`
(`Budget::ROUTE`): **50,000 conflicts** for the solver and **`check_work` at most 2^31** literal
visits for `drat-check`, with the proof accepted under `Limits::default()` (`max_vars = 2^20`,
`max_work = 2^32`). The two constants are frozen in `hw-proof` next to a test that reads this section
and asserts it states both numbers (the pattern `vos-model-sat` uses against VOS30). They are printed
in the receipts header (`budget route ...`) so a change is a visible diff.

* A budget MUST NOT be raised silently. Raising it is a specification change with a decision-log entry,
  not a command-line flag. A named larger class MAY be added to this section for a specific claim, and
  the row then carries it (`budget <class>` replaces `route`); it MUST NOT exceed the `drat-check`
  defaults (a proof the default limits reject is "too big", and the remedy is a better encoding).
* Exceeding either bound is `HW05`. It is **not** a failure of the chip and **not** a pass: it is no
  verdict (section 6.5).

Expectation, an assumption to be measured rather than a fact: block miters at 4 bits need tens to
hundreds of conflicts; a whole-CPU `refine` miter (two copies of a netlist of a few thousand gates
plus a 16:1 register read mux, a three-way stack mux, and the ISA step circuit) may be much harder.

### 11.2 The fallback: case split by opcode class

If the monolithic `refine` miter exceeds the budget, split it. Each case is **its own obligation, its
own CNF, its own certificate**:

```text
   refine  =  AND over cases j of  [ refine restricted to  case_j(abs(s), i_1) ]
```

* A **case predicate** `case_j` is a function of the specification-visible inputs (for Ingot-4: the
  halted flag and the first fetched byte). It is built on the **specification side**, so cases are
  named after ISA instruction classes (`LDM`, `ADD`, `JCN`, `halted`, ...).
* Each case obligation asserts `case_j` as an additional unit constraint. Case obligations inherit the
  constraints and `Bad` of the unsplit claim; only `case_j` is added.
* **Coverage obligation (itself checked, `partition` claim).** Soundness of the split depends on the
  cases covering the whole domain, so:
  1. *coverage:* `Boundary(s) and Inv(s) and Env and NOT(case_1 or ... or case_n)` is UNSAT
     (`sat-drat`, DRAT accepted) **and**, when the case predicate depends on at most `MAX_ENUM_BITS`
     bits (the halted flag and an 8-bit byte are 9 bits), also `enumerated`-`full`: the union is the
     whole domain;
  2. *disjointness:* for every pair `j != k`, `case_j and case_k` is UNSAT. (MUST: it keeps each
     class's specification step function unambiguous and each certificate non-redundant. Unsoundness
     comes from a missing cover, not from an overlap, but a disjointness failure signals a mis-written
     predicate and is `HW10`.)
  3. *non-vacuity per case:* every case is satisfiable under the constraints (section 6.4).
  4. *control of the coverage row:* for **each** `j`, drop `case_j` from the union; the coverage
     obligation MUST then be SAT (the dropped case is a witness that was covering something). A
     coverage proof that stays UNSAT when a case is dropped covered nothing by that case, and the
     case list is padded or the predicate is wrong (`HW06`).
  5. *same predicates everywhere:* the coverage row records a structural digest of every `case_j`
     edge (`cases=` in `iface`) and each case row records its own (`case=`); they MUST match, case
     by case (`HW10` otherwise). Otherwise the cases that were proved are not the cases that were
     shown to cover.
* The split claim has a row per case, a row for coverage and a row per disjointness group; the claim
  is only emitted if **all** are present. A missing case row means the claim does not exist; the
  obligation never reports the union of the cases that did finish.
* Each case has its own control (section 7.2): a mutation inside that class's logic.

A claim whose coverage row is absent MUST NOT be reported, and a coverage failure is `HW10`.

---

## 12. Worked example: Ingot-4 (non-normative)

Ingot-4 is the working name for the chip of [PF46](PF46-nibble-4-cpu.md) ("Nibble-4" before #20795).
This section applies sections 3 to 11 to it so that the later items have a concrete list. The facts
come from PF46 sections 4 to 7; the netlist does not exist yet (#20797), so every statement about
*its* behaviour is a claim to be proved, not an assertion.

### 12.1 The machine

* State (PF46 section 5): `R0..R15` (16 x 4), `ACC` (4), `CY` (1), `PC` (W, 8 in the Tiny Tapeout
  profile, 12 architectural), three stack slots of W bits and a 2-bit pointer counting modulo 3,
  `HALTED`, plus the byte-serial microarchitecture's fetch phase (1 bit) and instruction register
  `IR` (8 bits): 113 flip-flops at W = 8, 129 at W = 12.
* Clocking (PF46 section 6.1): one byte per clock. One-byte instructions execute in the clock that reads
  them; two-byte instructions (`FIM`, `JCN`, `JUN`, `JMS`) latch the first byte and execute in the
  clock that reads the second. So `K = 2`, `c = len(first byte)`.
* Program memory is external (PF46 section 7.2): the ROM data byte is a primary input of the core,
  the address is an output. Reset is `DFF_R`, async active-high (PF46 section 9); the pin is `rst_n`
  inverted inside the netlist.

### 12.2 Claim list

| Evidence id | Kind | Method | Inputs the miter ranges over | Rung |
|---|---|---|---|---|
| `gate/ingot4/alu/exhaustive` | `comb-equiv` | enumerated | `ACC` 4, operand 4, `CY` 1, operation selector (about 3): about 12 bits, 4,096 patterns | `exhaustive` (`domain: full`) |
| `gate/ingot4/alu/miter` | `comb-equiv` | sat-drat | the same | `checked` (agrees with the line above, section 7.4) |
| `gate/ingot4/decoder/exhaustive` | `comb-equiv` | enumerated | first byte 8, phase 1, halted 1: 10 bits | `exhaustive` |
| `gate/ingot4/decoder/miter` | `comb-equiv` | sat-drat | the same | `checked` |
| `gate/ingot4/pc/step` | `step-equiv` | sat-drat (+ enumerated: W 8 + select + target 8 + stack top 8 is about 27 bits, 2^27) | `PC` state, jump source, target, stack top | `checked` (+ `exhaustive`-restricted if `Inv` is used) |
| `gate/ingot4/acc-carry/step` | `step-equiv` | sat-drat (+ enumerated, about 15 bits) | `ACC`, `CY`, operand, result select | `checked` |
| `gate/ingot4/regfile/step` | `step-equiv` | sat-drat only (64 state bits: not enumerable) | 64 state bits, write enable, write index, data, read index | `checked` |
| `gate/ingot4/stack/step` | `step-equiv` under `Inv` | sat-drat only (3W + 2 state bits) | stack slots, pointer, push, pop, data | `checked` (under `gate/ingot4/inv/stack-ptr`) |
| `gate/ingot4/reset` | `reset` | sat-drat | all 113 or 129 state bits, `rst` | `checked` (as built at CPU level: `gate/ingot4/cpu-w{8,12}/reset-all`, first form, every flop; and `.../reset`, the second form the refinement cites; see 12.4.2) |
| `gate/ingot4/inv/stack-ptr/{base,step}` | `invariant` (1-induction) | sat-drat | pointer `!= 3` | `checked` |
| `gate/ingot4/step-refinement` (as built: `gate/ingot4/cpu-w{8,12}/refine`, with `.../inv/stack-ptr/{base,step}`, `.../reset`, `.../reset-all` and, for the debug pin, `.../dbg/miter`: 12.4.2) | `refine`, `K = 2`, **including the address-bus observation at each clock** (section 5.6; there is no separate observation-free row to cite) | sat-drat (case-split on failure to fit the budget) | state, two ROM bytes, `TEST`, reset input | `checked`; supports `gate.isa-equivalence` and `uarch.fetch.pc-trace` |
| `gate/ingot4/bmc/...` | `bmc(N)` for any invariant that is not inductive | sat-drat | | `bounded(N)` only |

As built in `ingot4-proofs` (slice 2), the three stack rows above are one per stack width, because an
`invariant` claim and the reset claim it cites are about one netlist: the reset claim is
`gate/ingot4/stack-w8/reset` (and `-w12`, `model/stack-d3-w3`), the invariant
`gate/ingot4/inv/stack-ptr-w8/{base,step}` (and `-w12`, `model/inv/stack-ptr-w3`), and the step claim
under it `gate/ingot4/stack-w8-under-inv/miter` (and `-w12`, `model/stack-d3-w3-under-inv`), which cites
both. The all-states stack claims (`stack-w8` and the others) remain. The program counter,
accumulator and register-file reset claims are `<block>/reset` (`regfile-16x4/reset` and `model/regfile-4x1/reset`).

The first block rows are the **calibration** rows of section 7.4: ALU and decoder are enumerable, so the
`enumerated` and `sat-drat` verdicts must agree, including on their controls. The register file, the
stack and the whole CPU cannot be enumerated (2^64 and beyond), which is why the SAT path must first be
calibrated on the blocks where both exist.

### 12.3 The invariant: the stack pointer is never 3

PF46 section 5: "three registers of W bits and a pointer that counts modulo 3. `push`: write slot
`ptr`, then `ptr <- (ptr + 1) mod 3`. `pop`: `ptr <- (ptr - 1) mod 3`, then read slot `ptr`." The
oracle stack (`intel4004-gatelevel`, `stack.rs`) states "pointer (0, 1, or 2)" over a 2-bit register
and `(ptr + 1) % 3`. A 2-bit pointer has four values; value 3 is not a legal pointer, the specification
does not define a stack with a fourth slot, and what the *netlist* does at 3 is whatever its next-state
logic happens to compute. So the specification of `push` and `pop` is only meaningful on `ptr != 3`:

```text
   Inv_stack(s)  =  NOT( ptr[1] AND ptr[0] )
   base:  reset forces ptr = 0                                     (section 5.5: ANY state, reset input 1)
   step:  from 0, 1, 2:  push gives 1, 2, 0;  pop gives 2, 0, 1;  otherwise ptr holds. None is 3.
```

This is the mod-3 counter of section 3.8 (and its `NOR`-based next-state logic). It is **expected** to
hold in the netlist if the pointer logic maps 0, 1, 2 to 0, 1, 2; the claim is what checks that. If the
netlist's push/pop logic could produce 3 (a `+1` without the wrap), `Bad_step` is SAT with the
state that does it, and the finding is a real bug in the netlist. The `stack/step` and `step-refinement`
claims are stated under this invariant. The necessity control (section 7.2): drop `Inv_stack`; the
claims become SAT with a pointer-3 state, because the specification's `(3 + 1) mod 3` differs from the
netlist's own value at 3. (Expected, not asserted: it depends on the netlist.)

*Result (`ingot4-proofs` slice 2).* The invariant holds: `base` and `step` are UNSAT with accepted
certificates at W = 3, 8 and 12, the netlist's `at_last` correction wraps 2 to 0. The necessity
control was run as a test, because the engine has no `M-relax` control yet: the pure mod-3 stack
specification (nothing defined at `ptr = 3`) against the same netlist with no `Inv` is SAT, and the
counterexample's state has `ptr = 3`. A stack generator with the wrap removed (`+1` with no `at_last`)
makes `Bad_step` SAT with `ptr = 2`, `push = 1`.

### 12.4 The refinement, for Ingot-4

```text
   Boundary(s)    = ( phase = 0 )
   Inv(s)         = Inv_stack(s)  [ and whatever strengthening the inductive proof shows it needs;
                                    each added conjunct is its own claim ]
   abs(s)         = ( PC, ACC, CY, R0..R15, stack slots 0..2, ptr, HALTED )       wiring only
   dont-care      = candidate: IR on Boundary states (or empty if reset covers it)  (justified by 5.3)
   ext            = ( b1 = i_1.rom, b2 = i_2.rom, test = i_c.test )               c is the executing clock
   done_1         = halted  or  ( instruction length of b1 is 1 )     done_2 = true
   obs_1          = ( addr = PC )            obs_2 = ( addr = PC + 1 )          memory port, mandatory
   Rst, Init_A    = ( rst_n = 0 ),  the ISA model's reset state
   length(b1)     = 2 for  JCN 0x1_,  FIM 0x20 0x22 ... 0x2E (low nibble even), JUN 0x4_, JMS 0x5_;
                    1 for everything else, including 0x21 0x23 ... (SRC) and the other unimplemented
                    opcodes, which PF46 section 4.3 says decode as NOP
   step_A         = the Rust ISA model (#20805):
                    NOP, HLT, JCN, FIM, JUN, JMS, ADD, SUB, LD, XCH, BBL, LDM,
                    CLB, CLC, IAC, CMC, CMA, RAL, RAR, TCC, TCS      (21 opcodes, 163 bytes)
   halted step    = identity on the whole state, consumed = 0, clocks c = 1       (settled: ISA-ingot4-step-model.md
                    section 3, checked against the netlist for all 256 rom_data values by ingot4-isa)
```

Details that the netlist and the ISA model MUST settle before the claim is stated, and the claim
exposes if they differ (each is a place the spec is not final):

* PF46 says `HALTED` "freezes the PC" and the machine "until reset". Whether a halted machine also
  freezes `phase` and `IR`, and consumes no ROM byte, is not stated; the ISA step for `halted = 1` is
  taken as the identity with `c = 1` (`done_1` includes `halted`, so a halted machine never reads a
  second byte; without that, `done_1` would depend on a ROM byte the halted machine ignores).
* `JCN`'s page is the page of the *next* instruction (PF46 section 4.2); `abs(PC)` at a `JCN` is the
  address of the first byte, so the ISA model's `PC` arithmetic is on the `JCN`'s own address plus 2.
* "Unimplemented opcodes decode as NOP" (PF46 section 4.3) differs from silicon for opcodes whose
  silicon form is two bytes (`ISZ`, `FIN`...): on Ingot-4 they are one-byte NOPs, and their would-be
  second byte executes as an instruction. The ISA model is the arbiter; the oracles differ and the
  lock-step harness already treats such programs as harness errors.

The case split of section 11.2 would be: `halted`, then one case per implemented instruction class
(21 opcodes, with `NOP` including the unimplemented encodings), a partition of the 9-bit space
`(halted, b1)`, whose coverage is both enumerated (512 patterns, `domain: full`) and SAT.

### 12.4.1 The mid state

In the two-byte case the intermediate state `s_1` has `phase = 1` and `IR = b1`. The claim does not
say what it equals beyond "the second clock leaves it". If a later chip adds an observable mid-state
(a wait state, a debug probe), the claim kind gains an `obs` entry for it; nothing here changes.

### 12.4.2 As built (`ingot4-proofs` 0.5.0, #20806)

**Claim ids.** The ids differ from the sketch of 12.2 (the engine wants `gate/<chip>/` and the claims of
one netlist share a prefix); downstream composition cites these, per width W = 8 and W = 12
(`receipts/cpu.txt`, commands `gen-cpu` and `check-cpu`; six rows a width, emitted together, section 8.8):

| row | kind | what it says |
|---|---|---|
| `gate/ingot4/cpu-w{W}/inv/stack-ptr/base`, `.../step` | `invariant` | pointer `!= 3`, 1-induction on the top |
| `gate/ingot4/cpu-w{W}/reset` | `reset`, second form | one `rst` clock reaches `Boundary`, `Inv` and `Init_A` (cited by the refinement) |
| `gate/ingot4/cpu-w{W}/refine` | `refine`, `K = 2` | the step refinement (cites the three rows above) |
| `gate/ingot4/cpu-w{W}/reset-all` | `reset`, first form | one `rst` clock clears **every** flop, `IR` included (PF46d section 7) |
| `gate/ingot4/cpu-w{W}/dbg/miter` | `comb-equiv` | `dbg = halted ? R[rom_data[3:0]] : ACC`, on the netlist with its flops cut to inputs |

The settled design above was built as written; what differs, and what the refinement does **not** say:

* **Separate receipt and budget.** The receipt header prints the budget, so the CPU rows are generated under
  their own `Limits` (10,000 conflicts, 2^27 checker work, 8,192 refine ANDs, 80 candidates,
  200 solves, `max_refine_k` 2, 4 observed ports), a little above the measured need, and
  `receipts/blocks.txt` stays byte for byte unchanged.
* **Monolithic.** No case split (11.2) was needed. Measured, release build: `refine` 5,173 AND nodes at W = 8
  (4,198 conflicts) and 5,837 at W = 12 (4,218); about 1 s each; 13 MB; the `dbg` miter 1,363 / 1,471 ANDs, 144
  conflicts, about 40 ms. The whole `gen-cpu` takes about 3.4 s (2.3 s was measured before
  the two added claims per width, on a machine of unknown relative speed): the two first-form
  `reset-all` claims cost about 0.4 s each, spent by the engine on one DRAT-checked obligation per flop.
* **Scope: `dbg` and `phase`.** The refinement observes `rom_addr` (memory port), `cy`, `halted` and
  **`phase`** (0 at clock 1, 1 at clock 2, the only case in which clock 2 is observed). It does **not** observe
  `dbg`: while halted the pin reads the same clock's `rom_data`, which `obs_k` may not read (the ROM has zero
  latency), so no observation can state it and `dbg` is `ignore_output`. A swapped debug mux
  leaves every refinement row UNSAT. It has its own claim, `dbg/miter`, a `comb-equiv` over
  `dbg_cut(top)`: the CPU netlist with every flop turned into an input bit of a new port `q` (the ids do not
  change: flop `k` and bit `k` of `q` have the same id) and only the `dbg` output kept. It is a claim about
  that derived netlist, whose digest is in the row; the cut is mechanical (`tests/cpu_reset_dbg.rs` simulates cut and
  whole CPU on random states and compares `dbg`), it holds for every state, and it needs no engine change.
  The swapped mux is SAT; every single-gate edit of the cut is SAT except the four low `cur` mux bits, which
  only matter while running (when `dbg = ACC`) and are checked equal by simulation.
* **The reset of `IR`.** An earlier draft said the second-form reset "zeroes `IR`". It does not: that claim
  reaches `Boundary`, `Inv` and `Init_A`, none of which reads `IR`, so flipping the reset value of any `IR` flop
  leaves the second form, the invariant and the refinement UNSAT (tested). `IR` is a don't-care **in
  substance**, and what justifies that is the refine row itself: `IR` is free on every boundary state, so a
  stale `IR` read at a boundary is SAT (a swapped byte mux). `D` stays empty (`IR` is a control flop). PF46d
  section 7 (`rst` clears every flop) is the first-form `reset-all` claim, which sees all 113 / 129 flops
  (flipping any one reset value is SAT, tested for every flop).
* **`Inv` is decorative here, and the necessity control of 12.3 cannot be shown.** The invariant is
  re-established on the CPU netlist (the citation rule needs the cited claim and the citing claim to be about
  one netlist) and stated as 12.4 asks, but the refinement is UNSAT with a constant-true `Inv` as well
  (tested). Dropping the invariant therefore cannot be a failing control: the ISA model's `sp = 3` clause says
  what the netlist does there (the pointer indexes like 2), so it agrees with the netlist even at the
  unreachable value, and the pointer invariant is 1-inductive anyway. Harmless: the clause is unreachable and
  the invariant is shown (`checked`) on this netlist.
* **`Rst`** is the `rst` pin high (this kit's reset is active high, not `rst_n` low). `Init_A` is the ISA
  model's own `State::reset` (every field 0), derived, not rewritten; a test ties it to the scalar reset state
  of the ISA crate.
* **Stack rotation.** Oracle slot `k` is netlist slot `(k + 1) mod 3`; a wrong rotation is SAT at `(c) abs`.
* **Layout by name.** Each abstract field is found in the flat netlist's symbol table; a renamed flop is a refusal.
* **Controls and mutation.** Every single-gate edit of the cone of `Bad` at W = 8 (2,594 edits) is caught
  (2,536) or shown equivalent by the same engine (58, UNSAT with a certificate). The equivalents are checked by
  a second method that does not use the claim's own `Boundary` or `Inv`: from every program-reachable state shape
  (`phase = 0` with any `halted`, byte and `IR`; `phase = 1` running with a two-byte `IR`), comparing all outputs
  (`dbg`, `phase` included) and all flops (`IR` included) after every clock; the only differences allowed are in
  `dbg` (then the `dbg` claim must catch it) or in the `IR` flops. W = 12 is swept at every sixth edit in the tests
  (2,750 edits in a full run, 2,692 caught, 58 equivalent). All 29 `ingot4_isa::Defect` rules are SAT at W = 12; at
  W = 8 two change only bits above bit 7 and are shown harmless. Reset-value flop edits are the controls of the two reset claims, not the
  refinement's (`rst` is low there).

### 12.5 Dependencies of the items

```text
  #20799 hnl-aig  ->  #20800 exhaustive ALU + decoder          #20801 ALU miter (+ calibration)
                  ->  #20803 transition system + reset
  #20803 -> #20804 invariants (stack-ptr 1-induction)
  #20797 + #20805 + #20804 + #20802 -> #20806 whole-CPU refine (monolithic, then VQ4 comparison)
  all -> #20808 evidence rows, per-chip ids proposed
```

---

## 13. Non-goals and honest limits

* **No timing.** Nothing here says a netlist meets a clock period, has no race, or that setup and hold
  hold. `gate.sequential.ideal-dff` and the single-clock assumptions are *declared*, and
  `phys.silicon.realization` and `phys.side-channels.out-of-scope` stay open floors. A hardware
  `refine` row is a statement about a **simulator-level netlist**, not about silicon.
* **No physical or side-channel claim** (power, EM, glitch, fault injection).
* **No X-propagation, no tri-state, no latches, no multiple clocks, no falling-edge flip-flops.** They
  are rejected (section 3.1), not approximated. A design that needs them is outside v1.
* **No SAT-based claim reaches `proved`.** The checker and the encoding are our own and unverified
  (`tcb.drat.checker-correct`, `tcb.bitblast.encoding-correct`). The ceiling is `checked` until
  #20814.
* **The specification is only as good as its source.** A Rust ISA model (interim) is not a Warrant
  machine; the gap is `gate.isa-model.rust-not-warrant`. The model's agreement with the oracle
  simulators is by lock-step, not proof.
* **Free-input ROM over-approximates** (section 5.6): UNSAT is sound; a SAT counterexample may be
  unrealisable by any ROM. The tool says which.
* **The reset claim needs the asynchronous-control rule.** A design that generates reset from state is
  rejected, not analysed. The one exception is the designated synchroniser of section 3.9; its timing is
  assumed, not analysed.
* **Pipelines, caches and interrupts** need other claim kinds (refinement under flush; trace
  contracts). They are future work (the ladder of #20816).
* **Equivalence is to the claim, not to the intent.** A wrong specification that the netlist implements
  correctly proves the wrong thing. The lock-step against two independent oracles, the calibration of
  section 7.4 and the specification digest in every row are what narrow this; nothing eliminates it.

---

## 14. Open questions, and judgment calls to review

Each is a place where this document chose, and a reviewer should check the choice.

| Id | Question | Chosen here | Alternative |
|---|---|---|---|
| HQ1 | Is a sampled-at-boundary refinement (section 5.6) enough, or must it be a stuttering refinement with `abs` extended to mid states? | **Resolved:** boundary-sampled, plus (b') `not Boundary(s_k)` for `k < c`, plus mandatory memory-port observations (section 5.6). | Extend `abs` to mid states with `abs(mid) = abs(prev boundary)` and prove the netlist never "reverses"; heavier and unneeded for Ingot-4. |
| HQ2 | The report grammar's generator label for a SAT-DRAT result | `proved` (VER31 vocabulary), computed rung `checked` | **Resolved:** the current mechanism stays until VER31 is amended; the amendment (a generator label `checked`, so no tool writes `proved` for hardware) is **recommended** and recorded as a follow-up, not made here. |
| HQ3 | Where the certificate digest lives | **Resolved as chosen,** plus: the manifest certificate must come from the same run that passed `check` (section 8.8). | Commit a certificate id of CNF digest plus checker acceptance, solver-independent; loses the DRAT digest. |
| HQ4 | `MAX_ENUM_BITS` | **Resolved:** 30 for `gen`, counting every AIG input incl. state bits; a lower CI value is allowed and is recorded/handled as in section 8.2 (`enum-bits`, `not-rechecked`). | |
| HQ5 | The mutation walk limit | **Resolved:** first-kill index (cone of influence, `Unknown` is `HW05`) **plus** the per-conjunct and per-class controls as MUST; the full sweep stays SHOULD. | |
| HQ6 | Reset from state-dependent controls | **Resolved:** rejected (`HW01`), as chosen. | model as a loop through `q_eff` and solve; no use case. **Amended (#23051):** one designated reset synchroniser is allowed (section 3.9) |
| HQ7 | Mid-run reset in `refine` | `not Rst(i_k)` in `Env`; the reset claim (second form, a MUST) covers every state | include `Rst` free in `refine` with `Init_A(abs(s_c))` when `Rst`; a stronger single claim. Adequate as chosen because of the citation closure of section 8.8 |
| HQ8 | `Inv` for the whole machine is 1-step inductive over *all* states; `Boundary` is a separate predicate | **Resolved:** as written; boundary-only conjuncts are allowed in `refine` if established solely by the reset claim and (b) (with a derived reset: by the release obligation and (b), section 3.9.5), and are marked `boundary-only` (section 5.6). `phase` is not folded into `Inv`. | |

### 14.1 Review amendments (2026-12-07)

An independent soundness review confirmed the core (flop cut, `q_eff` tables, reset-defined `Init`,
spec-side `c`, induction obligations, miter derivation, fail-closed `check`, the rung cap) and found two
unsound items and several risks. The amendments, by item:

1. **Memory ports observed** (unsound). 5.6: driven ports MUST be in `obs_k`; (d) mandatory;
   `obs_k` excludes `i_k`; label "correct given supplied bytes" otherwise; 8.6; 9.1; 12.2 merged.
2. **Citation closure** (unsound, reporting). 5.3 second form is a MUST over the same edges; 8.2
   `reset` and `iface` columns; 8.8 closure rule; also `step-equiv` under `Inv` and split claims.
3. **Per-conjunct controls and per-class witnesses; `Env` over inputs only.** 7.2, 6.4, 5.4, 5.6.
4. **The mandatory control is a netlist mutation;** `M-spec` and `M-relax` are additional. 7.2.
5. **(b')** `not Boundary(s_k)` for `k < c`. 5.6, 6.1.
6. **Strengthened invariants:** the same conjunct set in every row. 5.5.
7. **Composition:** abstract block outputs are `dom ? spec : free`. 10.1.
8. **Partition coverage control** (drop each `case_j`) and case digests. 11.2.
9. **`bounded-cycles-per-instruction` discharged by (b) and (b')**, not (a). 9.2.
10. **`Rst(i)` and `Init_A`.** 5.3, 3.5, 6.4.
11. **`done_1` includes `halted`;** causality of `done_k`/`obs_k` checked structurally. 5.6, 12.4.
12. **Status words:** chain capped at `checked`; the computed rung is printed beside the generator
    label. 10.2 #1, 8.8.
13. **Differential compare points** and `load_state` with an asserted reset. 4.1.
14. **Control candidates:** `Unknown` is `HW05`; candidates restricted to the cone of influence;
    receipt columns for the interface. 7.2, 8.2.

Open questions HQ1 to HQ8 are resolved in the table above.

### Facts that conflict between sources (recorded, not resolved here)

* **VER13 section 4.4 versus PF46 section 6.** VER13's R3 text assumes `gate.clocking.one-instruction-per-cycle`
  and "step count = clock count". Ingot-4 spends 1 or 2 clocks per instruction. Resolved by the
  proposed `gate.clocking.bounded-cycles-per-instruction` (section 9.2), of which the VER13 id is the
  case `K = 1`.
* **`gate-netlist-format` ("Power-up value is 0") versus the reset claim.** The simulator starts every
  flip-flop at 0; the proofs must not (section 3.5).
* **#20799 names the Python `HnlSimulator` for the differential test; the epic's owner decision keeps
  it untouched and puts new work on the Rust simulator (#21017).** This document names the Rust
  simulator as E1.
* **`gate-netlist-format` cites "PF46 sec. 11" for the `DFF_R` decision;** PF46 section 11 is the critical
  path, and the `DFF_R` decision is in PF46 sections 9 and 15. Cosmetic.
* **VER00 section 7.6.1 says the one-step claim is against "the Warrant ISA model".** No such
  model exists; the interim is a Rust model, recorded as a gap id (section 9.2).

---

### 14.2 Slice 1 implementation notes (`hw-proof` 0.1.0)

Where the first implementation made a call the text left open, or tightened it:

* **Candidate order (7.2).** HNLF carries no cell names, so control candidates are ordered by cell index, then by the catalogue order of 7.1, not by name.
* **`M-invert`** complements the cell by switching to the complement kind (`AND2` to `NAND2`, `BUF` to `NOT`); `MUX2` has no complement and is skipped.
* **`Inv` and inputs (5.2).** An `Inv` whose cone contains a primary input is refused with `HW10`, symmetric to an `Env` that reads state.
* **Size guards (11.1).** An AND-node count above `max_ands` is `HW01` (input refused); a CNF above the checker's default `max_vars` (2^20) is refused before solving with `HW04`, because it is a limit of the checker (6.5): the checker would refuse the proof.
* **Citations (8.2).** A step claim that uses `Inv` cites an `invariant` row and a `reset` row. Slice 1 has neither claim kind, so no citation can be honoured, whatever it names: an id that is no row, the id of the citing claim itself, or the id of an unrelated row of the same receipt. The refusal is therefore **unconditional**: `gen` returns `HW10` for any claim that carries an `inv` or a `reset`, before it is run, and `Row::render` refuses a row that carries either. A row that cites an `inv` or a `reset` also ranks no higher than `tested`, whatever its method, so the engine never presents an unestablished citation at rung `checked`. `prove` still accepts `with_inv` (for the engine's own tests). **Superseded in slice 2** (section 14.4): with the `invariant` and `reset` kinds, the citation is resolved against a row of the cited kind, about the same module, in the same receipt.
* **Budgets (11.1).** `Limits` above the route budget (50,000 conflicts, 2^31 checker work) are refused with `HW01`; there is no API to a bigger budget.
* **`domain: full` needs a native form (2.2, 7.5).** The label of a `full` row says the specification was checked against a native function. A `full` row is therefore emitted only when the claim carries a native form; without one the enumeration still runs as calibration (7.4) but only the `/miter` row is emitted. A restricted row's label makes no native claim, so it is emitted regardless, and its `cases` field is the live count (patterns on which the constraints hold), not `2^n`.
* **HW04 and HW05 (6.5).** The table is followed literally: a DRAT rejected, absent, or over `drat-check`'s own limits (including a CNF above its variable limit, refused before solving) is `HW04`; an accepted proof whose `check_work` is above the budget, and a conflict budget used up, are `HW05`.
* **Independent replay (7).** Every SAT counterexample, for the claim and for each control, is replayed on the AIG evaluator and on `hnl_flat::Machine`; the disagreement must reproduce on both or the run is an internal error. This is E1 in the sense of section 4 for slice 1; the `hardware-vm` simulator replay is pending.
* **Predicate stability.** `Env` and `Inv` are rebuilt on every miter. Each cone has a structural (Merkle) digest: a node's hash is computed from its kind and its operands' hashes with the two operands of an AND sorted by hash, so no node index enters it and the same predicate has the same digest over the netlist and over any mutant of it. The digests of the miter that is solved are the **single reference**; every control build is compared with that reference and any difference is `HW10`. (A comparison of the first build with a last rebuild is not enough: a predicate could be restrictive on exactly those two.)
* **What a claim may do to the graph.** A claim's code runs against the miter's graph. After it returns, the engine requires (`HW10` otherwise): exactly the primary-input and state variables are free; the netlist's part of the graph is node for node what was imported; every node the claim added reads only nodes below itself; every edge it returned is a node of the graph. An edge of a different graph, used directly or as an operand, is refused by the last two.
* **Two forms (7.5).** A claim with separately written symbolic and concrete forms, or a native form, is only checked for agreement by enumeration. `prove` refuses it (`HW10`) when the block has more AIG input bits than `enum_bits`, so no `checked` row rests on forms nothing compared.
* **Enumeration work budget.** `enum_bits` (at most 30) bounds patterns, not time: 30 bits at `max_ands` = 2^19 would be about 10^13 node evaluations. So one enumeration is also capped at `MAX_ENUM_WORK` = 2^30 units of 64-lane words times (AND nodes + port bits + 1, plus 64 lanes of port bits + input bits + 8 when a native form is cross-checked lane by lane), about a second in release; it is a constant, not a `Limits` field, so it cannot be raised by a caller. A block within `enum_bits` but over the budget is treated exactly as a block above `enum_bits` (SAT path only, and a two-form or native claim is `HW10`); `enumerate` called directly refuses it with `HW01`. Measured in slice 1 on the ripple adder with a native form (whole `prove`): 17 input bits 17 ms, 21 bits 0.26 s, 23 bits 1.1 s (release; 13.8 s in a debug build), doubling per bit.
* **The symbolic domain is not replaceable.** `Symbolic` values carry an identity from their constructors; a closure that assigns a fresh one through `&mut Symbolic` (to drop the sticky fault or the AND budget) is `HW10`. The chip name carries no forbidden word, an empty job list is `HW10`, the claim id is validated at the top of `prove`, and every field of a row has a grammar `Row::render` enforces (digests, `iface`, the closed set of labels). Caller text in a message is escaped, capped at 160 characters and has forbidden words masked.
* **Identifiers (8.2).** Claim, constraint and module ids are `[A-Za-z0-9_./-]`, not only dashes; a violation is `HW10`. An id may not carry a forbidden word (8.6), matched **on whole tokens**: the id is split on `_ . / -`, and a word of the list is carried when its own words are consecutive tokens (`gate/x/proved`, `top.certified-correct`, `a/proof_of.correctness` are refused; `improved-adder`, `approved` are names and pass). Labels and messages, which are prose the engine writes, keep the substring rule. The accepted price of the token rule is that a word glued to other letters with no separator is a different token.
* **Forbidden words in messages (8.6).** Two tests: a scan of every string literal of the library (decoded as the compiler decodes it, alone and joined with its neighbours in a statement, test modules excluded by brace matching), and a check of the `Display` of every failure any test suite provokes.
* **The `spec` digest** binds the caller-supplied specification **text**, not the specification code. It is the caller's job to keep them in step.
* **Pending in slice 1 (done in slice 2: `reset`, `invariant`, `bmc`, citation closure):** `refine`, the case split, the `M-relax` and `M-spec` necessity controls, the cycle-simulator replay, a partial `check`, and the `abs`/`k`/`diff-start` receipt fields.

### 14.4 Slice 2 implementation notes (`hw-proof` 0.2.0)

`reset` (first form), `invariant` (1-induction over a conjunct set), `bmc(N)` and the citation closure.
Where the implementation made a call the text left open:

* **One obligation, one CNF, one row.** `reset` is one row (id = claim id). `invariant` is `base_j` and
  `step_j` per conjunct. `bmc(N)` is one row. Each has its own non-vacuity witnesses and controls.
* **Row constraints.** reset and base: `Env(i)`, `Rst(i)`, `s` free. step_j: `Env(i)` and the whole `P(s)`.
  `P(d)` is the single instance of `P` with its state variables substituted by the next-state edges (P
  reads state bits only; an input in its cone is `HW10`). `Env` and `Rst` read input bits only. All are unit clauses, no assumptions.
* **`bmc(N)` counts the reset clock.** The `N` states are `s_0 .. s_{N-1}` of the 5.5 `base(k)` definition:
  `N = 1` is the base obligation over all conjuncts at once. `Env` is asserted at every clock, `Rst` at
  clock 0 only. The unrolling admits each copy of the cut only if `max_ands` still holds before the copy is
  added, and `N` is at most `Limits::max_bmc_depth` (32). Rung and label: `bounded(N)`, below `checked`.
* **Controls.** The netlist candidates are chosen through the cone of influence of `Bad` (flops reached
  through reset and set pins as well as D), and for reset, base and bmc the whole reset network (every
  `DFF_R`/`DFF_S` flipped at once) is appended to the catalogue (7.1): a base row can be robust to any single
  wrong reset value. Per-conjunct controls (7.2) flip one conjunct's evaluation (`FlipProp`) or one reset
  bit (`FlipBit`); each control model is replayed on both engines and must pass on the unmutated netlist
  (`HW06` otherwise). A constant property has no control and is refused.
* **A step counterexample is not "the invariant is false".** `step_j` is SAT when `P` is not inductive; the
  counterexample may be an unreachable state. The message names the obligation; it never claims the property
  fails.
* **Citation closure (8.8), what is checked.** For a citing row: every cited row exists, is about the same
  module (`module-sha`), and its `iface` parts equal the citing row's: `inv` (against every invariant row),
  `rst`, and `env` (against both the invariant and the reset rows; both absent, or both present and equal).
  The citing claim states `Rst` (`with_rst`); the cited claims are of kind `invariant` and `reset` and are in
  the job list and passed. Only a step-equiv claim may be stated under an invariant: a comb-equiv claim has no
  state, and a stated `Inv` or `Reset` on one is `HW10`. The `inv` part is the digest of the **conjunct set**,
  so a step claim stated under `P` cites an invariant claim proved over a set whose digest is that of `P`
  (one unnamed conjunct, or the same named set, in any order; a subset is a different digest).
  A strict `gen` returns the first prove failure of the job list before resolving any citation, then citation
  failures in job order; duplicate claim ids, and two claims that could emit the same row id, are `HW10` for
  the whole job list, also in `closure` (which returns an error, not a refusal of one job). Rungs: `rungs(&rows)` runs
  the per-row audit described below and ranks a row that fails it `tested`. `rung_of` alone cannot see the closure and ranks any row that
  cites at `tested`. `Row::render` refuses rows whose fields tell two stories (method, kind, `k`, `bounded`,
  citation and label must agree).
* **Citation closure, how it is computed (review of 0.2.0, second round).** `receipt::resolve` is the one
  function behind `gen`, `check` and `closure`. It is the least fixed point of 8.8 over job positions, so a
  job is emitted only after the jobs it cites are in the emitted set; a cited job that emits nothing, for any
  reason, takes its citers with it, transitively. Before a job enters, each of its rows must be an id the job
  planned (`planned_row_ids`), must not repeat, and must render. A citation cycle has no first member and
  never enters: **in this slice a cycle emits nothing** (no public constructor can build one). The group rule
  of 8.8 (the reset claim and the `refine` claim cite each other and are emitted together or not at all) is
  NOT implemented by this resolver; `refine` will need it, as a strongly connected component treated as one
  node of the same fixed point. The audit of 8.8 runs on the emitted rows afterwards.
* **The `Env` citation rule is exact digest equality, which is conservative.** A citing claim proved under a
  **strictly stronger** `Env` than the cited invariant's is refused (`HW10`), although citing would be sound:
  an invariant that is inductive under `Env_inv` holds on every run under `Env_inv and X`. The extreme case is
  an invariant that is inductive with no `Env` at all and a step claim stated under some `Env`: refused
  (`closure::a_citing_claim_under_a_stronger_environment_is_refused_even_though_it_would_be_sound`). The **case
  split (11.2) will need the weaker form**, "the cited `Env` is a conjunct of the citing `Env`" (each case adds
  its own case predicate to a shared environment), checked structurally on the conjunct digests the way `inv`
  is a digest of a conjunct set; the same form must hold against the cited `reset` rows. Until then a claim
  under a stronger `Env` needs its invariant and reset claims restated under that `Env`.
* **No assumption without a citation (review of 0.2.0, third round).** A block claim whose miter assumes a
  state predicate MUST cite the `invariant` claim that proves it. The conjunct builders (`with_conjunct`,
  `with_predicate`) exist only on `PredicateClaim`, the type `Claim::invariant` and `Claim::bmc` return, so a
  comb, step or reset claim has no builder that adds an uncited predicate; independently of the types, a
  non-transition claim with predicates and no cited `inv` is `HW10` in `prove`, `obligation_cnf` and in the
  job-list check behind `gen`, `check` and `closure`. In the rows: the `iface` carries an `inv=` part
  **exactly when** the row is an invariant or bmc row or it cites, and a `restricted:` domain lists the row's
  `env` and `inv` ids, at least one (an empty list is malformed). Both are `HW10` in `Row::render`.
* **Each predicate is called once per build (third round).** The step obligation needs `P` at `s` and at
  `d(s,i)`, and `bmc(N)` needs `Env` at every clock. The claim's code is called **exactly once** per build
  for `Env`, for `Rst` and for each conjunct, over the clock-0 inputs and the state variables; every other
  instance is a **structural copy** of that one cone with its variables substituted (`Template::over`).
  Every domain, free-variable and cone check runs on the single instance, and the digest in `iface` is of
  that instance. So a predicate with state cannot be one thing where it is assumed and digested and another
  where it is proved, or at a later clock: there is no second call. Across builds (the proof, each control,
  each witness) the digests of `Env`, `Rst`, every conjunct **and the specification's compared bits** must be
  equal, `HW10` otherwise. Block claims (comb, step) are one clock and already called each piece once per
  build; the specification's digest was the part missing from their cross-build comparison.
* **What `conj-controls` is evidence of (third round).** On a transition row the per-conjunct control cannot
  come out UNSAT once the obligation is UNSAT and the witness passed (every point of the premise satisfies
  the conjunct, and the premise has a point). It is kept as the MUST of 7.2 and documented as a self-check
  of the builder, encoder and replay; the UNSAT arm guards against a builder that drops a conjunct. It was
  not replaced by `M-relax`, which may legitimately stay UNSAT (the worked example of 7.2) and so can only
  be informational.
* **`rungs` audits what it ranks (third round).** `rungs(&rows)` is handed rows, not jobs. It runs the same
  per-row audit as `gen` runs on its own output and ranks a failing row `tested`: unique row id; consistent
  fields; at most 256 cited ids, sorted, none twice; every cited row is another row of the set, of kind
  `reset` or `invariant`, citing nothing; exactly one reset row, whose id is the row's `reset`; every cited
  invariant row is a row of the row's `inv`, each conjunct with its base **and** its step row; equal module
  name, netlist and `module-sha`; equal `inv`, `rst`, `env` parts. A row that passes ranks
  `min(own rung, cited rows' rungs)`; cited rows cite nothing, so this is linear.
* **No default in the passing direction.** A missing part of a transition claim is refused where it is read,
  not defaulted: `Ob::build` returns `HW10` for an obligation that needs `Rst` and has none, and for a reset
  claim whose `init` is not one value per state bit. (A default of the constant FALSE for `Rst` made the
  constraint set unsatisfiable, the direction in which an obligation passes; `false` for a missing `init` bit
  agreed with every design that resets to 0.) The defaults that remain read as SAT, as a violated property or
  as a constraint that does not hold, and a test pins each.
* **The environment of an invariant is now enforced, not deferred.** `Env` is part of every invariant row's
  constraints, so an invariant proved under an `Env` is a statement about runs under that `Env`. The closure
  requires the citing claim to state the same `Env` (equal digest) or none where the cited rows state none.
  A step claim that names an invariant proved under `Env` but adds no `Env` of its own (or the reverse) is
  `HW10`: the two are about different input spaces. `Env` is also checked to read no state bit at **every**
  clock of a `bmc(N)` unrolling, not only clock 0.
* **Row control field.** `control sat-reset-network` marks a row whose killing control was the whole reset
  network flipped at once (it is offered only when at least two `DFF_R`/`DFF_S` flops lie in the obligation's
  cone of influence). `control-index` is the position of the killing control in the obligation's candidate
  list the obligation was offered (netlist mutations first, the reset network last when offered); it is present
  on every transition row.
* **Reset predicate.** `Rst` that reads a state bit is `HW10`. Its structural cone digest is the `rst` part of
  `iface`; a reset claim has no `inv` part.
* **Limits.** `max_conjuncts` (32), `max_bmc_depth` (32), `max_state_bits` (1024), each with a ceiling the
  validator enforces as `HW01`.
* **Not done: the enumeration calibration (7.4) for the new kinds.** The oracle for the new kinds is a
  structured fuzz (random 1 to 5 flop designs of mixed reset styles and shift chains, reverse-Polish and
  reachability-derived predicates) cross-checked against explicit-state breadth-first search on
  `hnl_flat::Machine` for the reset verdict, the 1-induction verdicts and the bmc verdicts; the engine and the
  oracle agreed on every design. Most bmc depths sit on the oracle's boundary (the first-violation depth and
  the depth before it), and the fuzz was checked to fail against an engine whose bmc drops its last clock.
* **Not done:** the `M-relax` necessity control, k-induction with k > 1, the second reset form and the don't-care
  set (they belong to `refine`), and the cycle-simulator replay.
* **Counterexample shape for `bmc`.** `Counterexample.i` is the concatenation, clock-major, of the per-clock
  input vectors; no field was added.

### 14.5 Slice 3 implementation notes (`hw-proof` 0.3.0): `refine` and the second form of `reset`

What was built, where it settles an open point, and where it diverges from the text above. Every
divergence is also in the commit message of the change that made it.

*Amended by VER04y 7.2 (#21626):* the driver described here is the `NetlistSystem` of a generalised
`TransitionSystem` driver; the `Rst` requirement, the `Boundary` and `Inv` minima and the second-form
citation below are properties of that netlist system (14.7).

* **New vocabulary, a new trait.** `Machine` (not `Spec`): `step`, `init`, `ext`, `done`, `obs` and the optional
  class predicates are six separately causal functions of the specification, each handed **all K clocks** of
  inputs so that the engine checks the cone of what it returned (a function that was only ever given the clocks
  it may read could not be wrong, and so could not be found wrong). `AbsMap` is a declarative wiring table
  (field to state bits, control, don't-care) so that completeness and coverage are statements about a table.
  `Refinement` holds everything a `refine` claim and its second-form `reset` share, so that "built from the same
  edges" (5.3) is true by construction: both claims are built from one value, and a different value gives
  different `iface` digests that the closure refuses.
* **Claims.** `Claim::refine(id, &r, inv_id, reset_id)`, one row; `Claim::reset_second_form_of(id, &r)`, one row,
  K = 1. The shell `Claim::reset_second_form(id, src)` (no refinement) stays `HW10`.
* **Ports are classified, not guessed.** Every output port of the netlist must be `observe_memory`, `observe` or
  `ignore_output` (`HW10` otherwise): the engine cannot know which pins are memory ports, and a port nobody
  mentioned would be silently unobserved. A claim that observes a memory port must declare at least one
  `data_input`, because the netlist-side rule of 5.6 (the cone of a memory port holds no data input of its
  own clock) cannot be checked without it. The spec's "address = PC xor rom" bad example therefore **splits in
  two**: the same-clock data input in the address cone is refused structurally (`HW10`, no solver), and a
  latched variant (`address = pc xor <state bit>`) is SAT at (d).
* **Obligations (5.6), one CNF.** K copies of the cut with fresh inputs per clock; the instruction length `c` is
  computed on the specification side from `done_1..done_K`; `Bad` is the OR of one term per compared conjunct:
  (a) completes within K; (b) every Boundary conjunct and every Inv conjunct at the end state; (b') for every
  `k < c`, not all Boundary conjuncts at `s_k` (absent for K = 1); (c) per abs field; (d) per observed port at
  every clock `1..c`. `step_A` is built once on the `done`-selected `ext` value, which is logically the per-k
  form of 6.1. `NOT Rst` and `Env` hold at every clock (HQ7).
* **Structural checks, all `HW10`.** K at least 1 (and `HW01` over `Limits::max_refine_k`); completeness (every
  state bit mapped, control or don't-care); coverage of A (every field mapped exactly once, widths equal, no
  unknown field); no D bit in the cone of abs (a bit that is both mapped and don't-care) and none in the cone
  of a Boundary or Inv conjunct (a D bit has no observable meaning, so a predicate over it has none either);
  causality of `done_k`
  and `ext` (clocks up to k) and of `obs_k` (clocks before k); `Init_A` reads no input; every cone of the claim
  reads only mapped state bits; Env and Rst read only inputs, Boundary and Inv read only state; the netlist-side
  memory-port rule; a Boundary conjunct name that could forge the `iface` field.
* **Boundary-only conjuncts** are listed one by one in the receipt (`bonly=name:digest+...`, sorted by name) and
  each has its own conjunct control. Boundary is a named list; Inv is a list (its names are the cited
  invariant's conjunct names, not part of the digest).
* **Controls (7.2).** The first-kill netlist mutation uses the plain catalogue order for `refine` and the
  reserving order plus the reset-network edit for the second form. Per-conjunct controls: (a), (b) per Boundary
  and Inv conjunct, (b'), (c) per abs field, (d) per observed port; the second form has one per Boundary conjunct,
  per Inv conjunct and `Init_A`. `conj-controls k/n` is, as for slice 2, a self-check of the builder and the
  replay, not independent evidence. A control is **the real loop with one conjunct flipped**, not that conjunct
  alone, so a conjunct the real obligation leaves out is left out of its control and the control is UNSAT (`HW06`).
  The first-kill candidates of `refine` are the catalogue of the cone of `Bad` (the flops' next-state logic and the
  observed ports), not of the whole netlist. A guard that no run reaches (the (b') control on a design in which every
  instruction takes one clock) is `HW06`: it is refused, never skipped.
* **Replay.** A SAT model is replayed on `CutAig::step64` and on `hnl_flat::Machine` for next states **and
  outputs** (outputs are needed for (d)), and the formulas are evaluated by the `Concrete` domain (the
  specification side shares no code with the AIG builder). A disagreement is an internal error, never a verdict.
* **Receipts.** New kinds `refine` and `reset-second-form` with the slice 2 trailer. `iface` for both is
  `K=<n>,boundary=<h>,bonly=<n>:<h>[+..],inv=<h>,abs=<h>,rst=<h>[,env=<h>],init=<h>,mach=<h>` and, for `refine`,
  `,ext=<h>,done=<h>[,obs=<h>],memory=<names>,optional=<names>,ignored=<names>,data=<names>,reset=<names>,mem=<m>`. `init` is the
  structural digest of `Init_A`; `mach` is the SHA-256 of the model source, the field names and widths and the
  digest of `step_A` at clock 1 (the same function in both forms); the name lists are sorted, joined with `+` and
  escaped like a claim id (`bonly` and the lists are in clear so that a reader, and the closure, need not take a
  label on trust). A refine row has `k <K>` and its label is `LABEL_REFINE_OBS` when a memory port is observed and
  `LABEL_REFINE_NO_OBS` otherwise; `Row::supports_isa_equivalence(required_memory, required_data, required_reset)` is true only for the first, only when
  all three lists are non-empty, every name in `required_memory` is in `memory=`, every name in `required_data` is in `data=` and `reset=` is exactly `required_reset`, only when the row has no `Env`, only when `Row::consistent` accepts the row (labels, kind, `K`, `mem` and
  the grammar tell one story), and never when the row's obligation folded to a constant. Slice 1 and 2
  rows are byte-identical (`tests/slice12_golden.rs` compares the text with the text printed by the commit that
  precedes slice 3).
* **Citation closure.** A `refine` row cites the rows of the `invariant` claim and the row of the second-form
  `reset` claim; both must be in the job list and emitted in the same run, with equal `inv`, `rst`, `env` parts,
  and the second-form row additionally equal `boundary`, `bonly`, `abs`, `init` and `mach`: a second form built from
  another machine with the same field layout is refused (`HW10`). A refine row cannot cite a first-form
  `reset`, and a `step-equiv` row cannot cite a second-form one. `rungs` audits the new kinds like the old.
* **Limits.** `max_refine_k` (8), `max_refine_ands` (2^21, ceiling 2^22), `max_obs_ports` (64), `max_cases` (256),
  `max_refine_ports` (4096) and `max_refine_solves` (4096), each with a ceiling validated as `HW01`; the unrolled
  graph is refused before it is solved, and the number of solves (witnesses, the proof, the first-kill candidates,
  one control per conjunct) is counted and refused before the first one.
* **Settled open points.** The second form of `reset` is no longer refused. The first form with a non-empty `D`
  stays refused with `HW10`: its justification is the `refine` claim, and a `refine` claim does not cite the first
  form here, so no citation cycle exists and no SCC rule is needed (14.1 left the rule open; it is still open for a
  design where the justification cycle is real). Inv must have at least one conjunct and so must Boundary.
* **Review of slice 3.** The soundness review found that the second form was not tied to the machine (a second
  form of another machine with the same layout closed): `init` and `mach` are now in both `iface`s and compared.
  The same review made the ports readable from the row (`supports_isa_equivalence` takes the memory ports a
  client needs), tied the refine labels, `K` and `mem` to the kind (`Row::consistent`), refused a D bit in a
  Boundary or Inv cone, made the per-conjunct control the real loop with one flip, shape-checked the concrete
  replay, and restricted the first-kill candidates. The security review: scans are hashed and bounded before
  they run, `AbsMap::field_range` is not collected before it is bounded, the HNLF and import errors are
  `echo`ed (a hostile port name reached a message through them). `Machine` methods return `Result<_, String>` (an
  `Err` is an internal error). `induct::run_clocks` now also compares **outputs** on the two engines, which also
  applies to the slice 2 replays (no receipt changed).
* **Security reviews of the memory-port rule (5.3, 5.6).** Round one: every input port of a memory-observing
  claim is classified (`Refinement::control_input`), and `supports_isa_equivalence(required_memory, required_data)`
  requires the named data inputs and refuses a row with an `Env`. Round two: the restriction refused as an `Env`
  could be stated as `Rst` (whose negation the refinement assumes), so a memory-observing claim, and its
  second-form reset claim, is `HW10` when the cone of `Rst` or `Env` holds a bit of a declared data input; and the
  predicate answers `false` for an empty `required_memory` or `required_data`. `Rst` and `Env` are the only
  input-reading predicates the obligations assume; `done`, `ext`, `obs`, `step_A`, `Init_A` are compared and the
  class predicates are witnesses, so they stay free to read the memory byte. The row grammar is unchanged: the
  `Rst` rule is enforced by the engine in `gen` and `check`. Round three: a *control* pin in `Rst` narrows the
  same way (`rst OR test`), so inputs have a third class, `Refinement::reset_input`; `Rst` of a memory-observing
  claim reads reset inputs only (`HW10`); the refine row lists them (`reset=`, a grammar change confined to refine
  rows, which are new in this slice: slice 1 and 2 receipts are byte-identical); and the predicate takes
  `required_reset` and requires the row's list to equal it. Left to the client: the function of the named reset
  pins (the polarity, for one pin).
* **Not done (pending).** The *realisable* flag of a SAT counterexample (5.6, ROM cut item 1: a counterexample
  whose addresses differ from the specification's could be supplied by a real ROM). The case split of 11.2: the classes of `Machine::cases` are witnessed non-vacuous
  (6.4 (ii), `HW07` for an empty class) but the miter is not split; the toy and the Ingot-4 designs fit the
  default budget. The `M-relax` and `M-spec` necessity controls as engine-run controls (the tests show the
  necessity of each toy `Inv` conjunct by dropping it from the claim). The cycle-simulator replay of 7.
* **Open questions.**
  1. Is an `Inv` with a single always-true conjunct a smell worth a finding? It is accepted (its `inv` digest says
     what it is).
  2. A collapsed refine row keeps the refine label and records the collapse only in `collapsed`; should the label
     carry it as the SAT label does?
  3. The Env citation is exact digest equality (as in slice 2); the case split will need "the cited Env is a
     conjunct of the citing Env" (14.4).
  4. Every output port must be classified; should an unclassified port be a finding or default to `ignore`? It is a
     finding (the conservative option).
  5. `mach` binds the source, the fields and `step_A` at clock 1; the refine row's own `ext`, `done` and `obs`
     digests bind the rest of the machine to that row only, and the second form has no `ext_k` for k > 1. A second
     form of a machine whose `ext_2` or `done_2` differs but whose source text is the same is not told apart by a
     digest; the source hash in `mach` is what separates them. Is a digest of every function at every clock worth
     the extra calls?
     Related: when `K > 1`, `mach` digests a second call of `step_A` (on `ext_1` alone), not the `step_A` call the
     obligation proves (on the selected `e`; the digest `RDigests.step`, which is not in the `iface`). A machine
     that answers the two calls differently, a lying one, could publish a `mach` that is not the proved step. The
     digests of the obligation's own build are compared between every build of the claim, so a machine that
     differs *between builds* is refused (`HW10`); one that is consistent but treats the two calls differently is
     not told apart. Binding `RDigests.step` as well would change the `iface` of every refine row.
  6. A constant-folded refine row (`collapsed constant-fold`) is not a basis for `gate.isa-equivalence`; a
     propagation-only collapse is. Should the label say so (it keeps the refine label here)?
  7. `bonly` lists Boundary conjuncts by the name the chip gave them; the names are not part of any digest but the
     list, so renaming a conjunct changes the row without changing the claim. Acceptable?

### 14.3 Implementation notes for the first chip client (`ingot4-proofs` 0.3.0)

The chip client (`code/programs/rust/ingot4-proofs`, #20800, #20801) differs from the sketch of
sections 8.4 and 12 in these ways:

* **Receipt path.** `code/programs/rust/ingot4-proofs/receipts/blocks.txt`, not `receipts/ingot4.hwproof`.
* **Command line.** `ingot4-proofs gen [--receipt <path>]` and `ingot4-proofs check [--receipt <path>]`. There is no `--chip`, no `--emit-drat` and no `cross-check` command yet; the differential tests live in the program's tests (`tests/differential.rs`). Exit 0 all gates passed, 1 a finding, 2 bad arguments or file trouble.
* **Claims and input bits.** Three combinational claims, each with a `/miter` row (rung `checked`) and an `/exhaustive` row (`domain: full`): `gate/ingot4/alu` (13 input bits: op 4, a 4, b 4, cy 1; 8192 cases), `gate/ingot4/decoder` (9 input bits: opcode byte 8, phase 1; 512 cases), and `gate/ingot4/jcn-condition` (7 input bits; 128 cases; not in the section 12 list). The sequential blocks are the next bullet; the top level is a later slice.
* **Sequential blocks (#20802).** `step-equiv` claims `gate/ingot4/pc-w8`, `gate/ingot4/pc-w12` and `gate/ingot4/acc-cy`; the clock is not a variable, `rst` is an ordinary input, and no `inv` or `reset` claim is cited (a step claim here holds for every state, reachable or not). The receipt sets `enum-bits 24`: the W = 8 counter (19 bits) and the accumulator (13 bits) are enumerated against a native form (`domain: full`, rung `exhaustive`); the W = 12 counter has 27 bits, so its claim has a single form and only the `/miter` row (a two-form claim above `enum_bits` is `HW10`, 14.2). The spec text is shaped differently from the netlist so the miter does not fold (`collapsed no`). Flops are in the order of their names as bytes (HNLF 8), so a counter's state is `0 1 10 11 2 ...` from W = 11; the specification applies this and a test checks it against the netlist's symbols.
* **Memory blocks (#20804).** `step-equiv` claims `gate/ingot4/stack-w8`, `gate/ingot4/stack-w12` (`return_stack_module`, 3 deep) and `gate/ingot4/regfile-16x4` (`regfile_module`, `REGFILE_CFG`): 37, 47 and 87 AIG input bits, all above `enum_bits`, so each is a single-form claim with a `/miter` row only (`checked`, `collapsed no`). The engine cannot enumerate part of a netlist, so an exhaustive row comes only from **model siblings** of the same generators, `gate/ingot4/model/stack-d3-w3` (17 bits) and `gate/ingot4/model/regfile-4x1` (15 bits), each with a separately written native form (`domain: full`, rung `exhaustive`); the specifications are generic in the width, so a sibling cross-checks the code the real-width miter relies on. **No composition may cite a model row as evidence for the W = 8/12 stack or the 16 x 4 file**: the siblings are other netlists, and they do not exercise the `0 1 10 11 2 ...` entry-bit order or the `R0 R10 .. R15 R1 ..` register order (those rest on the miter and the symbol-table test). Sources: PF46 6.4 ("push wins", "port 1 wins") and PF46d 7 (reset clears the stack entries and pointer, all 64 register bits) state these; but 6.4 is "as built", written from the crate, so for those facts the specifications are not an independent source. Only the pointer value 3 was in no PF46 text; its as-built behaviour (indexes like 2, a push writes slot 2 and wraps to 0, a pop goes to 2) is now recorded in PF46 6.4. Flops are `e{i}_q_{b}` then `sp_{b}` (stack) and `r{r}_q_{b}` (register file) in name-byte order, so the registers come `R0 R10 .. R15 R1 .. R9`. No `inv` or `reset` claim.
* **Deviation from the section 12 plan for the stack.** Section 12.2 plans `gate/ingot4/stack/step` under `Inv` (`ptr != 3`) with `gate/ingot4/inv/stack-ptr/{base,step}`. This slice instead proves the **all-states** step claim, with the netlist's pointer-3 convention pinned in the specification (at `p = 3` it follows the as-built behaviour now recorded in PF46 6.4), because the invariant engine slice is not here yet. The `Inv` form, and with it a weaker specification at `p = 3`, comes with that slice. **Update (slice 2, `ingot4-proofs`):** the `Inv` form is now there (`stack-w8-under-inv` and the other widths, citing `inv/stack-ptr-w8` and `stack-w8/reset`, section 12.3), as an addition; the all-states claim is kept.
* **The netlist under check** is each block's own module (`ingot4_alu`, `ingot4_decoder`, `ingot4_jcn_taken`, `ingot4_pc_w8`, `ingot4_pc_w12`, `ingot4_acc_cy`, `stack_d3_w8`, `stack_d3_w12`, `regfile_16x4_r1w2`, and, as model siblings only, `stack_d3_w3` and `regfile_4x1_r1w2`) made the top, so the receipt's `module` field names it.
* **Rungs.** A `full` enumeration with a native form ranks `exhaustive`; an enumeration restricted by an `Env` or `Inv` ranks `tested` (the engine's `rung_of`); this client has no restricted row.
* **Controls.** The first-kill control of every row was the first catalogue candidate; a sweep of the whole catalogue (514 ALU, 372 decoder, 24 JCN, 99 PC W = 8, 151 PC W = 12, 20 accumulator, 246 stack W = 8, 318 stack W = 12, 1052 register file, 156 `model/stack-d3-w3` and 109 `model/regfile-4x1` single-edit mutants) is part of the tests; every mutant is caught except one equivalent mutant per stack (the stuck-at-1 of `NOT sp0` in `at_last`, which only matters at the unreachable pointer value 3, where the increment is 0 anyway).
* **Specification provenance.** The decoder's control-line names and `alu_op` assignments are defined by PF46d section 4 and the header of `ingot4-netlist/src/decoder.rs`; PF46 section 4 has no control-line table. The test `tests/pf46_semantics.rs` re-derives the lines from instruction semantics.

### 14.6 Implementation notes for the evidence emitter (`ingot4-proofs` 0.6.0, #20808)

Section 8.8 sketched the emitter; this is what was built, and where it differs.

* **Where.** `src/evidence.rs` in `ingot4-proofs` translates the committed receipts into
  `evidence/hw-claims.json` (`gen-evidence`, and `check-evidence` which regenerates it from the
  receipts in memory and compares byte for byte). The reading side is
  `ca-assurance-report --check-hw-claims <file> --repo-root <root> --package-dir <pkg> --receipts <files>`
  (`src/hardware.rs`): it checks every row and prints
  the table. Both run in the program's `BUILD`, after `check` and `check-cpu`. The manifest records the
  SHA-256 of each receipt it was made from, so a receipt that changes without `gen-evidence` is red.
  It re-proves nothing: the receipts are what `check` and `check-cpu` establish.
* **One claim row per receipt row**, not per claim: 48 rows for the two Ingot-4 receipts (36 + 12). Each
  carries `method` (`enumerated`, `sat-drat`, `induction(k)`), `domain`, `rung`, `cites`, `assumptions`
  and the `exhaustive` or `proof` block of 8.8. The row's `evidence` is its own id.
* **The generator label is `checked`, never `proved` (resolves HQ2 at the manifest level).** 8.8 and 2.4
  had the emitter write `proof.label = "proved"` for the report grammar. The manifest does not: its label
  is `checked` (or `bounded(N)`), and the reader refuses the word `proved` in a rung, label, method or
  kind. The Python release gate (`release_gate.py`) still accepts only `proved`, `proved-to-isa`,
  `proved-to-gate-level` and `bounded(N)` as generator labels, so a gate that reads these rows needs the
  VER31 amendment HQ2 recommended (a `checked` label); nothing here edits the gate.
* **The row carries its rung, and two implementations must agree.** 8.8 said the emitter MUST NOT write
  the computed rung. The manifest does write one (the emitter computes it from the receipt, `evidence::rungs`,
  the same rule as `hw_proof::rungs`), and `hardware::check_hw_claims` recomputes it from the row's own
  method, domain, proof block and cited rows with separate code and refuses a manifest where the two
  differ, so an edited rung or method is detected. The gate's computed rung stays the authority for a
  release; this check is the hardware side's own.
* **The certificate is the CNF digest (HQ3, as chosen).** `proof.certificate` is `cnf:sha256:<hex>`, the
  digest of the obligation's CNF, which the receipt already commits. The DRAT-file digest of 8.8
  (`drat:sha256:`) depends on `cdcl-sat`; a committed file holding it would go red on every solver edit and
  could not be regenerated from receipts alone. That a DRAT proof of that CNF was accepted by `drat-check`
  is what `check` establishes on every build.
* **Assumptions are computed from the kind, not typed per row** (`evidence::assumptions`, section 9.3):
  every row `gate.model.is-netlist`, `gate.primitives.correct`; a SAT or induction row also the four
  `tcb.*` ids (`tcb.drat.checker-correct`, `tcb.bitblast.encoding-correct`, `tcb.hnl.from-netlist-correct`,
  `tcb.hw-proof.control-faithful`); a row of a module with state also `gate.sequential.ideal-dff`,
  `gate.single-clock-domain`, `gate.reset.async-controls-state-independent`; a `reset` or `refine` row also
  `gate.reset.single-clock`; a `refine` row also `gate.clocking.bounded-cycles-per-instruction`,
  `gate.isa-equivalence`, `gate.isa-model.matches-oracles`, `gate.isa-model.rust-not-warrant`,
  `gate.memory.abstraction`, `gate.rom.latency-zero`. A module is treated as combinational only if it is one
  of the three known ones; anything else is sequential (more assumptions, the safe direction).
  `gate.isa-equivalence` is listed on a `refine` row because 9.3 lists it; the `refine` row is also the
  evidence that would discharge it, so only the catalogue may say it is discharged.
* **Ids not in the catalogue are an unsigned proposal.** The nine ids of 9.2 are written to
  `code/assumptions/ingot4-ids.proposed.json` (see `PROPOSED-ingot4-hardware-ids.md` there): status
  `assumed` or `floor`, a proposed bucket each, never `discharged`. `--check-hw-claims` accepts an id that is
  in `catalogue-v1.json` or in that file, reports the latter as **open and unsigned** on every row that uses
  them, and refuses any other id. The signed files are unchanged. The per-id buckets are a proposal for the
  owner's signature.
* **Review amendments: the reader verifies the receipts, not only the manifest (#20808 review).** A
  manifest can be edited consistently (domain, method, case count and rung together), so
  `--check-hw-claims` now reads the receipt files too. `src/hardware_receipts.rs` is a second,
  independently written, strict and bounded receipt parser (it shares no code with the emitter). The
  reader reads each pinned receipt file (see "The receipt set is pinned" below; a plain file, size-capped,
  no symlink), checks its SHA-256,
  requires the manifest's rows to be the receipt rows in order, each exactly once and each naming its own
  file in `receipt`, and re-derives symbol, method, domain, kind, case count, CNF certificate,
  certificate kind, label and cites from the receipt line; any difference is a refusal. A manifest that
  lists no receipt is refused.
* **Kind fixes method; bmc is bounded.** `invariant-base` and `invariant-step` rows are `induction(k)`;
  `reset`, `reset-second-form`, `refine` and `bmc` rows are `sat-drat`; `block` and `step-equiv` rows are
  `enumerated` or `sat-drat`. `kind == bmc` if and only if the label is `bounded(N)`, so a bmc row cannot
  be labelled `checked` and no other row can hide a lower rung behind a bound. `N` and `k` are at least 1
  with no sign and no leading zero. The emitter refuses the same rows (and a kind outside the list).
* **Minimum assumptions.** A row must list a superset of the 9.3 groups for its kind, method and module
  (BASE; SAT for a non-enumeration; SEQUENTIAL unless the module is `ingot4_alu`, `ingot4_decoder` or
  `ingot4_jcn_taken`; RESET for a reset row; RESET and REFINE for a refine row). It may list more, never
  fewer.
* **Citation closure.** A `step-equiv` row cites each invariant base with its step (same id up to `/base`
  and `/step`) and exactly one `reset` row; a `refine` row the same with one `reset-second-form` row. Every
  cited row has the citing row's module and chip, and no other kind may be cited. The emitter's `rungs`
  enforces the same rule.
* **The receipt set is pinned by the caller, and the reader's result depends on `check` (second review
  round).** The reader re-runs no proof. What it establishes is: *the manifest says exactly what these
  receipt files say*. What makes a receipt file true is `check` (for `receipts/blocks.txt`) and `check-cpu`
  (for `receipts/cpu.txt`) regenerating it byte for byte, re-solving every SAT instance and re-checking
  every DRAT proof. The reader's guarantee therefore holds **only for receipt files that `check` and
  `check-cpu` regenerated in the same run, on the same checkout**, and for no other file.
  A reader that took the list of receipt files from the manifest did not have that property: a manifest
  could list `receipts/blocks-v2.txt`, a sibling file with one row edited to `domain full`, point its rows
  at it and state `exhaustive` where the real receipt says `tested`; or list only one receipt and drop the
  other's rows. Both passed, and `check` never looked at the sibling file. So:
  * `--receipts <file,file,...>` is **required** and names the receipt set, relative to `--package-dir`, in
    manifest order. The names are plain relative names (no `.`, `..` or empty component), each once. The
    reader opens these files and no others.
  * The manifest's `receipts` list MUST equal the pinned list exactly: same names, same order, same count.
  * The manifest's rows MUST be every row of every pinned receipt, in order, each once.
  * **What a release gate MUST run**, in this order, in the chip client's directory, in one run on one
    checkout (the client's `BUILD` is exactly this):
    1. `ingot4-proofs check` (no `--receipt` override): `receipts/blocks.txt` is what a proof run writes.
    2. `ingot4-proofs check-cpu` (no override): `receipts/cpu.txt` likewise.
    3. `ingot4-proofs check-evidence`: `evidence/hw-claims.json` is the translation of those two files.
    4. `ca-assurance-report --check-hw-claims evidence/hw-claims.json --repo-root <repository root>
       --package-dir . --receipts receipts/blocks.txt,receipts/cpu.txt`.

    A gate that runs step 4 alone, or with a `--receipts` list other than the files steps 1 and 2
    verified, has shown nothing about the hardware. An edit made consistently to a pinned receipt and to
    the manifest passes steps 3 and 4 by design and is red at step 1 or 2.
* **One trust root, explicit and strictly above the package.** `--repo-root <dir>` is **required** and is
  the only place the catalogue, the evidence-kinds and non-claims files and the unsigned proposal are read
  from; `--package-dir <dir>` is **required** and is where the receipt names resolve. Nothing is
  discovered: an earlier draft fell back to the working directory (its nearest ancestor holding a
  catalogue, or `.`), so a package that shipped its own `code/assumptions` was its own trust root when the
  reader ran from inside it, and its proposed ids could be presented as signed. The root MUST be a strict
  ancestor of the package (root equal to package is refused), the manifest MUST lie inside the package,
  and a `code/assumptions` directory (or a catalogue or proposal) in the package itself, or anywhere
  between the manifest and the root, is refused.
  The manifest, receipts, catalogue, evidence-kinds, non-claims and proposal must be regular files: a
  symlink, reparse point or special file is refused. The reader checks descendant directories
  below the pinned package and repository roots, opens the leaf without following links on Unix
  and Windows, verifies the handle type and parses the bounded bytes read from it. The caller
  must run the gate against a trusted checkout whose directory entries are stable throughout all
  four steps. On Unix the leaf is opened without blocking on a FIFO. The catalogue
  is not pinned by digest here (a pin would go red on every signed edit; the signed file is the owner's).
  `BUILD` and `BUILD_windows` pass all three flags.
* **One spelling of a number, in both readers.** A number in a receipt (`cases`, `k`, `bounded`) is ASCII
  digits with no sign and no leading zero (`0` itself excepted) in the emitter's parser and in the
  reader's; `+5`, `007` and `01` are refused by both, and a `k` or `bounded` past 32 bits is refused rather
  than read as absent. Two parsers that must agree must first agree on which texts are receipts.
* **Ceiling.** No row is above `checked`, and a SAT or induction row must list the two open `tcb.*` ids of
  the encoder and the checker or it is refused. Of the 48 rows, 8 are enumerations (seven `exhaustive`, one restricted and `tested`) and 40 are
  `checked` (30 `sat-drat`, 10 `induction(1)`).

### 14.7 The refine driver over a `TransitionSystem` (VER04y 7.2, slice 6a; #21626, #21621)

**Slice-6a amendment (implemented in `hw-proof`, #21621).** The trait and its readings are in
the last list of this section. The rest is the plan of #21626, kept as it was written.

Recorded here because 14.5 describes the slice-3 driver as netlist-bound. VER04y 7.2 generalises it, and
what 14.5 lists as requirements of the driver become properties of the **netlist system**:

* **`Rst`.** The claim-declared reset predicate over input bits (5.3) is required by `NetlistSystem`; a
  system with no reset pin (a Warrant machine) has `init` instead (5.6, generalised driver).
* **`Inv` and `Boundary` minima.** The rule that a `refine` claim names at least one `Boundary` and one
  `Inv` conjunct belongs to the netlist system. A Warrant machine may have no invariant (the claim then
  records `inv=none`), and its `Boundary` conjuncts are those of its own model.
* **The second-form citation.** The `refine` row's citation of a second-form `reset` claim (5.3, 14.5)
  is a property of the netlist system. A Warrant system cites its `init` row instead.
* **Controls and replay.** The netlist mutations (`mutate::apply`, the reset-network edit) and the flat
  replay on `CutAig::step64` and `hnl_flat::Machine` come from the system's control provider and optional
  replay engine; a Warrant system supplies per-conjunct controls plus the `Sabotaged<B>` mutants of
  VER04w 13.3 and replays through the evaluator.
* **Acceptance.** Every committed Ingot-4 receipt (`ingot4-proofs/receipts/cpu.txt`, `blocks.txt`) is
  **byte-identical** after the generalisation; the digests, `iface` lines and labels of 8.2 and 8.6 are
  unchanged for the netlist system. There is no second Bad-builder and no fake netlist.

**As built (slice 6a).** `hw_proof::system::TransitionSystem` has `transition()` (the `Transition`
graph: `i`, `s`, `d`, `o`, ports, optional `I.init`), `identity()`, `rules()`
(`SystemRules::requires_reset`), `controls(&ControlScope)` and an optional `replay()` (`Replay`:
`run`, `init`). `NetlistSystem` is the existing path; `prove_system` is the public entry point.
Readings taken where VER04y 7 is silent, all the conservative choice:

* A reset-free system has rows `<id>/init` and `<id>/refine`; the refine row cites the init row.
  A netlist keeps its single row. `RowKind::Init` prints `init`.
* A reset-free claim with `Inv` conjuncts is refused (`HW10`): the `inv/base` and `inv/step` rows
  are still netlist-bound (`induct`), and an `Inv` premise nobody proved must not be assumed.
* `A.init` is one conjunct; (e) is unguarded and read at the premise state; the `init` row's
  conjuncts are each `Boundary` conjunct, `A.init` and `A.inv`.
* The per-clock non-vacuity witness (VER04y 7.4 (2)) is on for reset-free systems only; the netlist
  keeps its 6.4 behaviour, so a bound larger than needed is still accepted there.
* On the `init` row the sabotage may edit `I.init`, so "the original also fails at the control's
  model" is checked as "`I.init` holds there and the obligation is violated".
* Review round 1 (also slice 6a): a reset-free claim may not mark an output `ignore_output` ((d) is
  mandatory for every output, VER04y 6.1) and may not state an `Env` (its premises are `Boundary` and
  `Inv` only); both are refused (`HW10`) as `Rst` and `Inv` are. `Boundary` may be empty for such a
  system: the claim is then stronger (every state is a boundary), so this is safe. Port names must be
  unique across a transition's inputs and outputs (`HW10`), as HNLF already requires of a netlist, and each
  output port must be its slice of the output edges. A system `refine` row read alone ranks `Tested`
  (it rests on its `init` row); with the citation resolved it is `Checked`. The audit binds a refine row
  to the init row it cites: an equal `abs` row field, and equal `boundary`, `bonly`, `inv`, `abs`, `init`,
  `mach` and `ainv` parts of the `iface` field. A system refine row that states an `env` (row field or
  iface part) or a non-empty `ignored=` list is inconsistent (the row-level mirror of the two refusals above), and
  `iinit=` is required on an `init` row and refused on every other row.
  The `iface` gains `ainv=<h>` only when the machine has an `A.inv`, and `iinit=<h>` on an `init` row
  (the digest of `I.init`); no committed Ingot-4 claim has an `A.inv`, so every committed row is
  byte-identical. A replay engine's answer is shape-checked (an internal error, never a panic).
* Review round 3: the `netlist` and `module-sha` fields of an `init` row and of a system `refine` row accept
  `warrant:<hex64>` ids only (an `hnlf-sha256:` id is refused, and `prove_over` refuses a reset-free
  system whose identity is one): a netlist always has a reset pin, so no netlist system emits these rows, and a
  forged one must not pass for it. `LABEL_REFINE_SYSTEM` is allowed on a system refine row only and
  `LABEL_INIT_SYSTEM` on an init row only; every other kind refuses both.
* **Deferred to 6b:** the kind tables of `ca-assurance-report` (`src/hardware.rs`,
  `src/hardware_receipts.rs`) and `ingot4-proofs/src/evidence.rs` do not yet know the `init` kind; a
  receipt with an `init` row is not yet readable by them.
* The VER04y 7.1 `iface` line and the Warrant labels of 7.5 belong to slice 6b; this slice adds only
  the labels `LABEL_REFINE_SYSTEM` and `LABEL_INIT_SYSTEM`, and `warrant:<hex64>` system ids.

### 14.8 The flattener output check (slice A4, #22227)

`tcb.hnl.from-netlist-correct` stays assumed. Slice A4 adds evidence at rung **tested** and one external vote.

- **`hnl-flat-check`** (new crate) elaborates the hierarchical HNL a second time and compares the result
  with a given `FlatNetlist`, refusing with a precise reason: source defect, top name, ports, missing or
  extra cell or flip-flop, wrong kind at an id, crossed net, swapped pins, wrong output bit, symbol
  mismatch, malformed primitive. It is a separate crate so that `hw-proof` stays free of
  `gate-netlist-format`. Ports are compared as `(name, width)` lists, never as text.
  Sabotage controls (dropped cell, extra cell, swapped binding, renamed path, crossed net) each have a
  test, on both the flat side and the source side, plus single-id sweeps over every cell pin, flip-flop
  `D`/`CLK`/`R`/`S` and output.
- **What is independent, and what is shared.** Not shared: any *code* of `flatten` or `from_netlist`
  (a test scans the sources for their names). The checker builds the instance tree first, derives every
  name from the instance path against a set of taken names, and resolves each pin's wire by climbing up
  through the ports its parents connected, where `flatten` pushes scopes down one walk with a counter
  allocator. `tests/random.rs` holds the two against each other on 400 seeded random hierarchies (up to five module levels, instance depth four,
  modules instantiated several times, name clashes that need `_1`, `_2` suffixes, reversed
  bus bits, unconnected outputs, pass-throughs). Shared: the *text of the specification* (a misreading of
  it would be made twice), the data models, and `CellKind::from_name` / `FlopKind::from_name`, whose
  correctness falls under `gate.primitives.correct`. The checker is not a validity oracle for the source:
  the clock and reset rules of HNLF 5.1 step 8 are not checked on it, but `check` ends with
  `FlatNetlist::validate`, so an `Ok` is a valid flattening (a source that breaks the rules can only
  match a flat file that `validate` refuses).
- **`ingot4-proofs check-flatten`** runs it on every flattened netlist the receipts cite. Those netlists
  are built in memory (no HNLF file is committed), so the verb rebuilds the hierarchical source of each,
  checks it, and binds the `netlist hnlf-sha256:` citations of every file in its `receipts/` (claim and
  mutation lines, including the frame claims, the mutation audit and the boundary rows of section 14.9, which
  carry no `module-sha`) to the checked identities. 13
  netlists are checked and 160 citations bound, with 8 more on the derived netlists below. **How much hierarchy that exercises:** only the two CPU tops
  have any (one level deep, 670 and 718 primitives below a module instance); the eleven blocks are written
  flat, so for them the flattener has nothing to rename or bind. The report prints the count per netlist.
  The two `*_dbg_cut` netlists come from `cpu_dbg::dbg_cut`, not from `flatten()`: each is recomputed as
  `dbg_cut` of the checked top and accepted as one exact `(identity, module)` pair (a receipt that cites
  any other identity under a `*_dbg_cut` name is refused); `dbg_cut` itself is not covered.
- **`hnl-flat-votes`** (new program, pattern of `hnl-verilog-votes`) writes the hierarchical HNL as
  hierarchical Verilog and the flat netlist through `hnl-verilog`, and has Yosys flatten the first and
  compare (`equiv_make`, `equiv_simple`, `equiv_induct`) with flip-flops paired by flat name. Result:
  Yosys reports equivalent on 15 of 15 designs and rejects 72 of 72 mutants (six classes, two on
  flip-flops). Records are committed; CI checks their binding fields (identity, hashes of the Verilog
  and scripts including every mutant's) without Yosys. The vote is external and raises no rung.
  *Independent:* the hierarchical writer and Yosys's own flattening. *Not independent:* the plan takes the
  flip-flop order and paths from `hnl-flat-check`'s elaboration. *Not covered by the vote:* symbol names
  (only `hnl-flat-check` compares them).
- **Ties between the two.** The vote's netlists are built by the vote's own constructors. A test in each
  of `ingot4-proofs` and `hnl-flat-votes` reads the other's committed files (records, receipts), so that
  neither side can drift alone; the build tool cannot declare such a cross-package input.
- **What this does not do.** The checker and the flattener read the same specification, so agreement is
  a differential test, not a discharge of either. Per-netlist: it says nothing about a netlist it was
  not run on.

### 14.9 The physical boundary: structural clock and reset claims (A5, #22228)

`gate.single-clock-domain` and `gate.reset.async-controls-state-independent` (section 9.2) were *declared*. They are now
**checked per netlist**: `hw_proof::boundary` (`check_single_clock`, `check_async_controls`, `check_boundary`) decides them on
the flat netlist, with no chip names in it (the chip supplies the port names of its clock and reset). The 9.2 plan said
"a structural check in `hnl-aig`"; it lives in `hw-proof` instead, so that it is an independent second check of the HNLF
validator and `hnl-aig`'s import (which already refuse a second clock, the clock as data and a state-dependent control) and so that a
chip inherits it without a new crate.

* **Single clock.** Every flop's `CLK` pin is the one-bit input port named as the clock, and nothing else reads that net. A gated
  clock, a second clock input, a flop-driven (ripple) clock, a constant clock and the clock used as data are each refused with a
  typed reason. Rising edge only is a property of HNLF, which has no other flop.
* **Asynchronous controls.** Every `R` and `S` pin is the named reset input itself, a constant, or a chain of single-input `BUF`/`NOT`
  cells that ends at one of those (the polarity of the chain is tracked inside the walk and not reported). Any cell with two or more
  inputs on the path is refused, even when every input is the reset: `AND(rst, NOT rst)` is a function of the reset alone and still a
  glitch generator, so it is not a reset (`AsyncNotAChain`). A flop in the cone (`AsyncFromFlop`) and any other input
  (`AsyncFromOtherInput`) are refused with their own reasons. This is *stricter* than HNLF validation and `hnl-aig`, which accept a
  control that depends on any non-clock input: a data input that can pulse a reset is a glitch hazard the cut model does not see.
  `check_boundary` also refuses one port named as both clock and reset (`ClockIsReset`), and refuses a flop whose `R`/`S` pins do not
  match its kind, or a cell with the wrong number of inputs, as `Malformed`.
* **Evidence.** `ingot4-proofs` runs the check on the fifteen netlists its two receipts cite (eleven blocks, two CPUs, two
  state-cut CPUs) and writes `receipts/boundary.txt` (`gen-boundary`; `check-boundary` regenerates it byte for byte and requires
  the checked set of `hnlf-sha256` ids to equal the cited set). `check-flatten` (section 14.8) reads this
  receipt too, so its rows are bound to checked flattenings like every other citation. Rows are `method structural`, rung `checked`, one per netlist and
  claim, each with `label assumes-the-boundary-checker`. Vacuity is per claim: the clock row is vacuous iff the netlist has no flop
  (the two state-cut CPUs and the three combinational blocks), the async row iff it has no `R` or `S` pin (a netlist of plain `DFF`s
  is vacuous there only). Measured by reading the netlist cells directly: every flop of every real netlist is a `DFF_R` whose `R` pin
  is the `rst` input id itself (113 flops in `cpu-w8`, 129 in `cpu-w12`), so the real receipts do not exercise the `BUF`/`NOT` chain
  case.
* **What the rung word means here.** `checked` on a boundary row is used in a *structural* sense, not the sense of section 2.4:
  a total, deterministic decision by our own (uncertified) structural checker; no certificate and no independent checker; trust rests on `hw_proof::boundary` and its sabotage tests. The residual trust is the new assumption `tcb.hw-proof.boundary-check-correct`
  (`code/assumptions/ingot4-ids.proposed.json`), discharged later by an independent second implementation or a Yosys/ABC vote on
  the same two structural claims. It is the same kind of statement as the proof rows' "assumes the encoder and the checker".
* **What it is not.** It is not a row of `evidence/hw-claims.json`: the reader's kind and minimum-assumption tables are closed, so the
  manifest still lists both ids among each sequential row's open assumptions, and `ca-assurance-report` is unchanged. Teaching the
  reader a `structural` kind that discharges them is follow-up work. The rung is about the *netlist value*; the clock tree, skew,
  reset timing and the wrapper's reset synchroniser (hand-written Verilog, tested only) are the physical boundary and stay declared.
* **`gate.rom.latency-zero`** stays a declared floor. The demo-board condition is written into its record
  (`code/assumptions/ingot4-ids.proposed.json`): the board presents the byte for the address, then drives `clk`, holds the byte over the
  edge and answers every address. It is documented, not enforced; it closes when board firmware enforces it.
* **Timing.** No static-timing or slew evidence is committed. A Tiny Tapeout GDS run of `tt_um_ingot4` (sky130A, OpenLane 2, OpenROAD) reported
  no setup and no hold violation, but a `Max Slew violations` warning in the ss and tt corners (see `ingot4-proofs/README.md`);
  that belongs to the wrapper slice, not to this section.

### 14.10 Amendment: derived reset domains (#23051, 2026-12-26)

Owner decision: option 2 of #23051. Section 3.9 is the rule; sections 3.1, 3.5, 5.3, 5.6, 8.8, 9.2, 9.3, 13
and HQ6 and HQ8 point at it. An independent soundness review passed it with fixes, which are applied; its
four open questions are decided in 3.9.7. **Nothing is implemented.** The slices, each a small Rust PR:

| Slice | Content | Acceptance | Depends on |
|---|---|---|---|
| DR1a | `hnl-flat`: HNLF 1.4 and 1.5 amendment (spec first), the shape predicate, reader and validator; refusal by default, explicit option. Owns updating ING05 B9's record of the refusal: its test, the `reset-sync` contract's "Use" section, the module docs and the ING05 "Composition limit" note | refused without the option; with it the 3.9.2 shape is accepted and every other state-driven `R`/`S` is still refused; hostile-input tests | ING05 B9 (#21584), which lands first |
| DR1b | `hnl-flat`: simulator and `from_netlist` (same option), two-pass `q_eff` | the 3.9.3 table is a test | DR1a |
| DR2 | `hardware-vm` (engine E1, section 4): the same staged evaluation, same option | E1 agrees with the `hnl-flat` simulator on the 3.9.3 table and random runs with `load_state`, including an assert between edges (`tested`; both are built from 3.9.3, so this shows consistency only) | DR1b |
| DR3 | `hnl-aig`: import with a designation; default import unchanged | without a designation the netlist is `HW01`; with it, differential test of section 4.1 and `exhaustive` comparison with E1 for `n = 2, 3`; the model mutants below are caught | DR1b, DR2 |
| DR4 | `hw-proof`: `check_derived_reset` in `boundary` (independent of DR1a's predicate); designation check; the `derived-reset` row in `boundary.txt`, its citation by every row, and the `check-boundary` failure of 3.9.1; `bmc(N)` with `N <= n` refused; the witnesses and the `refused-by-shape` field of 3.9.5; the unsigned id proposals of 9.2 (new ids added; `recovery-removal-met` and `cdc.async-input-synchronised` text updated; the other two old ids untouched; signed catalogue files byte-identical) | every control below refused with its own reason; every positive passes | DR3 |
| DR5 | `ca-assurance-report` **reader, before any writer**: `hardware.rs` keeps a closed minimum-assumption table that names the old ids, so it must accept "the old id, or the new id with a `derived-reset` row"; require the new ids of 9.3 and that row on a derived netlist; accept the `reset-release` kind and its closure rule; unknown kinds stay refused. How the reader reads the `derived-reset` row is written here first | a new id without the row, a second-form row cited by a `refine` of a derived netlist, and an unknown kind are each refused; existing manifests render unchanged | DR4 |
| DR6 | chip-level example: `reset-sync` composed with a register, cited through `bricks.lock`; the **event-driven comparison** below | `reset`, `step-equiv` and a release-timing `bmc(N)`, `N > n`, are `checked` (small instance also `exhaustive`); sabotage rejected, release one clock early included; receipts regenerate byte for byte; rows list the ids of 9.3 | DR4, DR5 |
| DR7 | `hw-proof`: the release obligation of 3.9.5, row kind `reset-release` (needed before any Ingot-4M or 8M `refine`) | `checked` on a small machine; mutants "released one clock early", "one stage stuck", "core flop without reset" and "a write strobe during a held clock" rejected; a claimed `n` other than `stages` refused; closure refuses a `refine` without it, or with a second-form row instead | DR4, DR5 |

**The event-driven comparison (DR6, `tested`).** E1 and the `hnl-flat` simulator implement one paragraph, so
their agreement does not show that the staging is what an asynchronous reset does. The example netlist
therefore goes through `hnl-verilog` and the `hnl-verilog-votes` path: the emitted Verilog, whose flip-flops
are event-driven `always` blocks, is run in Icarus and compared with `hnl_flat::Machine`, with asserts
between clock edges and every power-up state of the chain. `hnl-verilog`'s `strict_async` refuses a
state-driven `R` today and needs the same explicit option (spec first); a design it refuses is recorded
`omitted` and would not count. The run is local and its record is committed, as for the existing votes.

The sabotage controls of DR4, each of which MUST be refused:

1. an `R` pin driven by an arbitrary flip-flop (also an intermediate or the last stage's `Q`);
2. an `R` pin driven by a function of the derived reset (`NOT delta`, two `NOT`s, `AND(delta, x)`,
   `OR(delta, rst_in)`, `AND(delta, NOT delta)`), an `S` pin driven by `delta`, or `delta` on a `CLK` pin;
3. a designation whose `module-sha` is not the instance's: an impostor with the same module name and
   ports (#23056), and the digest of another parameter set; and `bricks.lock` edited to carry the
   impostor's digest, which MUST fail against the brick's receipt;
4. a synchroniser on a second clock (`gate.single-clock-domain`), a second synchroniser driving reset
   pins, and a synchroniser whose `rst_in` is another derived reset;
5. a broken shape under a truthful locator: assert missing the first, a middle or the last flop; `rho`
   through a multi-input cell, from a second input, or with a different polarity on some stage; a chain
   flop of the wrong kind (`DFF`, `DFF_S`, `DFF_RS`); chain fed with 0, data or a `BUF` of 1; the output
   tapped one stage early; an intermediate `Q` read elsewhere; the last `Q` read twice, read as data or on
   an output port; `rst_in` or a stage `Q` on an output port;
6. a core flip-flop on the raw `rst_in`, or `rst_in` read as data;
7. a designation whose `stages` differs from the chain found; chains with `n = 1` and `n = 9`;
8. a locator that names flip-flops that are not the chain;
9. the netlist imported with no designation.

Positives that MUST pass: both polarities (`rst`, `rst_n`), `n = 2` and `n = 8`, and a core `R` behind a
`BUF` chain.

Model mutants that the DR3 differential MUST catch: `delta` computed from the stale `Q` (no OR with
`rst_in`); the core sampling with the value of `delta` after the edge; stratum 2 reading a stale
stratum-1 `Q`.

---

## 15. Amendments to other specifications

Proposals; made by the PRs that implement the corresponding slices. The review amendments to *this* document are listed in section 14.1.

* **`hnl-flat-format.md` sections 1.4 and 1.5, `gate-netlist-format`, `hardware-vm.md` (#23051):** the
  state-independence rule gains the one exception of section 3.9, and `q_eff` is evaluated in two strata
  (DR1a, DR1b, DR2), only under an explicit option. `hnl-verilog.md` section 2.2 (`strict_async`) gains
  the same option (DR6).
* **ING05 (#23051):** section 5.2 items 4 and 8 (made with this amendment); the B9 as-built note
  "Composition limit" and the `reset-sync` contract's "Use" section (DR1a, after B9 lands). Ingot-4M
  (#21614) and Ingot-8M (#22967) can then take `rst_in` as a pin of the checked netlist, with the release
  structurally checked instead of assumed in a hand-written wrapper.
* **VER13 section 3.7 / 4.4:** the proposed ids of section 9.2, and a pointer that
  `gate.clocking.one-instruction-per-cycle` is the `K = 1` case of `gate.clocking.bounded-cycles-per-instruction`.
* **VER31 section 4:** nothing required now. **Follow-up recommended (HQ2):** amend VER31 and `ca-assurance-report` with a generator label `checked` for SAT-DRAT results, so that no hardware row carries the word `proved`.
* **`gate-netlist-format`:** `flatten()` and rules R8, R9, R10, R13 are #21016; a note that a flip-flop's
  asynchronous controls MUST be state-independent for the cut model (this document's section 3.5) is an
  addition to its "Sequential cell semantics".
* **`hnl-flat-format.md` (HNLF, #21039):** the bound artefact. Its section 1.5 semantics are this
  document's section 3.5, and its section 8 lists the amendments made here to match it.
* **`hardware-vm`:** the Rust simulator exposes `load_state` (section 4.1).
* **PF46 sections 10 and 11:** point at this document for the proof plan; the netlist builders may keep
  the Python names.

---

## 16. Relationship to other specifications

| Document | Relationship |
|---|---|
| [VER00](VER00-verified-shipping-program.md) section 7.6.1 | The program statement this fulfils. |
| [VER09](VER09-cdcl-sat.md), [VER10](VER10-bit-blasting.md), [VER11](VER11-drat-proofs.md) | The solver, AIG and DRAT checker used. |
| [VER13](VER13-assumption-catalogue.md) sections 3.7, 4.4 | R3 rung, miter shape, `gate.*` ids, evidence ids (generalised here). |
| [VER29](VER29-layer-contract-linking.md) sections 6.1, 13, 14 | Strength ranks, slicing, the ten composition conditions and VQ4. |
| [VER31](VER31-tiered-release-standard.md) section 4 | The claim ladder and the `domain: full` rule. |
| [VER01](VER01-assurance-report.md) | The claim-row shape. |
| [VOS31](VOS31-host-model-sat.md) | The pipeline copied: controls, committed-field rule, `gen`/`check`, labels, findings. |
| [PF46](PF46-nibble-4-cpu.md) | The chip of the worked example. |
| [gate-netlist-format](gate-netlist-format.md), [hardware-vm](hardware-vm.md) | The input format and the cycle simulator whose semantics section 3.5 fixes. |
