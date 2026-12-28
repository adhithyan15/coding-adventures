### LZ77 contract and CMP00 r2: one strict decoder

- Adds `code/specs/contracts/lz77/`: `lz77.warrant`, the machine-readable contract for CMP00,
  and a README on how an implementation binds to it.
- CMP00 r2: truncation, an offset before the start of the output or beyond the 4096-byte window,
  a non-zero literal offset, trailing bytes, bad tokens and parameters, and exceeding the input,
  output or token budget are numbered typed errors; no operation returns partial output. Fixes test
  vector 5, the token size (4 bytes) and invariant 3.
- No implementation changes here: the existing ports, `typescript/lz77` included, do not yet
  meet r2.
