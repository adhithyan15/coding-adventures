## Unreleased

### Security

- `serialiseTokens` checks that the list's `length` is a count before comparing or using it (only a `Proxy` can report otherwise). Such a list is `INVALID_PARAMETER`; before, it gave a `RangeError`, or with a changing `valueOf` asked for about 4 GiB.
- A byte view left out of bounds by shrinking a resizable `ArrayBuffer` is `INVALID_PARAMETER`. Before, it was read as empty: `compress` returned a valid empty stream and `decode` dropped the seed.
- `decode` copies the seed before it reads the first token, so a token getter that detaches, shrinks or overwrites the seed's buffer no longer causes a `TypeError` or changes the output.

### Changed

- A failed internal self-check in the decoder's second pass throws a plain `Error` starting `lz77 internal error`, not `Lz77Error` `OUTPUT_LIMIT_EXCEEDED`. No public call can reach it.
- `decode` keeps its private copy of the tokens in a `Uint32Array` that doubles as it fills. Decoding 67,108,863 literals now adds about 290 MiB of peak memory instead of about 1,750 MiB.
- `lz77.warrant`: `serialise` returns a `Result`, and the new `serialise_with` states the token budget.
