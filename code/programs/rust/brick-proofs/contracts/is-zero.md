# Contract: `is-zero` (v1)

contract: pending

The module `is_zero_w<w>` of `hnl-bricks-comb`, used through `is_zero_inst`.  Registered parameter sets: `width=8` (the real instance) and `width=5` (its enumerable twin, wide enough to take the same NOR path as the real instance).  The contract text is `pending`
until the Warrant evaluator (VER04w slice 4) lands and `contracts/is-zero.warrant` can be written
(ING05 2.11, K6).

## Assumes

Nothing about the inputs: every `a[w]` is allowed.  The block is combinational; there is no clock, no reset and no
state.

## Guarantees

For every input, `z = 1` exactly when `a == 0` as an integer.

## Defined but unused

None: every input combination is defined and observable.

## Timing

Zero clocks: the outputs are a function of the current inputs.  Propagation delay is not modelled
(the netlist is a logic function, not a timing model).

## Reset state

Not applicable: the brick has no state.

## Provenance

builder: `hnl-bricks-comb` (moved whole from `hnl-builder::datapath` by K2, #21592), the module form
model: `brick-models/src/models/is_zero.rs`, written for B1a (#21576) from the statement above; it does not call or restate the builder

The netlist is a NOR of all the bits; the model is written in a different style on purpose: the `BvDomain` model asks whether `a < 1`, and the native model is the integer `== 0`.  The
enumeration compares the two model spellings on every input of the enumerable sets (the number of
cases is 2^w); the miter compares the `BvDomain` model with the netlist.

## Named sabotage

Model sabotage (a deliberately wrong model, rejected against the unmutated netlist):

- `inverted`: the model's `z` is inverted.
- `top-bit-ignored`: the model looks at the low `w - 1` bits only.

The full single-cell sweep (every catalogue edit of every registered instance, real and twin, run
through every claim) is `conform` row 5c, which runs it and gates it.  The named design sabotage of
the netlist is still `pending` (row 5d).
