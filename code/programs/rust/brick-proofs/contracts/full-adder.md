# Contract: `full-adder` (v1)

contract: pending

The module `full_adder` of `hnl-bricks-comb`, used by a chip through `full_adder_inst`.  Registered parameter sets: one set, `form=instance` (the shared module `full_adder`, role real; the brick declares it has no size parameter, so it has no twin and the set itself is enumerated over the full domain).  The contract text is `pending`
until the Warrant evaluator (VER04w slice 4) lands and `contracts/full-adder.warrant` can be written
(ING05 2.11, K6).

The key `form=instance` is a fixed placeholder: the parameter grammar refuses an empty string, and this block has no size to parameterise, so the one registered set carries a constant key and value.

## Assumes

Nothing about the inputs: every combination of `a`, `b` and `cin` (one bit each) is allowed.  The block is combinational; there is no clock, no reset and no
state.

## Guarantees

With `total = a + b + cin` as integers (0 to 3):

```
sum  = total mod 2   (1 bit)
cout = total >> 1    (1 bit)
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
model: `brick-models/src/models/full_adder.rs`, written for B1a (#21576) from the statement above; it does not call or restate the builder

The netlist is `xor`, `xor`, `and`, `and`, `or`; the model is written in a different style on purpose: the `BvDomain` model adds three zero-extended bits as two-bit numbers, and the native model counts the ones among the three inputs.  The
enumeration compares the two model spellings on every input of the enumerable sets (the number of
cases is 8); the miter compares the `BvDomain` model with the netlist.

Independence here is at source level plus the native enumeration: the `BvDomain` operations the model uses are themselves encoded with the same kind of recipe as the netlist (an add-invert chain), so at the CNF level the model and the netlist are not unrelated circuits; what is independent is that no model file names or restates the builder, and that the native plain-integer form is compared with the netlist on every input.

## Named sabotage

Model sabotage (a deliberately wrong model, rejected against the unmutated netlist):

- `carry-in-inverted`: the model adds `1 - cin`.
- `carry-out-dropped`: the model's `cout` is always 0.

The full single-cell sweep (every catalogue edit of every registered instance, real and twin, run
through every claim) is `conform` row 5c, which runs it and gates it.  The named design sabotage of
the netlist is still `pending` (row 5d).
