# Contract: `decoder` (v1)

contract: pending

The module `decoder_s<bits>` of `hnl-bricks-comb`, used through `decoder_inst`.  Registered parameter sets: `bits=4` (the real instance) and `bits=2` (its enumerable twin).  The contract text is `pending`
until the Warrant evaluator (VER04w slice 4) lands and `contracts/decoder.warrant` can be written
(ING05 2.11, K6).

## Assumes

Nothing about the inputs: every `sel[bits]` and `en` is allowed.  The block is combinational; there is no clock, no reset and no
state.

## Guarantees

For every input and every `i` below `2^bits`, output bit `y[i] = 1` exactly when `en = 1` and `sel == i` as an integer; so at most one output is raised and none when `en = 0`.

## Defined but unused

None: every input combination is defined and observable.

## Timing

Zero clocks: the outputs are a function of the current inputs.  Propagation delay is not modelled
(the netlist is a logic function, not a timing model).

## Reset state

Not applicable: the brick has no state.

## Provenance

builder: `hnl-bricks-comb` (moved whole from `hnl-builder::datapath` by K2, #21592), the module form
model: `brick-models/src/models/decoder.rs`, written for B1a (#21576) from the statement above; it does not call or restate the builder

The netlist is for each output, an AND of the select bits (true or inverted) and the enable; the model is written in a different style on purpose: the `BvDomain` model says output `i` is `sel < i + 1` and not `sel < i` (two unsigned comparisons; an equality test made the miter collapse to a constant), ANDed with the enable, and the native model is `en << sel`.  The
enumeration compares the two model spellings on every input of the enumerable sets (the number of
cases is 2^(bits+1)); the miter compares the `BvDomain` model with the netlist.

## Named sabotage

Model sabotage (a deliberately wrong model, rejected against the unmutated netlist):

- `enable-ignored`: the model treats `en` as 1.
- `outputs-reversed`: output `i` answers for select number `2^bits - 1 - i`.

The full single-cell sweep (every catalogue edit of every registered instance, real and twin, run
through every claim) is `conform` row 5c, which runs it and gates it.  The named design sabotage of
the netlist is still `pending` (row 5d).
