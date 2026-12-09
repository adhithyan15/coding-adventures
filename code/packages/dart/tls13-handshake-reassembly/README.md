# coding_adventures_tls13_handshake_reassembly (Dart)

Bounded TLS 1.3 handshake reassembly: retain one message
across authenticated record-content fragments in
caller-owned storage. The Dart lane of the Rust
`tls13-handshake-reassembly` crate.

```dart
final reassembler = Tls13HandshakeReassembler(policy, storage);
final progress = reassembler.pushAuthenticatedRecordContent(fragment);
```

## API

- [Tls13HandshakeReassembler] — the retention
  (`pushAuthenticatedRecordContent`, `reset`).
- [ReassemblyProgress] — the push result
  ([ReassemblyIncomplete], [ReassemblyComplete];
  `consumed`, `isComplete`).
- [ReassemblyError] (3 categories) — thrown on failure,
  mirroring the reference's `Result`.
- [tls13HandshakeReassemblyMinStorageLength] — the
  minimum storage (4 bytes).

Porting notes: the error rendering carries the reference's
`Display` text with the kind `{:?}` spelling embedded (Dart
has a single rendering channel); the reassembler
deliberately has no custom rendering (the reference omits
`Debug` so diagnostics cannot print buffered bytes); there
is no destructor clearing (Dart has no destructors), so
[reset] is the explicit clearing API; the final exact
decode is intentionally unguarded (a policy-validated
header plus its exact body cannot fail, and the reference
`expect` panics rather than wrapping).
