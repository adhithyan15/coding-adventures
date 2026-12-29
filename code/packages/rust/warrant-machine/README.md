# warrant-machine

Discharges a `refines` claim between two machines of a Warrant document (`profile machine`),
and writes and checks its receipt. This is slice 6b of
[VER04y](../../../specs/VER04y-warrant-machine-refines.md).

## Where it sits

```text
   warrant-grammar   parse, check, evaluate
   warrant-bitblast  model text to and-inverter graph
   hw-proof          K-clock refinement miter, SAT, DRAT, drat-check, rows
   warrant-machine   the glue: this crate
```

`warrant-bitblast` must not depend on `hw-proof`, and `hw-proof` knows no language, so the
glue is its own crate.

## Use

```sh
warrant-machine gen   two.warrant    # writes two.receipt
warrant-machine check two.warrant    # recomputes it and compares bytes
```

Exit status: 0 passed, 1 a diagnostic, 2 a bad command line.

From Rust:

```rust,ignore
use warrant_machine::discharge::discharge_document;
use warrant_machine::DischargeLimits;

let report = discharge_document(&bytes, "acc_two_clock", &DischargeLimits::default())?;
assert_eq!(report.rung, hw_proof::Rung::Checked);
```

The budgets are `DischargeLimits`. `steps` is at most 4 by default; up to 8 needs both
`machine.max_steps` and `hw.max_refine_k` raised.

## The Ingot-4 claim (slice 7)

`code/specs/hardware/ingot4-isa.warrant` states that a byte-serial micro-architecture refines
the Ingot-4 ISA at `W = 12`. Its receipt sits beside it and BUILD re-derives it:

```sh
warrant-machine check ../../../specs/hardware/ingot4-isa.warrant
```

The rows are `checked`. That is a statement about two Warrant machines, not about a netlist.
It covers sequencing, the instruction latch, the stack and the fetch addresses. It says
nothing about what a one-byte instruction computes, because the two machines write that with
the same text. That rests on the lock-step run against `ingot4_isa` in `tests/ingot4.rs`
(`tested`, and `exhaustive` on the footprints listed in VER04y 11.4).

Measured lowering depth (limit 64, the test fails above 48): the ISA `step` is 32 and the
micro-architecture's is 25; the deepest next-state model is `isa_acc` at 29.

## What a result says

`checked` means every obligation is UNSAT with a certificate accepted by `drat-check`, under
the assumptions listed in the report and the receipt. It is about two Warrant machines and
about no netlist. The evidence ladder is `tested < bounded < exhaustive < checked`.

| code | meaning |
|---|---|
| W0812 | a model is outside what can be bit-blasted (for example an intermediate aggregate over 1024 leaf bits; the detail names the model) |
| W0813 | a bit-blast budget, including the input bits of one step and the free bits of the obligation |
| W0818 | refuted, confirmed by the evaluator; the state and inputs are printed leaf by leaf |
| W0819 | a budget ran out: no verdict |
| W0820 | a vacuous claim (including a conjunct that is true everywhere), or a control that did not fire |
| W0821 | a rejected certificate, a lowering the evaluator disagrees with, or an engine fault |

A counterexample state need not be reachable; strengthen `inv`.

## Capabilities

The library reaches no host service. The binary implements `cli::DocumentStore` over the
filesystem (`src/host.rs`): regular files only, not through a symlink at the last path
component, the opened file checked to be the one that was examined, and written through
`.<stem>.receipt.tmp` and a rename. `required_capabilities.json` declares what the binary does.

Gaps that remain:

- The targets in `required_capabilities.json` are patterns (`**/*.warrant`, `**/*.receipt`), not
  the one document named on the command line, and the analyzer checks only the category and
  action. Nothing at run time enforces them. The interface is written by hand, not generated.
- Symlinks in the parent directories of a path are followed.
- A file swapped for a FIFO between the check and the open blocks the run.
- Outside Unix the opened file cannot be compared with the examined one.
- A `gen` that is killed can leave `.<stem>.receipt.tmp`; later runs refuse until it is removed.
- `proc:exec` is declared only for `std::process::ExitCode`; no process is spawned.

## Limits

Defaults are finite: 10,000 solver conflicts, 2^27 checker work, 8,192 refine AND nodes, `K <= 4`,
256 input bits for one step, 512 free bits for one obligation.
