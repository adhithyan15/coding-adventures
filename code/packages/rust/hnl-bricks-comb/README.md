# `hnl-bricks-comb`

The **combinational** brick family for [`hnl-builder`](../hnl-builder): width-parametric
blocks that carry no state.  They were the `arith.rs` and `select.rs` halves of
`hnl_builder::datapath` and moved here whole in ING05 slice K2 (see
`code/specs/ING05-ingot-brick-kit-v1.md`, section 3).

| block | forms |
|---|---|
| half, full and ripple adder | `half_adder`, `full_adder`, `ripple_adder` (+ `_module`, `_inst`) |
| incrementer, decrementer, subtractor | `incrementer`, `decrementer`, `subtractor` (+ `_module`, `_inst`) |
| equality, zero detect, constant compare | `equal`, `is_zero`, `equals_const` |
| mux tree, decoder | `mux_tree`, `decoder`, `decoder_n` (+ `_module`, `_inst`) |
| helpers | `clog2`, `MAX_DECODER_BITS`, `MAX_PORTS` |

Every block comes as an **inline** function, a **module** definition and an **instance**
helper.  Module names carry the parameters (`ripple_adder_w8`), so the netlist hash of a
design does not depend on which crate defines the generator.

## Where it fits

```text
gate-netlist-format <- hnl-builder <- hnl-bricks-comb <- hnl-bricks-mem <- chip crates
```

Depends only on `hnl-builder`.  The sequential blocks (registers, register files,
counters, stacks) are in [`hnl-bricks-mem`](../hnl-bricks-mem), which depends on this crate.

## Usage

```rust
use hnl_bricks_comb::ripple_adder;
use hnl_builder::NetlistBuilder;

let mut b = NetlistBuilder::new("add4");
let a = b.input("a", 4);
let c = b.input("b", 4);
let cin = b.konst(false);
let (sum, cout) = ripple_adder(&mut b, &a, &c, cin);
b.output_bus("sum", &sum);
b.output_sig("cout", cout);
assert!(b.finish().expect("valid build").validate().ok());
```

## Module names are checked, not trusted

Each `*_module` builder defines its module once, with `NetlistBuilder::define_once`.  A netlist
that already holds another circuit under that name (or under the name of a module the block
instantiates) gets `BuildError::ModuleExists`, never the foreign circuit (#23056).

## Tests

`cargo test -p hnl-bricks-comb` runs `test_arith`, `test_select` and `test_errors` (exhaustive and
simulated against `hardware-vm`).  The hostile and property tests that mix in registers and
stacks are in `hnl-bricks-mem/tests`.  The crate is pure (no capability, no unsafe); its
`effect_certificate.json` is re-verified in BUILD.
