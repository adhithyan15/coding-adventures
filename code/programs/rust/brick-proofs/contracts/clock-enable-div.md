# Contract: `clock-enable-div` (v1)

contract: pending

A clock-enable divider (baud-rate generator) in its **module (instance) form**, the module
`clock_enable_div_w<div_w>` of `hnl-bricks-io`, used through `clock_enable_div_inst`.  Registered
sets: the real `div_w=16` and the twin `div_w=4`.

## Assumes

`div` is synchronous to `clk` and may take any value on any clock.  The semantics is two-valued
with ideal flip-flops (`gate.sequential.ideal-dff`).

`rst` is a primary input and the only asynchronous control:
`gate.reset.async-controls-state-independent` (proposed) and, for the `reset` row,
`gate.reset.single-clock` (proposed).  The **recovery and removal times** of the reset pins are
assumed, not claimed: `gate.reset.recovery-removal-met` (proposed).

A proposed id is in `code/assumptions/ingot4-ids.proposed.json`, unsigned; only
`gate.sequential.ideal-dff` above is in the signed catalogue.

## Guarantees

From **every** state (the count reads 0 while `rst` is high):

```
wrap   = count + 1 >= div             (no wrap-around in the sum)
tick   = wrap & (div != 0)
count' = wrap ? 0 : count + 1         (0 while rst)
```

Invariant: `count != 2^div_w - 1`, for any sequence of `div` values.

With `div` held from reset, `tick` is high in exactly the clocks `t` with `t mod div = div - 1`,
never for `div = 0`, and `count < div` (both checked by part 2 or tests over stated domains).

## Defined but unused

- `clk` carries no data.
- `div` is not latched: there is no "new divisor takes effect at the next period" behaviour.

## Timing

`tick` is combinational from `count` and `div`: one clock wide for `div >= 2`.  With `div = 1` it
is high every clock, **including while `rst` is high**.  Lowering `div` below the running count
pulses in that same clock.  `tick` is a clock enable, not a clock.

## Reset state

Count 0.  The `reset` row checks that from any state a clock with `rst = 1` reaches 0.

## Provenance

builder: `hnl-bricks-io::clock_enable_div_module`, written for B6: an incrementer of
`hnl-bricks-comb`, a borrow chain and `DFF_R`
model: `brick-models/src/models/clock_enable_div.rs`, written for B6 as a widened addition and
compare (`BvDomain`), a plain-integer `if` chain (native), a timestamp object (`DivOracle`) and
the closed form `closed_tick`.

No historical simulator models this divider.  Builder and model were written in the same author
session, so independence rests on the styles.

## Evidence

Time-dependent (ING05 2.10).  Part 1: rows `reset`, `inv/base`, `inv/step`, `step/miter` and
`miter` (`checked`) for both sets, and for the twin `step/exhaustive` (exhaustive over the
invariant-restricted domain) and `exhaustive`.  The real
set has 33 free bits, past enumeration.  Part 2: the spec machine alone with `div` held, every
`div` of widths 1..=8 (`exhaustive` over that domain; the 16-bit set is not in it).  Part 3: the
netlist at the pins from reset against `DivOracle` (`tested`).  Parts 2 and 3 are not receipt rows.

## Named sabotage

Model sabotage, each rejected in every registered set by a counterexample:
`period-one-too-long`, `pulse-two-wide`, `zero-ticks`, `reload-missing`, `reset-not-zero`.

Netlist sabotage (`brick-proofs/tests/test_timing.rs`), each rejected in both sets by the right
model: count not sent back to 0, `div = 0` ticks, period one too long, pulse two clocks wide,
equality instead of "at or past", count resets to 1.  The full single-cell sweep belongs to slice
K4 and is `pending (K4)`.
