# Contract: `decrementer` (v1)

contract: pending

The module `decrementer_w<w>` of `hnl-bricks-comb`, used through `decrementer_inst`.  Registered parameter sets: `width=8` (the real instance) and `width=2` (its enumerable twin).  The contract text is `pending`
until the Warrant evaluator (VER04w slice 4) lands and `contracts/decrementer.warrant` can be written
(ING05 2.11, K6).

## Assumes

Nothing about the inputs: every `a[w]` and `bin` (one bit) is allowed.  The block is combinational; there is no clock, no reset and no
state.

## Guarantees

For every input:

```
diff = (a - bin) mod 2^w   (w bits)
bout = 1 exactly when a < bin   (the subtraction wrapped)
```

## Defined but unused

None: every input combination is defined and observable.

## Timing

Zero clocks: the outputs are a function of the current inputs.  Propagation delay is not modelled
(the netlist is a logic function, not a timing model).

## Reset state

Not applicable: the brick has no state.

## Provenance

builder: `hnl-bricks-comb` (moved whole from `hnl-builder::datapath` by K2, #21592), the module form
model: `brick-models/src/models/decrementer.rs`, written for B1a (#21576) from the statement above; it does not call or restate the builder

The netlist is a borrow rippling through the zero bits (`xor`, `not`, `and` per bit); the model is written in a different style on purpose: the `BvDomain` model subtracts the zero-extended borrow-in and finds the borrow-out with an unsigned comparison, and the native model is `wrapping_sub` and an integer comparison.  The
enumeration compares the two model spellings on every input of the enumerable sets (the number of
cases is 2^(w+1)); the miter compares the `BvDomain` model with the netlist.

## Named sabotage

Model sabotage (a deliberately wrong model, rejected against the unmutated netlist):

- `borrow-in-ignored`: the model always subtracts one.
- `borrow-out-dropped`: the model's `bout` is always 0.

The full single-cell sweep (every catalogue edit of every registered instance, real and twin, run
through every claim) is `conform` row 5c, which runs it and gates it.  The named design sabotage of
the netlist is still `pending` (row 5d).
