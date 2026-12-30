# Contract: `reset-sync` (v1)

contract: pending

A reset synchroniser (assert asynchronous, release synchronous) in its **module (instance) form**,
the module `reset_sync_s<stages>` of `hnl-bricks-io`, used through `reset_sync_inst`.  Registered
sets: the real `stages=3` and the twin `stages=2`.

## Assumes

`rst_in` is an asynchronous pin, active high.  The semantics is two-valued with ideal flip-flops
(`gate.sequential.ideal-dff`).  A release that is not timed to the clock is **treated as
synchronous** after the chain (`gate.cdc.async-input-synchronised`, a proposed assumption id); the
metastability margin of the real circuit is that assumption and **no claim is made about it**.

**Recovery and removal times** of the reset pins (the chain's own, and any that `rst_out` drives in
a wrapper) are assumed, not claimed: `gate.reset.recovery-removal-met`, a proposed assumption id.
Also `gate.reset.async-controls-state-independent` (proposed) and, for the `reset` row,
`gate.reset.single-clock` (proposed).

A proposed id is in `code/assumptions/ingot4-ids.proposed.json`, unsigned; only
`gate.sequential.ideal-dff` above is in the signed catalogue.

## Guarantees

In whole clocks, from every state, with `s` the stages (`s[0]` first):

```
rst_out = rst_in | !s[n-1]
s'      = rst_in ? all zeros : (s shifted one place, a 1 entering)
```

so `rst_out` is high in the clock `rst_in` is high, stays high for `stages` clocks after the last
such clock, and then is low.  Structure: the only combinational cell is the inverter of the
last stage; every flop is reset directly by `rst_in`; `rst_in` is read by reset pins only; the
release is seen only through the chain.

## Defined but unused

- `clk` carries no data.
- There is no "reset done" output other than `rst_out` itself.

## Timing

`rst_out` rises without a clock edge.  After `rst_in` falls it stays high until the `stages`-th
rising edge, and falls with that edge.

## Reset state

Every stage 0 (nothing released), `rst_out` high.  Before the first `rst_in` pulse the stages are
arbitrary.

## Use

`rst_out` is a flip-flop output, so it may not drive an asynchronous pin **inside** a netlist
checked with the kit's cut model (VER18 3.5, `HW01`).  Place the brick in a wrapper around the
checked chip.  The connection is then an assumption of that chip, not a checked obligation.

## Provenance

builder: `hnl-bricks-io::reset_sync_module`, written for B9: a chain of `DFF_R` and one `NOT`
model: `brick-models/src/models/reset_sync.rs`, written for B9 as a filling shift register
(`BvDomain`) and as one integer (native)

No historical simulator models a reset synchroniser, so the third oracle of ING05 2.7 is the
closed form `released` over a recorded `rst_in` history, checked against the machine over every
history of `2 * stages + 3` clocks for 2, 3 and 4 stages.  Builder and model were written in the
same author session.

## Evidence

Rows `reset`, `miter` (`checked`) and `exhaustive`; the structural lint run inside `prove`.  The
assert between clock edges is `tested` in the cycle simulator (`hnl-bricks-io`).  The external vote
(`hnl-verilog-votes`) shows the emitted Verilog agrees with the netlist's own reference at such
events; its gold model is derived from the netlist, so it says nothing about intent.  Neither is a
receipt row.

## Named sabotage

Model sabotage, each rejected in every registered set by a counterexample:

- `release-async`: `rst_out` is `rst_in`.
- `stage-short`: the output is taken one stage early.
- `polarity-inverted`: `rst_in` is read active low.
- `assert-sync`: the assert waits for a clock edge.
- `reset-missing`: `rst_in` is ignored.

Netlist sabotage (`brick-proofs/tests/test_reset_sync.rs`), each rejected by the structural lint and
(except the last one listed after this list) by the model: release combinational; the chain set asynchronously on release; a stage
missing (end or middle); reset pins inverted; reset turned into set; output inverter missing;
assert missing the first or last flop; chain fed with 0; the release gated by the input; assert made
synchronous.

**One mutant only the lint rejects:** the assert missing a *middle* flop.  In whole clocks the
step claim cannot tell it from the right netlist (the middle flop takes 0 from its predecessor by
the edge, and the last flop is reset anyway), although in a real circuit a reset pulse shorter than
a clock would not clear it.  This is why the structural lint is part of the evidence.
The full single-cell sweep belongs to slice K4 and is `pending (K4)`.
