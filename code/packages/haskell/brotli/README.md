# brotli (Haskell — CMP06)

Pure, bounded, deterministic Haskell implementation of the CodingAdventures
CMP06 Brotli wire format (`code/specs/CMP06-brotli.md`) using only GHC boot
libraries (`base`, `array`, `bytestring`, `containers`) with
`capabilities: []`.

> **Note**: CMP06 is the educational CodingAdventures codec (4 context buckets,
> 64 ICC codes with sentinel `63`, 32 distance codes `0..31`, 65535-byte
> sliding window, LSB-first bitstream), **not** RFC 7932.

## Public API

- `compress :: ByteString -> Either BrotliError ByteString`
- `decompress :: ByteString -> Either BrotliError ByteString`
- `decompressBounded :: Int -> ByteString -> Either BrotliError ByteString`

## 5-Class Security Showcase

1. **CWE-400 (Decompression Bomb / Resource Exhaustion)**: `original_length` is
   compared against `maxDecompressedBytes` (default `16 MiB`) *before*
   allocating the `STUArray` output buffer; `compress` rejects inputs larger
   than `maxCompressInputBytes` (`16 MiB`). Sliding history lookups are `O(1)`
   via `STUArray` (never `O(N)` list indexing).
2. **CWE-190 / CWE-197 (Integer Overflow & Truncation)**: `uint32` header
   lengths and command `insert + copy` sums are checked against remaining
   capacity without wraparound; inputs requiring `256` distinct literal bytes
   in any single context bucket fail explicitly with `LiteralTableOverflowError`
   instead of silently truncating the `uint8` header count.
3. **CWE-20 (Malformed Framing & Dialect Rejection)**: Strict canonical table
   validation enforces entry count bounds (`icc: 1..64`, `dist: 0..32`,
   `ctx: 0..255`), symbol ranges (explicitly rejecting out-of-spec distance
   symbol `32` and literal symbol `>= 256`), code length bounds (`1..32`),
   strict `(code_len, symbol)` sorting with no duplicates, non-oversubscribed
   Kraft sums, mandatory `ICC = 63` sentinel even when
   `emitted == original_length`, and `< 8` zero-only trailing padding bits.
4. **CWE-125 (Out-of-Bounds Back-Reference & Truncated Reads)**: Every table
   slice, Huffman bit read, extra-bit read, and copy distance
   (`1 <= dist <= emitted`) is bounds-checked and fails cleanly with a typed
   `BrotliError` (never throws or indexes out of bounds).
5. **CWE-209 (Information Disclosure)**: Closed fieldless `BrotliError` ADT
   with centralized static error codes/messages (`Brotli.Messages`) and zero
   caller payload reflection.

## Verification

- All 41 hex-exact vectors in `code/specs/fixtures/brotli-cmp06-v1/cases.json`
- 5-Class Security Showcase unit tests
- 200-case deterministic LCG roundtrip property tests
- 10,000-iteration malformed-byte fuzz loop
- `-Wall -Wcompat` zero warnings, HPC >= 95%
