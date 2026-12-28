# `hnl-bricks-mem`

The **sequential** (state-holding) brick family for [`hnl-builder`](../hnl-builder):
registers, register files, up-counters (program counters) and LIFO stacks.  It was
`seq.rs` of `hnl_builder::datapath` and moved here whole in ING05 slice K2 (see
`code/specs/ING05-ingot-brick-kit-v1.md`, section 3).

| block | what it is |
|---|---|
| `register*` | width-`w` register with enable and asynchronous reset |
| `regfile*` (`RegFileCfg`, `WritePort`) | `regs` x `width` register file, `read_ports` mux-tree reads, `write_ports` decoded writes |
| `up_counter*` | loadable, enabled counter with carry out |
| `stack*` (`StackCfg`, `StackOut`) | ring of `depth` registers and a wrapping pointer; push beats pop |

All flip-flops are `DFF_R` (asynchronous active-high reset to 0) on a single rising-edge
`clk`.  Each block is an **inline** function, a **module** definition and an **instance**
helper; module names carry the parameters (`regfile_16x4_r1w2`, `stack_d3_w12`).

## Where it fits

```text
gate-netlist-format <- hnl-builder <- hnl-bricks-comb <- hnl-bricks-mem <- chip crates
```

Depends on `hnl-builder` and on [`hnl-bricks-comb`](../hnl-bricks-comb) (the incrementer,
decrementer, constant compare, mux tree and decoder that `seq.rs` uses).  `hnl-builder`
depends on neither.

## Usage

```rust
use hnl_bricks_mem::up_counter;
use hnl_builder::NetlistBuilder;

let mut b = NetlistBuilder::new("counter4");
let clk = b.input("clk", 1)[0];
let rst = b.input("rst", 1)[0];
let en = b.input("en", 1)[0];
let load = b.konst(false);
let zero = b.konst_bus(0, 4);
let (q, _carry) = up_counter(&mut b, &zero, load, en, clk, rst);
b.output_bus("q", &q);
assert!(b.finish().expect("valid build").validate().ok());
```

## Tests and examples

`cargo test -p hnl-bricks-mem` runs the sequential tests (`test_seq`, `test_props`,
`test_integration`, `test_feedback`), the hostile suites (`hostile_arith`, `hostile_fuzz`,
`hostile_input`, `hostile_resource`, `test_branches`) and, in release, `hostile_release`,
which drives `examples/bricks_mem_worst_case.rs` shape by shape, each in its own process.

`hostile_release` holds every shape to its memory and its **work**, both counted, never
timed (ING01 section 1, item 6):

| what | measured by | bound |
|---|---|---|
| memory | the process `VmHWM` | 230 MiB with the default limits, 256 MiB with every limit at its ceiling |
| flat work | `hnl-builder`'s flat-work ledger when the shape finishes | the shape's measured count plus 2% |
| storage | `hnl-builder`'s storage ledger (its peak) | the shape's measured count plus 2% |
| allocations, and bytes allocated | a counting allocator in the example (the library has none) | the shape's measured counts plus 10% |

The counts are the same on every run and every machine: three runs of the suite, one of them
under 12 busy loops on 4 cores, printed identical numbers for all 58 runs of the example. The
ledgers catch a design or cost-model change that makes a shape bigger. The allocation counts
catch an implementation that does more work for the same design. Two examples of that: a
negative-control shape (`waste_regfile_built_twice`) has the same ledgers as `regfile_512x32`
but twice its allocations, and is caught; and a builder mutated to copy its instance list every
4,096 cells is caught at 3.2 times the `cells_100k` allocation budget. A loop that gets slower
without allocating is not counted. The `secs=` that every run prints is where it would show,
and it is information only. It used to be a 2 s bar, which failed 6 of 13 scheduled main runs
with the code unchanged, because a shared runner was busy (issue #22497).

`examples/cell_counts.rs` prints the
flattened cell-count table of every block (`cargo run -p hnl-bricks-mem --example cell_counts`).
The crate is pure (no capability, no unsafe); its `effect_certificate.json` is re-verified in BUILD.
