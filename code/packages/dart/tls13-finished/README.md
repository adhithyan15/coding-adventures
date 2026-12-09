# coding_adventures_tls13_finished (Dart)

Cipher-suite-bound fixed-memory TLS 1.3 Finished
verify-data: a `finished_key` derives from one BaseKey and
authenticates the transcript hash with HMAC, bound to one
policy-authorized suite. The Dart lane of the Rust
`tls13-finished` crate.

```dart
final storage = FinishedKeyStorage(selectedSuite, FinishedRole.server);
try {
  final key = deriveFinishedKey(baseKey, storage);
  key.writeVerifyData(transcriptHash, output);
  final verified = key.verifyPeer(transcriptHash, peerVerifyData);
} finally {
  storage.dispose();
}
```

## API

- [FinishedKeyStorage] — wipe-on-dispose key storage
  (`selectedSuite`, `role`, `dispose`).
- [deriveFinishedKey] — derive into storage, returning a
  borrowed [FinishedKey] view.
- [FinishedKey] — success-only key access
  (`writeVerifyData`, `verifyPeer`).
- [VerifiedFinished] — verification evidence
  (`transcriptHash`, `peerVerifyData`).
- [FinishedError] (7 categories) — thrown on failure,
  mirroring the reference's `Result`.
- [FinishedRole] — client/server.
- [maxFinishedLength] — the storage width (48 bytes).

Porting notes: disposal and wiping are explicit (Dart has
no destructors; storage wraps a [ZeroizingBytes] guard);
error renderings carry the reference's `Display` text (Dart
has a single rendering channel; the `{:?}` shapes are
transcribed in the differential driver instead, and
`Error::source` has no Dart counterpart); the fixed-label
expansion and fixed-shape HMAC calls are infallible, so
their translations are proven unreachable and omitted (the
variants still exist for the composed error contract);
views alias storage (the reference borrow checker forbids
live-view re-derivation statically; Dart callers must drop
views first).
