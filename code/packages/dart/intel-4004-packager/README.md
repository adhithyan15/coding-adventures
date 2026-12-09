# coding_adventures_intel4004_packager (Dart)

Intel HEX packaging for 4004 binaries: 16-byte data records
with two's-complement checksums plus the EOF record, decoded
back into gap-filled binaries. The Dart lane of the Rust
`intel-4004-packager` crate.

```dart
final text = encodeHex(binary, 0);
final image = decodeHex(text);
```

## API

- [encodeHex] — encode one nonempty binary at an origin
  (16-byte records, then EOF).
- [decodeHex] — decode HEX text into a gap-filled image
  (blank-tolerant, CRLF-tolerant, stops at EOF, later
  segments win overlaps).
- [DecodedHex] — the decoded image (`origin`, `binary`).
- [Intel4004HexError] — the failure carrying the exact
  reference message.

Porting notes: the reference reports untyped strings, so
the message text itself is the contract (compared
byte-exactly in the differential); the hex codec is
hand-rolled to the `hex` crate's failure modes (odd length
or non-hex rejected, empty accepted); trimming spells out
the exact Unicode `White_Space` set (Dart's own trim set
differs) and the differential checks it against real Rust
trim behavior; line splitting matches `str::lines` on every
error path (the single extra trailing split is always
skipped); negative or wrapping origins throw
[ArgumentError] (the reference `usize` arithmetic cannot
wrap for these magnitudes); lone surrogates classify with
other non-hex characters.
