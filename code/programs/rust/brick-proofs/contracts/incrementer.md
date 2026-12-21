# Contract: `incrementer` (v1)

contract: pending

The module `incrementer_w<w>` of `hnl-bricks-comb`, used through `incrementer_inst`.  Registered parameter sets: `width=8` (the real instance) and `width=2` (its enumerable twin).  The contract text is `pending`
until the Warrant evaluator (VER04w slice 4) lands and `contracts/incrementer.warrant` can be written
(ING05 2.11, K6).

## Assumes

Nothing about the inputs: every `a[w]` and `cin` (one bit) is allowed.  The block is combinational; there is no clock, no reset and no
state.

## Guarantees

With `total = a + cin` as integers:

```
sum  = total mod 2^w   (w bits)
cout = total >> w      (1 bit: 1 exactly when a is all ones and cin is 1)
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
model: `brick-models/src/models/incrementer.rs`, written for B1a (#21576) from the statement above; it does not call or restate the builder

The netlist is a chain of half adders (`xor`, `and` per bit); the model is written in a different style on purpose: the `BvDomain` model subtracts a negated carry-in, `a - (0 - cin)` in `w + 1` bits (a plain addition made the miter collapse to a constant), and the native model is one `u64` addition.  The
enumeration compares the two model spellings on every input of the enumerable sets (the number of
cases is 2^(w+1)); the miter compares the `BvDomain` model with the netlist.

## Named sabotage

Model sabotage (a deliberately wrong model, rejected against the unmutated netlist):

- `carry-in-ignored`: the model always adds one.
- `carry-out-dropped`: the model's `cout` is always 0.

The full single-cell sweep (every catalogue edit of every registered instance, real and twin, run
through every claim) is `conform` row 5c, which runs it and gates it.  The named design sabotage of
the netlist is still `pending` (row 5d).
