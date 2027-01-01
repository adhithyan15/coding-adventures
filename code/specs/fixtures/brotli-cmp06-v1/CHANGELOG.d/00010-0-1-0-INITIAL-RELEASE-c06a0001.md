## 0.1.0

- Initial `brotli-cmp06-v1` language-neutral conformance corpus (41 hex-exact
  vectors) adjudicating the bounded CMP06 Brotli wire contract against
  `CMP06-brotli.md`, Python, and F# reference implementations.
- Covers `byte_exact_wire` (canonical 13-byte empty frame, single bytes, all 4
  context buckets, 3-byte non-match, 4-byte minimum match, overlapping RLE,
  copy-length gap clamping, mixed insert/copy/flush, and distance code 24
  `> 4096`), `roundtrip` (UTF-8, all-256-byte bounded binary, structured
  records, `insert > 32` flush fallback), and `malformed_and_bounds`
  (`truncatedInput`, `invalidTable` including out-of-spec distance symbol 32,
  `bitStreamExhausted`, `invalidDistance`, `invalidStream`, `lengthMismatch`,
  `trailingData`, pre-allocation `outputLimitExceeded`, and
  `literalTableOverflow`).
