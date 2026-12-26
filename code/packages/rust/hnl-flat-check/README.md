# hnl-flat-check

A per-netlist output check for the HNL flattener. It answers one question: **is this flat
netlist (HNLF) the flattening of that hierarchical HNL source?** If not, it refuses and says which
part differs.

It exists to narrow the assumption `tcb.hnl.from-netlist-correct` (VER18 section 3.2, section 9.2):
`hnl_flat::from_netlist`, and the `Netlist::flatten` it calls, sit in the trusted base of every
hardware claim that relates an HNLF file to its HNL source. A faulty converter that dropped a cell
would give a proof about another circuit. This crate does not trust the converter on the netlists
it is run on.

## How it fits in the stack

```text
  ingot4-netlist (hierarchical HNL) --from_netlist--> FlatNetlist --> hnl-aig --> miter --> SAT + DRAT
                  |                                        |
                  +--------------> hnl-flat-check <--------+      (this crate: no call to the converter)
```

It depends on `gate-netlist-format` (the hierarchical value) and `hnl-flat` (the flat value, default
features only). It does not enable the `hnl` feature, which holds both flatteners, and
`tests/independence.rs` fails if a line of code names either of them.

## What is independent of the flattener, and what is shared

**Not shared: any code of the flattener.** `Netlist::flatten` walks once and pushes a scope of
bindings down into each child, with a counter-based name allocator. This crate builds the instance
tree first, derives every name from the path (clashes take the smallest free `_1`, `_2`, ... against
the *set* of names taken, with no scope and no counter), and resolves each pin's wire by climbing
from the primitive up through the ports its parents connected, on demand. `tests/random.rs` holds the
two against each other on 400 seeded random hierarchies (up to five module levels, instance depth four, modules instantiated
several times, name clashes that need suffixes, buses wired in reversed order, unconnected outputs,
pass-throughs): every flat instance name and every pin's net name must agree, and `check` must accept
the converter's file.

**Shared, and so not independent:**

* the *specification text* (the joining with `_`, the suffix rule, the order of visits, the HNLF
  numbering rules): a misreading of a sentence would be made twice;
* the data models (`Netlist`, `FlatNetlist`);
* `CellKind::from_name` and `FlopKind::from_name`, which say which type names are primitives. That
  they map names correctly falls under `gate.primitives.correct`, not under this check.

**Not a validity oracle for the source, but `Ok` is a valid flattening.** The clock and reset rules of
HNLF 5.1 step 8 (one clock, a top input, never data; `R` and `S` state independent) are not checked on
the source. They are enforced on the flat side: before any comparison the primitives must have the shape
of their kind, and after every comparison `check` calls `FlatNetlist::validate`, so a flat file that
matches the source but is not a legal HNLF file (a clock read as data, say) is refused as `Invalid`.
Zero-width ports and nets are refused in the source (`ZeroWidth`).

**How much hierarchy a run exercised** is reported: `Checked::nested` counts the primitives that sit
below a module instance and `Checked::depth` the deepest path. Eleven of the thirteen netlists the
Ingot-4 proofs cite have none (they are written flat); only the two CPU tops nest, one level deep.

## What it checks

| Part | Refusal |
| --- | --- |
| design name | `TopName` |
| top-level ports: names, widths, order | `Ports` |
| no cell or flip-flop missing, none extra, by kind | `CellMissing`, `CellExtra`, `FlopMissing`, `FlopExtra` |
| the primitive at each place has the source's kind | `KindAt` |
| every pin reads the wire the source binds it to, through every module port on the way | `CrossedNet`, `SwappedPins` |
| every output bit | `OutputBit` |
| instance-path naming: one symbol per flip-flop, carrying the flat net name (`u_fa0_axb`, clash suffixes) | `SymbolCount`, `Symbol` |
| the source has a flattening at all (unknown type, recursion, more than 200 000 instances or 8 000 000 elaboration steps, a repeated or zero-width declaration, a name outside the HNLF grammar (instance names included), two drivers, a loop, ...) | `Source(SourceDefect)` |
| the flat value's primitives have the shape of their kind (arity, `R`/`S` pins) | `Invalid` |

Ports are compared as lists of `(name, width)`, never as text; a source port named `x[1] y` is a
`BadName` refusal, not two ports.

The check works by reading the hierarchy again on its own (`elab`: instance tree, names from paths,
wires resolved upward), numbering the result by the
rules of HNLF section 5.1 (`expected`: flip-flops by flat name, cells by a Kahn walk with the smallest
name first, kept in an ordered set rather than a heap), and comparing (`compare`).

## Use

```rust
use hnl_flat_check::{check, Refusal};

// `source` is a gate_netlist_format::Netlist, `flat` a hnl_flat::FlatNetlist.
match check(&source, &flat) {
    Ok(v) => println!("{} cells, {} flops, {} pins bound", v.cells, v.flops, v.pins),
    Err(Refusal::SwappedPins { instance, pin_a, pin_b, .. }) => {
        eprintln!("{instance}: {pin_a} and {pin_b} hold each other's ids")
    }
    Err(other) => eprintln!("{other}"),
}
```

`check_bytes(&source, bytes)` reads an HNLF file first. A chip client calls it at its own boundary:
`ingot4-proofs check-flatten` runs it on every netlist its receipts cite.

## Where it lives, and why

A new small crate, not `hw-proof`. `hw-proof` is linked by every chip and must stay free of
`gate-netlist-format` (and so of `serde`); a consumer of flat files has no use for the hierarchical
model. The check needs both models, so it sits beside them, and each chip adds one call.

## Evidence rung

**tested**, on the netlists it is run on. It is a differential check against a second reading of the
same specification: it catches an implementation that deviates from the specification, not a
misreading both implementations share, and it checks structure and bindings, not behaviour. It
**does not discharge** `tcb.hnl.from-netlist-correct`. The Yosys vote of `hnl-flat-votes` is a
separate, external witness of behaviour and raises no rung. That vote does not check symbol names
(only this crate does), and its plan takes the flip-flop order and paths from this crate's
elaboration, so the two are not independent of each other in that one respect; what is independent
in the vote is the hierarchical Verilog writer and Yosys's own flattening.

## Sabotage controls

`tests/sabotage.rs`: a dropped cell, an extra cell, a swapped port binding, a renamed instance path
and a crossed net are each refused, by their own test, on the flat side and (where it means something)
on the source side; one test sweeps every single-id edit of every pin of the reference design and
requires each to be refused.

## Tests

```text
cargo test -p hnl-flat-check
cargo tarpaulin -p hnl-flat-check --lib --tests --engine llvm --include-files 'hnl-flat-check/src/*'
```
