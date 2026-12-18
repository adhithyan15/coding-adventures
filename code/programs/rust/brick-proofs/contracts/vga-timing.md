# Contract: `vga-timing` (v1)

contract: pending

The line and frame counters of a VGA signal, in its **module (instance) form**: the module
`vga_timing_h<hv>_<hf>_<hs>_<hb>_v<vv>_<vf>_<vs>_<vb>_p<h><v>` of `hnl-bricks-io`, used by a chip
through `vga_timing_inst`.  The contract text is owned by GPU00 section 7.5; the brick, its claims
and its slice (B14) are ING05's.  G1's strobes, hold signals, the 16-clock offset and the lane mask
are glue around this brick and stay in GPU00.

Registered parameter sets (`h_visible/front/sync/back`, `v_...`, polarities):

- the real instance: `640/16/96/48` and `480/10/2/33`, both pulses negative (800 x 525 = 420 000
  clocks per frame);
- three enumerable twins, each with at least one total that is not a power of two: `5 x 5`
  (`1/0/2/2` and `2/0/2/1`, `v` positive), `6 x 3` (`2/0/2/2` and `1/0/2/0`, `h` positive) and
  `8 x 5` (`3/1/4/0` and `2/1/1/1`, `v` positive: a power-of-two line, no back porch, a front porch
  on both axes).  A set whose two totals are both powers of two cannot be registered while the
  invariant is per brick (it is then true of every state and has no engine control).

## Assumes

Nothing about the inputs: `rst` may be 0 or 1 on any clock.  The clock is a single rising-edge `clk`
with no other timing assumption (the netlist is a logic function, not a timing model).  The brick
assumes the parameters are in range (`visible >= 1`, `sync >= 1`, each total at most 4096); out of
range parameters are refused by the builder with a typed error.  It assumes **no** reachable-state
invariant for its functional claim: the claim holds from every state of the registers.

## Guarantees

With `H = h_total = h_visible + h_front + h_sync + h_back`, `V = v_total` and the state `(h, v)`:

```
next state (total, for EVERY (h, v), reachable or not):
  line_end = h + 1 >= H
  h' = 0                       if line_end,        else h + 1
  v' = v                       if not line_end
     = 0                       if line_end and v + 1 >= V
     = v + 1                   if line_end and v + 1 <  V

pins (functions of the effective state only):
  hsync     = (h_visible + h_front <= h < h_visible + h_front + h_sync)   (complemented when h_pos = 0)
  vsync     = the same on v                                               (complemented when v_pos = 0)
  active    = h < h_visible and v < v_visible
  line_end  = h + 1 >= H
  frame_end = line_end and v + 1 >= V
```

Consequences, each established by parts 1 and 2 below: from reset the counters visit every `(h, v)` with
`h < H`, `v < V` exactly once per frame in raster order; `hsync` is asserted for exactly
`h_sync` consecutive clocks once per line; `vsync` for exactly `v_sync * H` consecutive clocks once
per frame; a frame is `H * V` clocks (800 x 525 = 420 000); `active` is on for
`h_visible * v_visible` clocks; the invariant `h < H and v < V` is inductive from reset.

The **next state is total**: every state has exactly one successor, no state is a dead end, and a
counter at or above its total (a state the machine never reaches from reset when a total is not a
power of two) wraps to 0 at the next line end.

## Defined but unused

- `clk` is the clock and carries no data.
- For a total that is not a power of two the registers hold values the machine never reaches from
  reset (5, 6, 7 for a total of 5).  Their outputs and successors are **defined** (the rule
  above) and checked equal to the spec machine by the all-states claim, but a chip must not rely
  on them.
- The brick has no output for "this is the first clock after reset"; `frame_end` and `line_end` are
  the only boundary pins.

## Timing

