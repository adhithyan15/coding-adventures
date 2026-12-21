# Contract: `subtractor` (v1)

contract: pending

The module `subtractor_w<w>` of `hnl-bricks-comb`, used through `subtractor_inst`.  Registered parameter sets: `width=8` (the real instance) and `width=2` (its enumerable twin).  The contract text is `pending`
until the Warrant evaluator (VER04w slice 4) lands and `contracts/subtractor.warrant` can be written
(ING05 2.11, K6).

## Assumes

Nothing about the inputs: every `a[w]`, `b[w]` and `bin` (one bit) is allowed.  The block is combinational; there is no clock, no reset and no
state.

## Guarantees

For every input:

```
diff = (a - b - bin) mod 2^w   (w bits)
bout = 1 exactly when a < b + bin   (the subtraction had to borrow)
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
model: `brick-models/src/models/subtractor.rs`, written for B1a (#21576) from the statement above; it does not call or restate the builder

The netlist is an add-invert chain: `b` and `bin` inverted into a ripple adder, `bout` the inverted carry; the model is written in a different style on purpose: the `BvDomain` model subtracts directly and compares `a` with `b + bin` in `w + 1` bits, and the native model is `wrapping_sub` twice and an integer comparison.  The
enumeration compares the two model spellings on every input of the enumerable sets (the number of
cases is 2^(2w+1)); the miter compares the `BvDomain` model with the netlist.

Independence here is at source level plus the native enumeration: the `BvDomain` operations the model uses are themselves encoded with the same kind of recipe as the netlist (an add-invert chain), so at the CNF level the model and the netlist are not unrelated circuits; what is independent is that no model file names or restates the builder, and that the native plain-integer form is compared with the netlist on every input.

## Named sabotage

Model sabotage (a deliberately wrong model, rejected against the unmutated netlist):

- `borrow-in-ignored`: the model treats `bin` as 0.
- `borrow-out-inverted`: the model's `bout` is inverted.

The full single-cell sweep (every catalogue edit of every registered instance, real and twin, run
through every claim) is `conform` row 5c, which runs it and gates it.  The named design sabotage of
the netlist is still `pending` (row 5d).
