# coding_adventures_base64 (Dart)

Base64 encoding and decoding (RFC 4648) implemented from scratch. The
Dart lane of the Rust `base64` crate: strict by choice — it rejects
anything an encoder could not have produced (wrong alphabet, bad
padding, impossible lengths, nonzero discarded bits) rather than
repairing its input.

```dart
import 'package:coding_adventures_base64/base64.dart';

print(encode(Uint8List.fromList('foobar'.codeUnits), standard));
// Zm9vYmFy
print(decode('Zm9vYmFy', standard));
// [102, 111, 111, 98, 97, 114]
```

## API

- `standard`, `standardNoPad`, `urlSafe`, `urlSafeNoPad` are the four
  RFC 4648 alphabets (§4/§5, padded or §3.2-unpadded).
- `encode(input, alphabet)` returns a new `String`;
  `encodeInto(input, alphabet, out)` appends to a caller-owned
  `StringBuffer` (the form a JSON writer uses to avoid per-asset copies).
- `decode(input, alphabet)` returns the bytes or throws a
  [DecodeError]: `InvalidByte` (offset + byte), `InvalidLength`
  (`length % 4 == 1`), `InvalidPadding`, or `NonCanonical` (spare bits
  that decoding discards must be zero — `"Zh=="` is the example).
- `encodedLen` / `decodedLenEstimate` are the exact/upper-bound length
  helpers.
- Error `toString()` values are byte-exact `Display` mirrors;
  `debugName` keeps the reference `Debug` struct spellings.

## Deliberate divergences from the reference

- Rust's `Result` becomes throwing (`decode`) — idiomatic Dart.
- `Alphabet` values are top-level finals, not consts: Dart forbids
  computed tables in `const` constructors, so each variant pays one
  256-byte table build on first use.
- `&[u8]` becomes `Uint8List` (fresh snapshots on the way out) and
  `&mut String` becomes `StringBuffer`.
- Decode works over the input's UTF-8 bytes, so offsets and reported
  bytes match the reference exactly, including for non-ASCII input.
  Lone surrogates, which Rust `&str` cannot hold, encode as U+FFFD and
  fail closed with a typed `InvalidByte`.
- The `const fn` length helpers are plain functions: same formulas, no
  compile-time evaluation.
