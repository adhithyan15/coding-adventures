# `hnl-bricks-io`

The timing and peripheral brick family for [`hnl-builder`](../hnl-builder) (ING05, see
`code/specs/ING05-ingot-brick-kit-v1.md`): **`vga-timing`** (slice B14), the line and frame
counters of a VGA signal, the port bricks of slice B4, **`port-latch`**, **`input-sync`** and
**`gpio`**, the reset synchroniser of slice B9, **`reset-sync`**, and the two timing bricks of slice
B6, **`timer`** and **`clock-enable-div`**.

| block | what it is |
|---|---|
| `vga_timing*` (`VgaTimingCfg`, `VgaAxis`, `VgaTimingOut`) | `h` and `v` counters with `hsync`, `vsync`, `active`, `line_end`, `frame_end` |
| `port_latch*` (`PortLatchCfg`) | output register: `clk rst we d -> q` (and `rd` when `readback`) |
| `input_sync*` (`InputSyncCfg`) | two flops per pin: `clk rst pin_in -> q`, two clocks late |
| `gpio*` (`GpioCfg`, `GpioIn`, `GpioOut`) | OUT / DIR / IN register map over the two above |
| `reset_sync*` (`ResetSyncCfg`) | `clk rst_in -> rst_out`: asserted at once, released after `stages` edges |
| `timer*` (`TimerCfg`, `TimerIn`, `TimerOut`) | prescaled counter, compare, reload mode, sticky flag |
| `clock_enable_div*` (`ClockEnableDivCfg`) | `clk rst div -> tick`: one pulse every `div` clocks |

### Timer

`clk rst en wr_ctl ctl_d wr_cnt wdata cmp clear_flag -> cnt overflow match flag`.  `cnt_w` 1 to 10,
`pre_w` 0 to 10 (one tick per `2^pre_w` running clocks); wider is refused, because a flat netlist
would rank the counters' unpadded flop names out of bit order.  `wr_ctl` loads the control register (bit 0
enable, bit 1 reload mode); the timer runs while `en` and the enable bit are both 1.  `overflow` and
`match` are one-clock strobes; `flag` is sticky until `clear_flag`, and an event in the same clock
as `clear_flag` wins.  A counter write wins over the count and raises no event.  In reload mode the
period is `(cmp + 1) * 2^pre_w` clocks.  `compare = false` removes `cmp` and `match`; `reload`
needs `compare`.

### Clock-enable divider

`tick` is high for one clock in every `div`; `div = 0` never pulses, `div = 1` pulses every clock.
`div` may change at any clock: the pulse is given as soon as `count + 1 >= div`.  Use `tick` as a
clock **enable**, not as a clock.

### Reset synchroniser

`stages` is 2 to 8 (anything else is a typed error).  `stages` `DFF_R` flops in a chain, fed
with 1 and reset by `rst_in`, and one inverter: `rst_out` is high in the clock `rst_in` is high
and falls with the `stages`-th rising edge after it.  Metastability is assumed away
(`gate.cdc.async-input-synchronised` (proposed)), never claimed, and so are the recovery and
removal times of the reset pins (`gate.reset.recovery-removal-met` (proposed)).  Because `rst_out` comes from a flip-flop it
may not drive another flop's reset pin **inside** a netlist checked or simulated with the kit's cut
model (VER18 3.5): put the brick in a wrapper around the chip.
If the netlist already holds a different module called `reset_sync_s<stages>`, the builder
records `ModuleExists`; nothing is instantiated in its place.

### Port bricks

`width` is 1 to 16 (anything else is a typed error).  The `gpio` register map, by `reg_addr`:
`0` OUT, `1` DIR (absent when `dir = false`), `2` IN (the synchronised pin, read only), `3`
reserved (reads 0).  `rdata` follows `reg_addr`; `sel & we` writes.  `pin_oe[i] = 0` means pin `i`
is an input, the state after reset.

```text
   pin_in ──► [flop] ──► [flop] ──► q        input-sync: the pin reaches logic only through two flops
```

The semantics is two-valued with ideal flip-flops: nothing here is a statement about metastability.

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
gate-netlist-format <- hnl-builder <- hnl-bricks-comb <- hnl-bricks-mem <- hnl-bricks-io <- chip crates
```

It depends on `hnl-builder`, `hnl-bricks-comb` (the incrementer and the constant compare) and
`hnl-bricks-mem` (the `register` in `port-latch`,
the `up_counter` in `timer`).  The proofs live elsewhere: `brick-proofs` (each
brick's contract and receipt) and the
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

## Module names are checked, not trusted

Each `*_module` builder defines its module once, with `NetlistBuilder::define_once`.  A netlist
that already holds another circuit under that name (or under the name of a module the block
instantiates) gets `BuildError::ModuleExists`, never the foreign circuit (#23056).

## Tests

`cargo test -p hnl-bricks-io`: the port bricks against plain arithmetic in every small
configuration, inline and instance form; small configurations for two frames against in-test arithmetic, in
inline and instance form; a full 640x480 frame; a reset in the middle of a frame; injective module
names; hostile parameters.
