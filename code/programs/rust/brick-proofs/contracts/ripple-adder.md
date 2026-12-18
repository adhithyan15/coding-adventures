# Contract: `ripple-adder` (v1)

contract: pending

A `w`-bit ripple-carry adder in its **module (instance) form**: the module
`ripple_adder_w<w>` of `hnl-bricks-comb`, used by a chip through `ripple_adder_inst`.
Registered parameter sets: `width=4` (the real instance) and `width=2` (its enumerable
twin).  The contract text is `pending` until the Warrant evaluator (VER04w slice 4) lands
and `contracts/ripple-adder.warrant` can be written (ING05 2.11, K6).

## Assumes

Nothing about the inputs: every combination of `a[w]`, `b[w]` and `cin` is allowed.  The
block is combinational; there is no clock, no reset and no state.

## Guarantees

For every input, with `total = a + b + cin` as integers:

```
sum  = total mod 2^w          (w bits)
cout = total >> w             (1 bit: the carry out of bit w-1)
```

In Warrant `Bits<N>` form (to be checked once the evaluator exists):

```
model add_c(a: Bits<w>, b: Bits<w>, cin: Bool) -> Bits<w+1> = zext<w+1>(a) + zext<w+1>(b) + zext<w+1>(cin)
```

## Defined but unused

None: all `2^(2w+1)` input combinations are defined and observable.

## Timing

Zero clocks: the outputs are a function of the current inputs.  Propagation delay is not
modelled (the netlist is a logic function, not a timing model).

## Reset state

Not applicable: the brick has no state.

## Provenance

builder: `hnl-bricks-comb::ripple_adder_module`, moved whole from `hnl-builder::datapath` by K2 (#21592)
model: `brick-models/src/models/ripple_adder.rs`, written for K3 as a subtractor-based `BvDomain` form plus a plain-integer form

The two are written in different styles on purpose: the netlist is a chain of full adders
(`xor`, `xor`, `and`, `and`, `or` per bit), the `BvDomain` model computes `a - (0 - b) + cin`,
and the native model is one `u64` addition.  The enumeration compares the last two on every
input; the miter compares the first two.

## Named sabotage

Model sabotage (a deliberately wrong model, rejected against the unmutated netlist):

- `carry-in-inverted`: the model adds `1 - cin`.
- `carry-out-dropped`: the model's `cout` is always 0.

The full single-cell sweep (every catalogue edit of every registered instance, real and twin, run
through every claim) is `conform` row 5c, which runs it and gates it. The named design sabotage of
the netlist (a carry dropped at bit `k`, ...) is still `pending` (row 5d).
