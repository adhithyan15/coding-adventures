# coding_adventures_tls13_handshake (Dart)

Allocation-free TLS 1.3 handshake-message framing: a
one-byte type, a three-byte body length, and the body. The
Dart lane of the Rust `tls13-handshake` crate.

```dart
final policy = Tls13HandshakePolicy(
  [Tls13HandshakeType.finished],
  512,
);
final used = encodeTls13Handshake(policy, type, body, output);
final message = decodeTls13Handshake(
  policy,
  Uint8List.sublistView(output, 0, used),
);
```

## API

- [Tls13HandshakePolicy] — the validated allowlist and
  body ceiling (`allows`, `maximumBodyLength`).
- [encodeTls13Handshake] — encode one message
  (policy, length, and capacity checks precede the first
  byte written; returns the used prefix length).
- [decodeTls13Handshake] — decode one exact message
  (rejects trailing bytes).
- [decodeTls13HandshakePrefix] — decode the first
  message, returning the stream tail unconsumed.
- [Tls13HandshakeMessage] — the validated borrowed
  message (`handshakeType`, `body`, `encoded`; views
  alias the caller's input).
- [Tls13HandshakeType] — the ten recognized wire types
  with `wireValue`s.
- [HandshakeError] (10 categories) — thrown on failure,
  mirroring the reference's `Result`.
- [tls13HandshakeHeaderLength],
  [tls13MaxHandshakeBodyLength] — the protocol constants.

Porting notes: the error rendering carries the reference's
`Display` text with the kind `{:?}` spelling embedded (Dart
has a single rendering channel); the message deliberately
has no custom rendering (the reference's derived `Debug`
prints the full unbounded body and is unpinned); negative
ceilings join the out-of-range channel (the reference
`usize` cannot express them); decoded views alias the
caller's input, matching the reference borrows.
