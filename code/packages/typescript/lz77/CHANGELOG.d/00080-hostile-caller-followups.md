## Unreleased

### Security

- `serialiseTokens` checks that the list's `length` is a count before comparing or using it (only a `Proxy` can report otherwise). Such a list is `INVALID_PARAMETER`; before, it gave a `RangeError`, or with a changing `valueOf` asked for about 4 GiB.
- A byte view left out of bounds by shrinking a resizable `ArrayBuffer` is `INVALID_PARAMETER`. Before, it was read as empty: `compress` returned a valid empty stream and `decode` dropped the seed.
- `decode` copies the seed before it reads the first token, so a token getter that detaches, shrinks or overwrites the seed's buffer no longer causes a `TypeError` or changes the output.
- `serialiseTokens` refuses a list longer than 4,294,967,295 as `TOKEN_LIMIT_EXCEEDED` whatever `maxTokens` says. Before, it raised a `RangeError`, or on a host with room could write a wrapped token count.
- `decode` stores a token only after the size check has accepted it, and never has room for more tokens than `maxOutputBytes` minus the seed's length. A refused input could make it hold 8 times the budget.
- Code run by a token getter can no longer change what `decode` writes by replacing the typed-array iterator, `subarray`, `set`, `length`, `Math.floor` or the typed-array constructors.

### Changed

- A failed internal self-check in the decoder's second pass throws a plain `Error` starting `lz77 internal error`, not `Lz77Error` `OUTPUT_LIMIT_EXCEEDED`. No public call can reach it.
- The test seams `fillOutput` (now takes a `Uint32Array`), `decodeWithAllocator` (optional `Scratch`) and the new `serialiseWithAllocator` are not in the package index.
- `decode` keeps its private copy of the tokens in a `Uint32Array` that doubles as it fills. Decoding 67,108,863 literals now adds about 290 MiB of peak memory instead of about 1,750 MiB.
- `lz77.warrant`: `serialise` returns a `Result`, and the new `serialise_with` states the token budget.
