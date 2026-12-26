## Unreleased

### Security

- **Breaking:** decoding is strict (CMP00 r3, KILN22 slice 3). A truncated stream, a short header, trailing bytes, an offset of 0 with a length, before the start of the output or above 4096, and a literal with a non-zero offset now throw. Before, they gave empty or partial output, or were accepted.
- **Breaking:** every failure is an `Lz77Error` with one of the nine codes of `lz77.warrant` and a fixed message that holds nothing from the input. `deserialiseTokens` of fewer than 4 bytes now throws `MALFORMED_HEADER` instead of returning `[]`.
- **Breaking:** `encode` and `compress` refuse `windowSize` outside 1..4096, `maxMatch` outside 0..255 and `minMatch` outside 1..255, and `serialiseTokens` refuses a field that does not fit, instead of truncating it (before, `maxMatch` above 255 silently corrupted data).
- **Breaking:** budgets with defaults: `maxInputBytes` 4 MiB for `encode` and `compress`, `maxOutputBytes` 64 MiB (seed included) for `decode` and `decompress`, `maxTokens` 4,194,304 for `decompress` and `deserialiseTokens`, judged before any token object exists.
- `decode` checks and sizes everything, then allocates one buffer of exactly that size.
- New export: `Lz77Error` and the `Lz77ErrorCode` type. `decodedSize`, `decodeWithAllocator` and `encodeCounted` are test seams in `src/lz77.ts`, not in the package index.

- `decode` and `serialiseTokens` read the caller's list and each token field once, so getters or a custom iterator cannot change a value after it is checked. `serialiseTokens` checks the list length against `maxTokens` (new optional argument, default 4,194,304) before allocating. Look-alike or detached byte arrays are `INVALID_PARAMETER`, and a lying `length` override is ignored. `encode` no longer searches when `maxMatch < minMatch`. `fillOutput` is a further test seam.

### Added

- `tests/hardening.test.ts`, `required_capabilities.json` (no capabilities), and the Kiln declarations for both.
