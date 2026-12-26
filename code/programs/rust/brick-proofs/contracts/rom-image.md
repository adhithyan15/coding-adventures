# Contract: `rom-image` (v1)

contract: pending

A ROM built from our own gates, its contents a parameter, in its **module (instance) form**, the
module `rom_image_a<a>_d<d>_async_<12 hex>` of `hnl-bricks-mem`, used by a chip through
`rom_image_inst`.  It is not a cut: the contents are part of what is checked.  An external memory
is the `rom-cut` contract (`rom-cut.md`).

Registered parameter sets: the real instance `addr_w=8;data_w=8` (240 listed words) and the twin
`addr_w=3;data_w=4` (6 listed words), both `read=async`, each with the fixed image written in
`src/bricks/rom_image.rs`.  The `image=` parameter is the digest of that image (ING05 2.3).
`read=sync1` is built and simulated by `hnl-bricks-mem` but **not** registered, so it has no claim
and cannot be cited.

## Assumes

Nothing about the inputs: every address is defined.  Two-valued signals.

## Guarantees

For every address `a` in `0 .. 2^addr_w`:

```
data = image[a]     if a < number of listed words
data = 0            otherwise
```

## Defined but unused

- Nothing: all `2^addr_w` addresses have a defined word.

## Timing

Combinational: no clock.  `data` follows `addr` after the logic settles; no delay figure is stated
or checked.

## Reset state

None: there is no state.

## Provenance

builder: `hnl-bricks-mem::rom_image_module`, written for B2: a shared `MUX2` decision diagram
along the address bits
model: `brick-models/src/models/rom_image.rs` with `rom_model.rs`, written for B2 as one address
comparator per word (`BvDomain`) and an array read (native)

Builder and model were written in the same author session, so the independence rests on the styles
and on the Verilog vote: `hnl-verilog-votes` compares the emitted netlist with a Verilog `case`
table written from the image (`results/rom_image_a8_d8_async_*.json`).  A vote is not a claim.

## Evidence

Rows `miter` (`checked`: SAT miter with the DRAT check) and `exhaustive` (every address, both
sets).

## Named sabotage

Model sabotage, each rejected in every registered set by a counterexample:

- `one-word-changed`: one image word has its lowest bit flipped.
- `top-address-bit-ignored`: the upper half of the address space mirrors the lower.
- `unlisted-word-reads-one`: an address past the listed words reads 1.

Two images that differ in one word must give different module names: a test
(`tests/test_rom.rs`), not a model.  The full single-cell sweep belongs to slice K4 and is
`pending (K4)`.
