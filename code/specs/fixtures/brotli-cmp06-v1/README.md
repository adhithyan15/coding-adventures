# brotli-cmp06-v1

Language-neutral conformance corpus for the bounded CMP06 Brotli wire format
(`code/specs/CMP06-brotli.md`).

> **Scope**: CMP06 is the CodingAdventures educational Brotli-style codec
> (4 literal context buckets, 64 insert-and-copy codes with sentinel `63`,
> 32 distance codes `0..31`, 65535-byte sliding window, LSB-first packed
> bitstream). It is **not** RFC 7932 (no static dictionary or metablocks).

## Wire Contract Adjudication

- **Header (10 bytes)**: big-endian `uint32 original_length`, followed by
  `uint8` counts for `icc` (`1..64`), `dist` (`0..32`), and literal context
  buckets `0..3` (`0..255` each). Inputs that would require `256` distinct
  literal bytes in a single context bucket MUST fail with `literalTableOverflow`
  rather than truncating the header count byte.
- **Tables**:
  - ICC (`icc_count * 2` bytes): `[symbol: uint8 (0..63), code_len: uint8 (1..32)]`.
  - Distance (`dist_count * 2` bytes): `[symbol: uint8 (0..31), code_len: uint8 (1..32)]`.
    Out-of-spec symbol `32` (legacy Rust dialect) MUST fail with `invalidTable`.
  - Literals (`ctx{n}_count * 3` bytes): `[symbol: uint16 BE (0..255), code_len: uint8 (1..32)]`.
  - Every table must be strictly sorted by `(code_len ASC, symbol ASC)` with no
    duplicates and non-oversubscribed Kraft sum (`sum 2^(maxLen - len) <= 2^maxLen`).
- **Stream Order & Trailing Checks**:
  - Regular commands (`ICC in 0..62`, `copy_length >= 4`):
    `[ICC] [insert_extras LSB] [copy_extras LSB] [insert_length literals] [dist] [dist_extras LSB]`.
  - End-of-data sentinel `ICC = 63` MUST be decoded even when
    `emitted == original_length` after the final copy command, followed by
    `original_length - emitted` context-coded trailing flush literals.
  - Remaining unread bits after sentinel + flush literals must be `< 8` and
    all `0` (otherwise `trailingData`).
- **Pre-allocation Limit**:
  - Decompression MUST reject `original_length > max_decompressed_bytes` with
    `outputLimitExceeded` before allocating the output history buffer.
- **Empty Frame (13 bytes)**:
  `000000000100000000003f0100`.

## Files

- `schema.json`: JSON Schema (draft 2020-12) for `cases.json`.
- `cases.json`: 41 hex-exact conformance vectors across `byte_exact_wire` (10),
  `roundtrip` (4), and `malformed_and_bounds` (27).
- `CHANGELOG.d/`: CI-S20 sharded changelog.
