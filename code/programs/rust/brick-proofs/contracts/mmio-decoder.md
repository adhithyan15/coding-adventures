# Contract: `mmio-decoder` (v1)

contract: pending

The address decoder of memory-mapped devices, in its **module (instance) form**, the module
`mmio_decoder_a<a>_n<n>_<12 hex>` of `hnl-bricks-bus`, used by a chip through `addr_decoder_inst`
with `DecoderKind::Mmio`.  Every record is a range of `size = 2^k` addresses starting at a multiple
of `size`; `addr_w` is 1 to 16.

Registered parameter sets: the real instance `addr_w=16` with five ranges and the twin `addr_w=4`
with three, tables written in `src/bricks/mmio_decoder.rs`.  `table=` is the digest of the table (ING05 2.3).

## Assumes

Nothing about the inputs: every address and both values of `en` are defined.  Two-valued signals.

## Guarantees

For every `addr` and `en`, with `i` the `select` number of a record:

```
sel[i] = en AND (base_i <= addr <= base_i + size_i - 1)
hit    = OR of all sel
```

So at most one `sel` is high.  The `select` values of a table of `n` records must be exactly
`0..n-1`, with exactly one table record per select line.

## Defined but unused

- An address of no record: `sel = 0`, `hit = 0`.
- `en = 0`: `sel = 0`, `hit = 0`.

## Timing

Combinational: no clock.  No delay figure is stated or checked.

## Reset state

None: there is no state.

## Provenance

builder: `hnl-bricks-bus::addr_decoder_module`, written for B5: one AND of `en` and the address bits
above the range size (inverted where the base has a 0) per line, `hit` an OR of the lines
model: `brick-models/src/models/table_decode.rs` (with `mmio_decoder.rs`), written for B5 as
interval comparisons (`BvDomain`) and a sorted-interval binary search (native)

Builder and model were written in the same author session, so the independence rests on the styles
(AND of bits against numeric comparison).  There is no Verilog vote yet (slice K5 corpus): pending.

## Evidence

Three claims over one netlist, each with a `miter` row (`checked`: SAT with the DRAT check) and an
`exhaustive` row (every address, both values of `en`, both sets): total and exact, at most one
`sel` (`disjoint`), `hit == OR(sel)` (`hit`).

The last two are equivalences with a model in which the property holds by construction; an
equivalence compares every output, so the three claims catch the same netlist defects.  The tests
(`tests/test_decoders.rs`) also check disjointness and `hit == OR(sel)` on the netlist directly,
on every address.

## Named sabotage

Model sabotage, each rejected by all three claims in every registered set by a counterexample:

- `range-end-off-by-one`: line 0 loses the last address of its range.
- `enable-ignored`: `en` is not looked at.
- `hit-from-wrong-subset`: `hit` forgets the last line.
- `shared-decode`: line 1 also answers for line 0's addresses.

Netlist mutants (two lines sharing one decode, a dropped `en`, a dropped `hit` term) are rejected in
`tests/test_decoders.rs`.  The builder refuses an overlapping, misaligned, out-of-range or
ill-numbered table with a typed `DecoderError`: a test, not a claim.  The full single-cell sweep
belongs to slice K4 and is `pending (K4)`.
