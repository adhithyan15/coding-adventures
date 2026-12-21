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
| the source has a flattening at all (unknown type, recursion, two drivers, a loop, ...) | `Source(SourceDefect)` |

The check works by reading the hierarchy again on its own (`elab`), numbering the result by the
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
**does not discharge** `tcb.hnl.from-netlist-correct`. The Yosys vote of `hnl-verilog-votes`
(`flat-equiv`) is a separate, external witness of behaviour and raises no rung.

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
