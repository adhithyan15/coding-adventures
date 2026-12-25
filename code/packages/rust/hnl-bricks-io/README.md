# `hnl-bricks-io`

The timing and peripheral brick family for [`hnl-builder`](../hnl-builder).  It starts with one
brick, **`vga-timing`**, the line and frame counters of a VGA signal (ING05 slice B14, see
`code/specs/ING05-ingot-brick-kit-v1.md`).

| block | what it is |
|---|---|
| `vga_timing*` (`VgaTimingCfg`, `VgaAxis`, `VgaTimingOut`) | `h` and `v` counters with `hsync`, `vsync`, `active`, `line_end`, `frame_end` |

Interface: `clk rst -> h, v, hsync, vsync, active, line_end, frame_end`.  The picture is generic in
`h_visible/front/sync/back`, the same four lengths for `v`, and the polarity of each sync pulse.
`VgaTimingCfg::vga_640x480()` is 640/16/96/48 by 480/10/2/33 (800 x 525 clocks per frame), both
pulses negative.

The next state is **total**: every `(h, v)`, including pairs the counters never reach from reset,
has one successor, and an out-of-range counter wraps to 0 at the next line end.  The brick equals
its specification on every state, not only the reachable ones.

All flip-flops are `DFF_R` (asynchronous active-high reset to 0) on one rising-edge `clk`.  The
block is an **inline** function (`vga_timing`), a **module** definition (`vga_timing_module`) and an
**instance** helper (`vga_timing_inst`); the module name carries every parameter
(`vga_timing_h640_16_96_48_v480_10_2_33_p00`).  Hostile parameters (a zero visible or sync length,
a total above 4096) are typed errors, never panics.

## Where it fits

```text
gate-netlist-format <- hnl-builder <- hnl-bricks-comb <- hnl-bricks-io <- chip crates
```

It depends on `hnl-builder` and `hnl-bricks-comb` (the incrementer and the constant compare).  The
proofs live elsewhere: `brick-proofs` (the `vga-timing` brick, its contract and receipt) and the
independent models in `brick-models`.  This crate never depends on either.

## Usage

```rust
use hnl_builder::NetlistBuilder;
use hnl_bricks_io::{vga_timing, VgaTimingCfg};

let mut b = NetlistBuilder::new("top");
let clk = b.input_bit("clk");
let rst = b.input_bit("rst");
let out = vga_timing(&mut b, &VgaTimingCfg::vga_640x480(), clk, rst).expect("valid parameters");
b.output_sig("hsync", out.hsync);
```

## Tests

`cargo test -p hnl-bricks-io`: small configurations for two frames against in-test arithmetic, in
inline and instance form; a full 640x480 frame; a reset in the middle of a frame; injective module
names; hostile parameters.
