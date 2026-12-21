# Contract: `mux-tree` (v1)

contract: pending

The module `mux_tree_n<n>_w<w>` of `hnl-bricks-comb`, used through `mux_tree_inst`.  Registered parameter sets: `n=8;w=4` (the real instance, 35 input bits, SAT only) and `n=4;w=2` (its enumerable twin, 10 input bits).  The contract text is `pending`
until the Warrant evaluator (VER04w slice 4) lands and `contracts/mux-tree.warrant` can be written
(ING05 2.11, K6).

## Assumes

Nothing about the inputs: every `d0 .. d{n-1}` (`w` bits each) and every `sel` (`log2 n` bits) is allowed; `n` is a power of two so every select number names an input.  The block is combinational; there is no clock, no reset and no
state.

## Guarantees

For every input, `y = d[sel]` (the data input the select number names).  For `n` that is not a power of two the builder documents that a larger select "clamps to the last input"; the tree does not do that for every `n` (for `n = 6`, select 6 picks input 4), so this brick registers powers of two only and makes no claim about it.

## Defined but unused

None: every input combination is defined and observable.

## Timing

Zero clocks: the outputs are a function of the current inputs.  Propagation delay is not modelled
(the netlist is a logic function, not a timing model).

## Reset state

Not applicable: the brick has no state.

## Provenance

builder: `hnl-bricks-comb` (moved whole from `hnl-builder::datapath` by K2, #21592), the module form
model: `brick-models/src/models/mux_tree.rs`, written for B1a (#21576) from the statement above; it does not call or restate the builder

The netlist is a binary tree of `MUX2` cells, one select bit per level; the model is written in a different style on purpose: the `BvDomain` model is a chain of "is the select number i?" tests, and the native model indexes the list of inputs.  The
enumeration compares the two model spellings on every input of the enumerable sets (the number of
cases is 2^(n*w + log2 n) (twin only)); the miter compares the `BvDomain` model with the netlist.

## Named sabotage

Model sabotage (a deliberately wrong model, rejected against the unmutated netlist):

- `select-reversed`: the model reads the select number backwards (input `n - 1 - sel`).
- `first-always`: the model always chooses `d0`.

The full single-cell sweep (every catalogue edit of every registered instance, real and twin, run
through every claim) is `conform` row 5c, which runs it and gates it.  The named design sabotage of
the netlist is still `pending` (row 5d).
