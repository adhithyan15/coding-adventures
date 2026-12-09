# coding_adventures_tls13_encrypted_extensions_message (Dart)

Exact TLS 1.3 `EncryptedExtensions` message-body decoding:
RFC 8446 section 4.3.1 defines this body as one extension
vector, decoded here under caller-selected limits with no
registry or handshake-context policy. The Dart lane of the
Rust `tls13-encrypted-extensions-message` crate.

```dart
final message = decodeEncryptedExtensionsMessage(
  body,
  ExtensionBlockLimits(16384, 16),
);
```

## API

- [decodeEncryptedExtensionsMessage] — decode one exact
  body (structural and resource failures stay the
  payload-free `tls13-extension-block` categories).
- [EncryptedExtensionsMessage] — the decoded body
  (`body`, `extensions`).

Porting notes: the message borrows the caller's buffer
without copying (identity-pinned, matching the reference
`core::ptr::eq` assertion); there is deliberately no value
equality (the reference value is non-copyable); the
rendering mirrors the reference's `Debug` shape exactly
(opaque body with the non-exhaustive tail); dependency
errors pass through unwrapped.
