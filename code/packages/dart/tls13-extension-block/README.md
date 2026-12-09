# coding_adventures_tls13_extension_block (Dart)

Bounded allocation-free TLS 1.3 extension-block decoding:
one two-byte-length-prefixed vector of typed opaque entries
is validated under caller-owned limits, with duplicate
types rejected and unknown types retained in wire order. The
Dart lane of the Rust `tls13-extension-block` crate.

```dart
final block = decodeExtensionBlock(
  input,
  ExtensionBlockLimits(16384, 16),
);
for (final entry in block.entries) {
  // entry.extensionType.wireValue, entry.data
}
```

## API

- [decodeExtensionBlock] — decode one exact vector
  (length equality, byte ceiling, then per-entry count,
  header, data, and duplicate checks).
- [ExtensionBlock] — the decoded vector (`length`,
  `isEmpty`, `payloadLength`, `entries`, `find`).
- [Extension] — one entry (`extensionType`, `data`).
- [ExtensionType] — one retained wire value (`fromWireValue`,
  `wireValue`).
- [ExtensionBlockLimits] — the validated ceilings
  (`maxPayloadLength`, `maxExtensions`).
- [ExtensionBlockError] (8 categories) — thrown on
  failure, mirroring the reference's `Result`.
- [maxExtensions]/[maxExtensionBlockPayloadLength] — the
  package ceilings (64 entries, 65,535 bytes).

Porting notes: error renderings carry the reference's
`Display` text (Dart has a single rendering channel; the
reference `{:?}` variant spellings are transcribed in the
differential driver instead); value renderings mirror the
reference's `Debug` shapes exactly (opaque data stays
`[OPAQUE]`, including the block's non-exhaustive tail);
entry data views alias the input while the entry list is an
unmodifiable view; negative limit inputs are
unrepresentable as the reference `usize` parameters, so
they join the invalid-limits channel, and out-of-`u16`
type values throw [ArgumentError].
