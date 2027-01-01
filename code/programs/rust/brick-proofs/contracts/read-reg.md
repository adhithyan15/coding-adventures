# Contract: `read-reg` (v1)

contract: pending

The register of a synchronous read: `width` flip-flops with an enable and asynchronous reset, in
its **module (instance) form**, the module `read_reg_w<w>` of `hnl-bricks-mem`, used by a chip
through `read_reg_inst`.  It is the only brick of the cut family (`rom-cut.md`).

Registered parameter sets: the real instance `width=8` and the enumerable twin `width=3`.

## Assumes

Nothing about the inputs: `rst`, `en` and `d` may take any value on any clock.  A single
rising-edge `clk`, two-valued signals and ideal flip-flops (`gate.sequential.ideal-dff`).

## Guarantees

From **every** state:

```
shown = rst ? 0 : q            (on port q)
q'    = rst ? 0 : (en ? d : q)
```

So `q` is the word presented at the last enabled edge since reset, or 0.

## Defined but unused

- `clk` is the clock and carries no data.

## Timing

A word presented before edge k with `en = 1` appears on `q` after edge k, not before.  `rst` is
asynchronous: with `rst = 1` `q` already shows 0.

## Reset state

`q = 0`.  The `reset` row checks that from any state a clock with `rst = 1` reaches 0.

## Provenance

builder: `hnl-bricks-mem::read_reg_module`, written for B2: the `register` of `hnl-bricks-mem`
(a 2:1 mux in front of `DFF_R`)
model: `brick-models/src/models/read_reg.rs`, written for B2 as exclusive-or toggling
(`BvDomain`), a `match` on the controls (native) and a remembering object (`ReadRegCell`)

Builder and model were written in the same author session, so the independence rests on the styles
alone; there is no historical oracle for this register.

## Evidence

Rows `reset` (`checked`), `miter` (`checked`: SAT miter with the DRAT check, from every state) and
`exhaustive` (every state and input, both sets).

## Named sabotage

Model sabotage, each rejected in every registered set by a counterexample:

- `enable-ignored`: captures on every edge.
- `reset-missing`: `rst` is ignored.
- `read-through`: `q` shows `d` while enabled.

`captures-one-clock-late` (ING05 4.1) needs a second register, so it is a netlist mutant in
`tests/test_rom.rs`, rejected by co-simulation with `ReadRegCell` (`tested`).

The full single-cell sweep belongs to slice K4 and is `pending (K4)`.