One clock per step: all flip-flops are `DFF_R` on a single rising edge.  The pins are Moore
outputs, functions of the registers only (no combinational path from `rst` except the asynchronous
reset of the flops).  `rst` is **asynchronous**: with `rst = 1` the pins already show the reset
state `(0, 0)`, and the next state is `(0, 0)`.  A frame is `H * V` clocks after reset is released.

## Reset state

`h = 0`, `v = 0`: the first clock of the first line of a frame.  The `reset` row proves that from
any state a clock with `rst = 1` reaches `(0, 0)`.  At reset `hsync` and `vsync` show their idle
level (the sync window starts after at least one visible clock), `active` is on, `line_end` and
`frame_end` are off (totals of at least 2).

## Provenance

builder: `hnl-bricks-io::vga_timing_module`, written for B14: two incrementer-based counters with `>=` constant compares, in the netlist builder
model: `brick-models/src/models/vga_timing.rs`, written for B14 as a `BvDomain` multiplexer form, a plain-integer `if`-chain machine, and a counter-free closed-form frame generator

The three forms are written in different styles on purpose (ING05 2.7): the netlist is an
incrementer, a chain of constant compares and a register; the `BvDomain` model is multiplexers and
unsigned compares on the state; the native machine is `if` chains on two integers; and the closed
form is `t mod H` and `t div H` with a wrapping-subtraction window and no state at all.  The
SAT miter compares the first two; the enumeration compares the first three; part 2 compares the
machine with the closed form on every clock of two frames; part 3 compares the simulated netlist
with the closed form.  Two oracles of different method (a state machine and a closed-form
generator) stand in for the historical simulator that does not exist.

## Evidence (the ING05 2.10 pattern; the weakest part is reported by `conform`)

1. **The netlist equals the spec machine from every state** (receipt rows): `exhaustive` for the three
   twins (every input and every state, `domain full`), `checked` for the real instance (SAT miter
   over all `2^21` input and state combinations with a DRAT certificate; the real instance is
   also enumerated, `2 097 152` cases).  Under the invariant `h < H and v < V` the step claim
   is also enumerated (`restricted`, 840 000 cases for 800 x 525).
2. **The spec machine alone gives the right frame** (run by `conform`, not a receipt row): every
   pin on every clock of two frames equals the counter-free closed form, and the sync run lengths
   and totals equal the closed-form shape, for 11 664 parameter sets of a grid (visible 1 to 3, front 0 to 2, sync 1 to 2, back 0 to 2 per axis,
   totals up to 9) and the four registered sets; the front porch, the sync length and the back porch
   are also read off the machine's waveform on both axes; and every state of every registered set
   (2^20 for 800 x 525) has a next `h` below `H`, and a next `v` below `V` at a line end.
   `exhaustive` over that grid and those states only.
3. **A simulation of the netlist at the pins, from reset, for two whole frames** (run by `conform`,
   not a receipt row), started from the all-ones state with the reset held for one clock: `tested`.

The weakest of the three is **`tested`**.  Nothing here is called `bounded(N)`.

## Named sabotage

Model sabotage (a deliberately wrong model, rejected against the unmutated netlist in every
registered set, by a counterexample that the engine replays):

- `sync-one-clock`: both sync pulses last one clock, whatever the parameters say.
- `porches-swapped`: the front and back porch are swapped, so each pulse starts at the wrong place.
- `active-off-by-one`: `active` stays on one clock too long at the right edge of the line.
- `line-end-early`: `line_end` is on at the second to last clock of the line and off at the last.
- `next-state-not-total`: the next state is not the right one in one corner state (the last clock of
  the last line stays where it is, a dead end).
- `out-of-range-no-wrap`: wrong only at a state the machine never reaches from reset: a counter one
  past its total counts on instead of wrapping to 0.  The step claim under the invariant accepts
  this model by design; only the claims over every state reject it (so only those are run for it).

The full single-cell sweep (every catalogue edit of every registered instance, real and twin, run
through every claim) is `conform` row 5c, which runs it and gates it. The named design sabotage of
the netlist is still `pending` (row 5d).
