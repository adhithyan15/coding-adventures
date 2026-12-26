# Contract: `timer` (v1)

contract: pending

A prescaled up-counter with a compare value, a reload mode and a sticky flag, in its **module
(instance) form**, the module `timer_w<cnt_w>_p<pre_w>_c<compare>_r<reload>` of `hnl-bricks-io`,
used through `timer_inst`.  Registered sets: the real `cnt_w=8;compare=1;pre_w=4;reload=1` and the
twin `cnt_w=3;compare=1;pre_w=2;reload=1`.  Other flag combinations and widths are built and
simulated but have no claim and cannot be cited.

## Assumes

`en`, `wr_ctl`, `ctl_d`, `wr_cnt`, `wdata`, `cmp` and `clear_flag` are synchronous to `clk` (an
asynchronous enable goes through `input-sync` first).  They may take any value on any clock.  The
semantics is two-valued with ideal flip-flops (`gate.sequential.ideal-dff`).

`rst` is a primary input and the only asynchronous control:
`gate.reset.async-controls-state-independent` (proposed) and, for the `reset` row,
`gate.reset.single-clock` (proposed).  The **recovery and removal times** of the reset pins are
assumed, not claimed: `gate.reset.recovery-removal-met` (proposed).

A proposed id is in `code/assumptions/ingot4-ids.proposed.json`, unsigned; only
`gate.sequential.ideal-dff` above is in the signed catalogue.

## Guarantees

From **every** state (registers read 0 while `rst` is high):

```
tick     = en & ctl.enable & prescaler all ones
overflow = tick & !wr_cnt & cnt all ones
match    = tick & !wr_cnt & cnt == cmp
cnt'     = wr_cnt ? wdata : (match & ctl.reload) ? 0 : cnt + tick      (mod 2^cnt_w)
pre'     = (en & ctl.enable) ? pre + 1 : pre                            (mod 2^pre_w)
flag'    = overflow | match | (flag & !clear_flag)
ctl'     = wr_ctl ? ctl_d : ctl                       (bit 0 enable, bit 1 reload mode)
```

In particular: an event in the same clock as `clear_flag` is not lost; a counter write beats the
count and raises no event; the counter wraps and does not stop.

## Defined but unused

- `clk` carries no data.
- There is no reload value: reload mode returns to 0.
- There is no interrupt output; `flag` is polled.

## Timing

`overflow` and `match` are high in the clock of the increment they report; `flag` shows them from
the next clock.  A control write takes effect from the next clock.  Running free, the counter
advances every `2^pre_w` clocks; in reload mode the period is `(cmp + 1) * 2^pre_w` clocks.  The
prescaler is cleared by `rst` only, so the first count after enabling may come sooner than
`2^pre_w` clocks if the timer was stopped part way through.

## Reset state

Control, prescaler, counter and flag are 0: stopped, not in reload mode.  The `reset` row checks
that from any state a clock with `rst = 1` reaches this.

## Provenance

builder: `hnl-bricks-io::timer_module`, written for B6; it instantiates `port_latch_w2_r0` (the
control register) and `up_counter_w<n>` of `hnl-bricks-mem` (prescaler and counter).  v1 receipts
have no `contains` list, so the claim is monolithic over the flattened module.
model: `brick-models/src/models/timer.rs`, written for B6 as vectors and muxes (`BvDomain`), a
plain-integer `if` chain (native), a countdown object (`TimerOracle`) and closed-form arithmetic
(`closed_count`).

No historical simulator models this timer.  Builder and model were written in the same author
session, so independence rests on the four styles.

## Evidence

Time-dependent (ING05 2.10).  Part 1: rows `reset` and `miter` (`checked`: SAT miter with the DRAT
check, from every state) for both sets, and `exhaustive` for the twin (all 2^21 cases).  There is
no invariant row: every state is legal.  Part 2: the spec machine alone against arithmetic
(`exhaustive` over the grid `conform` prints).  Part 3: the netlist at the pins from reset on
pseudo-random streams against `TimerOracle` (`tested`).  Parts 2 and 3 are not receipt rows.

## Named sabotage

Model sabotage, each rejected in every registered set by a counterexample: `terminal-off-by-one`,
`flag-not-sticky`, `prescaler-early`, `clear-beats-set`, `write-and-increment`, `enable-ignored`,
`reload-missing`, `stops-instead-of-wrapping`, `reset-not-zero`.

Netlist sabotage (`brick-proofs/tests/test_timing.rs`), each rejected in both sets by the right
model: terminal count off by one, reload missing, enable ignored, stops instead of wrapping,
counter resets to 1, flag not sticky, clear beats set, prescaler wraps early, a write altered by a
tick.  The full single-cell sweep belongs to slice K4 and is `pending (K4)`.
