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
| W0820 | a vacuous claim, or a control that did not fire |
| W0821 | a rejected certificate, a lowering the evaluator disagrees with, or an engine fault |

A counterexample state need not be reachable; strengthen `inv`.

## Capabilities

The library reaches no host service. The binary implements `cli::DocumentStore` over the
filesystem (`src/host.rs`): regular files only, never through a symlink, written by rename.
`required_capabilities.json` declares what the binary does. Generation gap: the narrow
interface is written by hand, not generated from that file, and its grants are not scoped to
the one named document.

## Limits

Defaults are finite: 10,000 solver conflicts, 2^27 checker work, 8,192 refine AND nodes, `K <= 4`,
256 input bits for one step, 512 free bits for one obligation.
