# hdl-ir

The Hardware Intermediate Representation (HIR): the one form that the Verilog,
VHDL and Ruby DSL front ends elaborate into and that simulation, synthesis and
export consume. Specification: [`code/specs/hdl-ir.md`](../../../specs/hdl-ir.md).

```text
verilog-parser --> hdl-elaboration --> hdl-ir --> hardware-vm --> testbench, coverage
                                              --> synthesis --> gate-netlist-format
                                              --> real-fpga-export
```

## Contents

| Module | What it holds |
|---|---|
| `hir` | `Hir` (the document), JSON entry points, `HirStats`, `HirError` |
| `module` | `Module`, `Port`, `Net`, `Instance`, `Process`, `Library`, ... |
| `expr`, `stmt`, `types`, `provenance` | expression and statement trees, `Ty`, source locations |
| `validate` | structural rules H1, H3, H4, H12, H20 |

## Usage

```rust
use hdl_ir::{ContAssign, Direction, Expr, Hir, Module, Port, Ty};

let mut adder = Module::new("adder4");
for (name, width, direction) in [
    ("a", 4, Direction::In),
    ("b", 4, Direction::In),
    ("sum", 5, Direction::Out),
] {
    adder.ports.push(Port { name: name.into(), ty: Ty::vec(width), direction, provenance: None });
}
adder.cont_assigns.push(ContAssign {
    target: Expr::port_ref("sum"),
    rhs: Expr::binary("+", Expr::port_ref("a"), Expr::port_ref("b")),
    provenance: None,
});

let mut hir = Hir::new("adder4");
hir.modules.insert("adder4".into(), adder);

let text = hir.to_json_pretty().unwrap();
assert_eq!(Hir::from_json(&text).unwrap(), hir);
assert!(hdl_ir::validate(&hir).ok());
```

## JSON

The crate has no third-party dependencies. `src/codec.rs` holds one reader and
one writer per type; `src/json.rs` holds the punctuation, the limits and the
pre-scan; parsing is the in-repo `coding_adventures_bounded_json`.

The text is the same as version 0.1.0 (which used `serde_json`) wrote, except
that map entries are now in sorted key order, so equal documents give equal
text. `tests/golden/` holds output captured from 0.1.0 and
`tests/format_stability.rs` pins it byte for byte.

`from_json` treats its input as untrusted:

| Limit | Value |
|---|---|
| `MAX_JSON_BYTES` | 16 MiB |
| `MAX_JSON_DEPTH` | 127 (what `serde_json` allowed) |
| `MAX_JSON_CONTAINERS` | 200,000 arrays and objects |
| `MAX_JSON_COMMAS` | 1,000,000 |

A document over a limit is refused before anything is built. One within the
limits is parsed into a value tree and then read into HIR, so it can be refused
late, with much of both already built. Lists and maps are never pre-sized from
the number of elements a document claims; they grow as elements are read.

`tests/hostile_json_memory.rs` measures the peak heap of documents built to sit
at these limits and holds each under 256 MB, accepted and refused alike. The
largest measured is about 163 MB, and refusals that fail on the first bad
element stay under 60 MB. These are measurements of the shapes in the test, not
a proof. `to_json` does not apply the limits, so a very large hand-built design
can be written and then refused on reading.

Unknown members are ignored. Duplicate members and duplicate map keys are
refused; the spec lists the other ways the reader is stricter than 0.1.0.

## Development

```sh
cargo test -p hdl-ir
```
