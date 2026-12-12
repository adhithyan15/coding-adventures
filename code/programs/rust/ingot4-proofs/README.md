# ingot4-proofs

The first chip client of the hardware-proof engine (`code/packages/rust/hw-proof`, spec
`code/specs/VER18-hardware-proofs.md`). It asks one question of three Ingot-4 blocks, the 4-bit
**ALU**, the **instruction decoder** and the **JCN condition**:

> Does this netlist compute exactly what PF46 says, for every possible input?

and writes the answer down as a committed, regenerable **receipt**
(`receipts/blocks.txt`). Issues #20800 (exhaustive ALU and decoder) and #20801 (ALU SAT miter with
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
```

Only solver-independent facts are committed (digests of the netlist, the specification text and
the CNF, counts, verdict, control kind). Conflicts, checker work and the certificate id are
checked and printed at every run but not committed, so editing the solver does not turn the
receipt red.

## Honest status words

The strongest words a row can carry are `checked` (a SAT miter whose DRAT certificate our own
`drat-check` accepted) and `exhaustive` (every input of the full domain). The labels say what
they assume: the Tseitin encoder, the checker, and that the specification is a faithful reading
of PF46. Nothing here claims more, and a test scans the labels, messages, sources and this
README for the words the engine forbids (VER18 8.6).

What is **not** covered: the sequential blocks (accumulator, registers, program counter, return
stack) and the fetch/top level are for later slices; the specifications are this program's
reading of PF46, written independently of the netlist but by the same author as the claims;
the oracle disagreements (PF46 makes the opcodes `0x02..0x0F`, `0xFE`, `0xFF`, `SRC` and `ISZ`
one-byte no-ops, unlike `intel4004-gatelevel`) are decided by PF46.

## Usage

```bash
cargo run --release -- gen                       # run every claim, write receipts/blocks.txt
cargo run --release -- check                     # run every claim again, compare byte for byte
cargo run --release -- check --receipt <path>    # another receipt file
```

Exit 0: every gate passed (and the receipt is current). Exit 1: a finding (`HW03` counterexample,
`HW09` stale receipt, ...). Exit 2: bad arguments or file trouble. `check` never trusts the file:
it regenerates the receipt (rebuild the AIG, re-solve, re-check the DRAT, re-run the controls)
and compares text; a tampered, truncated, padded, non-UTF-8 or oversized receipt is refused, not
parsed.

Measured on the committed receipt, release build, one core: `check` takes about 0.03 s and
13 MB of resident memory (the three miters are 386, 263 and 14 AND nodes; the largest CNF has 397
variables and 1153 clauses).

## Tests

* `tests/engine.rs`: the committed receipt is current and has the rows above; **every** single-gate
  edit of each block (the whole catalogue: 514 ALU, 372 decoder, 24 JCN candidates, no cap) must be caught, none equivalent, judged against an exhaustive evaluation and each counterexample is
  replayed independently; a specification with one op's carry inverted (every op, 1 to 12) is
  caught by SAT and by enumeration, which agree on the failing pattern and on exactly 512 failing
  patterns; the same for a decoder with `halt` inverted; a wrong native form is `HW08`.
* `tests/differential.rs`: the ALU native form against `intel4004-gatelevel` (the whole CPU as the
  oracle, one instruction per ALU op) on all 8192 inputs; the decoder's `next_phase` against the
  oracle's instruction length. The oracle exposes no ALU function and its decoder flags are not
  the Ingot-4 control lines (PF46 wins by design), so the decoder is not compared line by line.
* `tests/hostile.rs`: tampered bytes, edited verdicts, truncated, extended, CRLF, non-UTF-8,
  huge-line and control-character receipts (all `HW09`, one short printable line); the file layer
  (`..`, symlink, directory, oversize, missing, unwritable); the command line.
* `tests/pf46_semantics.rs`: the decoder lines re-derived from instruction semantics (see above).
* `tests/specs.rs`: hand-written rows of PF46 against the models. `tests/words.rs`: forbidden
  words.

```bash
cargo test --locked --release     # about 3 s of tests, plus the 4004 oracle sweep
cargo clippy --locked --all-targets -- -D warnings
cargo run --locked --release -- check
```
