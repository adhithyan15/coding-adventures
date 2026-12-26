# `hnl-bricks-mem`

The **memory** brick family for [`hnl-builder`](../hnl-builder):
registers, register files, up-counters (program counters), LIFO stacks, and (ING05 B2) the
synchronous-read register and a ROM built from gates.  The first four were
`seq.rs` of `hnl_builder::datapath` and moved here whole in ING05 slice K2 (see
`code/specs/ING05-ingot-brick-kit-v1.md`, section 3).

| block | what it is |
|---|---|
| `register*` | width-`w` register with enable and asynchronous reset |
| `regfile*` (`RegFileCfg`, `WritePort`) | `regs` x `width` register file, `read_ports` mux-tree reads, `write_ports` decoded writes |
| `up_counter*` | loadable, enabled counter with carry out |
| `stack*` (`StackCfg`, `StackOut`) | ring of `depth` registers and a wrapping pointer; push beats pop |
| `read_reg*` | the address or data register of a synchronous read: `clk rst en d -> q`, width 1 to 16 |
| `rom_table`, `rom_image*` (`RomImageCfg`, `RomRead`, `RomClock`) | a ROM whose contents are a parameter: `addr -> data`, 0 past the image; `sync1` registers the address first |

## `rom-image`

The table is a shared decision diagram of `MUX2` cells built by a loop (`addr_w`, `data_w` 1 to
16; at most 32,768 nodes, else a typed `BuildError`).  The module name carries the first 12 hex
digits of the image digest, `rom_image_a8_d8_async_<12 hex>`, so two images never share a module.
The claims are filed by `programs/rust/brick-proofs` (`async` only); the contract of an *external*
ROM is `brick-proofs/contracts/rom-cut.md`, which is not a brick.

```rust
use hnl_bricks_mem::{rom_image, RomImageCfg, RomRead};
use hnl_builder::NetlistBuilder;

let mut b = NetlistBuilder::new("boot");
let addr = b.input("addr", 2);
let cfg = RomImageCfg { addr_w: 2, data_w: 8, image: vec![0x3E, 0x07], read: RomRead::Async };
let data = rom_image(&mut b, &cfg, &addr, None).expect("in range");
b.output_bus("data", &data);
assert!(b.finish().expect("valid build").validate().ok());
```

All flip-flops are `DFF_R` (asynchronous active-high reset to 0) on a single rising-edge
`clk`.  Each block is an **inline** function, a **module** definition and an **instance**
helper; module names carry the parameters (`regfile_16x4_r1w2`, `stack_d3_w12`).

## Where it fits

```text
gate-netlist-format <- hnl-builder <- hnl-bricks-comb <- hnl-bricks-mem <- chip crates
```

Depends on `hnl-builder` and on [`hnl-bricks-comb`](../hnl-bricks-comb) (the incrementer,
decrementer, constant compare, mux tree and decoder that `seq.rs` uses), and on `sha256` for the image digest.  `hnl-builder`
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

## Module names are checked, not trusted

Each `*_module` builder defines its module once, with `NetlistBuilder::define_once`.  A netlist
that already holds another circuit under that name (or under the name of a module the block
instantiates) gets `BuildError::ModuleExists`, never the foreign circuit (#23056).

## Tests and examples

`cargo test -p hnl-bricks-mem` runs the sequential tests (`test_seq`, `test_props`,
`test_integration`, `test_feedback`), the ROM and read-register tests (`test_rom`), the hostile suites (`hostile_arith`, `hostile_fuzz`,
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
