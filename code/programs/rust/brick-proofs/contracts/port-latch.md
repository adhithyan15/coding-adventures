# Contract: `port-latch` (v1)

contract: pending

An output port: a `width`-bit register with a write enable and asynchronous reset, in its **module
(instance) form**, the module `port_latch_w<w>_r<readback>` of `hnl-bricks-io`, used by a chip
through `port_latch_inst`.

Registered parameter sets: the real instance `readback=1;width=4` (the MCS-4 ROM and RAM output
ports) and the enumerable twin `readback=1;width=3`.  `readback=0` is built and simulated by
`hnl-bricks-io` but is **not** registered, so it has no claim and cannot be cited.

## Assumes

Nothing about the inputs: `rst`, `we` and `d` may take any value on any clock.  A single
rising-edge `clk`, two-valued signals and ideal flip-flops (`gate.sequential.ideal-dff`).

## Guarantees

From **every** state:

```
shown = rst ? 0 : q            (on port q, and on rd when readback)
q'    = rst ? 0 : (we ? d : q)
```

So the output follows the last write and is 0 after reset.  `rd` reads the latch, never a pin.

## Defined but unused

- `clk` is the clock and carries no data.
- There is no behaviour for partial writes: all `width` bits are written together.

## Timing

A write presented before edge k appears on `q` after edge k.  `rst` is asynchronous: with `rst = 1`
`q` already shows 0.

## Reset state

`q = 0`.  The `reset` row checks that from any state a clock with `rst = 1` reaches 0.

## Provenance

builder: `hnl-bricks-io::port_latch_module`, written for B4: the `register` of `hnl-bricks-mem`
(a 2:1 mux in front of `DFF_R`)
model: `brick-models/src/models/port_latch.rs`, written for B4 as AND/OR gating with a replicated
enable (`BvDomain`), a plain-integer `if` chain (native) and a remembering object (`LatchCell`)

Builder and model were written in the same author session, so the independence rests on the styles
and on the historical oracle: `brick-proofs/tests/test_ports_4004.rs` replays `intel4004-simulator`
runs of `WRR`, `RDR` and `WMP` against this netlist (`tested`).

## Evidence

Rows `reset` (`checked`), `miter` (`checked`: SAT miter with the DRAT check, from every state) and
`exhaustive` (every state and input, both sets).

## Named sabotage

Model sabotage, each rejected in every registered set by a counterexample:

- `write-enable-inverted`: writes when `we` is 0.
- `reset-missing`: `rst` is ignored.
- `readback-returns-input`: `rd` shows `d`, not the latch.

The full single-cell sweep and netlist sabotage belong to slice K4 and are `pending (K4)`.
