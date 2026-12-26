# ingot4-warrant

The Ingot-4 instruction set written as a Warrant `machine` (VER04y, `profile machine`), and held against the
Rust model [`ingot4-isa`](../../../packages/rust/ingot4-isa/README.md) by a SAT miter. Slice 1 of
[#22229](https://github.com/adhithyan15/coding-adventures/issues/22229).

## Where it fits

```text
   PF46 (the text)
      |  review
      +--> ingot4-isa (Rust model) <---- lock-step ----> two 4004 oracles           tested
      |         ^        ^
      |         |        +-------------- refine ---------------- Ingot-4 netlist   checked (ingot4-proofs)
      |         |
      |       miter, this program                                                  checked
      |         |
      +--> warrant/ingot4-isa.warrant (Warrant machine)
```

The netlist refinement still names the Rust model, so the assumption `gate.isa-model.rust-not-warrant` is **not**
discharged. What changes is that the Warrant text and the Rust model are now known to be the same step function.

## Running it

```sh
cargo run --release -- check   # solve every row, check every certificate, compare receipts/isa-equiv.txt
cargo run --release -- gen     # the same, and write the receipt
```

The binary takes no file argument: it reads and writes only `receipts/isa-equiv.txt` of the program it was built
from.

About one second. A `check` fails on any changed byte: the receipt holds the SHA-256 of the `.warrant` text and,
per row, the SHA-256 of the CNF and DRAT together.

## The claim

> For every state (`pc acc cy r0..r15 stack0..2 sp halted`, 120 bits), every `byte0`, `byte1` and `TEST`
> (17 bits), the next state, `consumed`, `clocks`, `done_1` and the clock-2 ROM address of the Warrant models
> equal those of `ingot4_isa::Isa` at `W = 12`.

`sp = 3` is included: the premise does not assume the invariant.

| Row | Premise | Rung |
|---|---|---|
| `step/ALL` | none; this is the claim | checked |
| `step/NOP HLT JCN FIM JUN JMS ADD SUB LD XCH BBL LDM CLB CLC IAC CMC CMA RAL RAR TCC TCS` | running, `byte0` of that mnemonic | checked |
| `step/UNDEFINED` | running, `byte0` undefined | checked |
| `step/HALTED` | halted | checked |

`checked` means UNSAT with a DRAT certificate accepted by `drat-check` and an LRAT certificate accepted by
`lrat-check`. Each premise is also shown satisfiable, so no row passes by being empty.

## What is read how

`warrant-bitblast` lowers only `Bool` and `Bits<N>` (records are VER04y slice 5, not built). So:

* every rule is a scalar model, lowered by `warrant-bitblast`;
* `isa_step` takes the records apart and puts the next state together. It may contain only `s.field`, `e.field`,
  model calls, `bits<N>(k)` and the `IsaState(...)` constructor. `src/wiring.rs` reads exactly that and refuses
  anything else.

That reader is new trusted code. The independent witness is the Warrant evaluator, which runs the same
`isa_step` on real records: every SAT model is replayed through it, and `tests/lockstep.rs` compares it with the
Rust model on 1,280 cases without the reader or the bit-blaster (tested).

## Controls

A miter that cannot fail shows nothing. Six wrong documents must each be SAT and replay; a control that comes back
UNSAT fails the run.

| Control | The bug | Differs in |
|---|---|---|
| `add-ignores-carry` | `ADD` drops `CY` | `acc` |
| `jms-pushes-pc-plus-1` | wrong return address | `stack0` |
| `jcn-page-of-current` | page taken from `pc`, not `pc + 2` | `pc` |
| `hlt-not-sticky` | a halted machine can wake | `halted` |
| `halted-acc-not-gated` | the accumulator acts while halted | `acc` |
| `stack-wiring-swapped` | a wiring mistake inside `isa_step` | `stack0` |

`tests/sensitivity.rs` also puts each of the 29 broken rules of `ingot4_isa::Defect` into the Rust side; all are
found and replay.

## What it does not say

* Nothing about the netlist, the clocking, the memories or PF46 itself.
* `init` and `inv` of the machine are only tested.
* `W = 8` is not covered.
* Assumed: the Warrant lowering and the wiring reader (`tcb.warrant.lowering-agrees`), the AIG and Tseitin
  encoding (`tcb.bitblast.encoding-correct`), the certificate checkers (`tcb.drat.checker-correct`).
* Third-party code is in the trust base. The direct dependencies are all in this repository, but
  `warrant-grammar` depends on `grammar-tools`, which depends on `regex` and `serde_json`. So the program links
  `aho-corasick`, `itoa`, `memchr`, `regex`, `regex-automata`, `regex-syntax`, `serde_core`, `serde_json` and
  `zmij`, until [#22231](https://github.com/adhithyan15/coding-adventures/issues/22231) removes them. The
  receipt lists them.

## Layout

| File | Content |
|---|---|
| `warrant/ingot4-isa.warrant` | the machine |
| `src/doc.rs` | admit, parse, check |
| `src/wiring.rs` | the reader of `isa_step` |
| `src/miter.rs` | the two circuits, the classes, the solve |
| `src/replay.rs` | evaluator and Rust model on one case |
| `src/receipt.rs` | rows, controls, text |
| `src/cli.rs` | `gen` and `check` |

## Follow-ups (#22229)

The micro-architecture machine and the `refines` claim in Warrant, bound to the netlist digest (needs VER04y slices
4 to 6b and #20812); the VER29 `ingot4.isa.step` contract; the per-run proofs of the golden Nib programs.
