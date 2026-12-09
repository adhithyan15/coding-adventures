# coding_adventures_tls13_transcript (Dart)

Fixed-memory TLS 1.3 transcript hashing: dual hash states
until suite selection, then one retained hash. The Dart lane
of the Rust `tls13-transcript` crate.

```dart
final pending = PendingTls13Transcript(TranscriptPolicy(1024));
pending.update(bytes);
final selected = pending.select(authorizedSuite);
final digest = selected.snapshot();
```

## API

- [PendingTls13Transcript] — pre-selection dual-hash
  state (`update`, `select`, `observedBytes`).
- [SelectedTls13Transcript] — post-selection state
  (`update`, `snapshot`, `applyHelloRetryRequest`,
  `policy`, `selectedSuite`, `observedBytes`,
  `helloRetryRequestApplied`).
- [TranscriptHash] — one snapshot (`algorithm`,
  `asBytes`).
- [TranscriptPolicy] — the validated cumulative ceiling
  (`maximumObservedBytes`).
- [TranscriptError] (4 categories) — thrown on failure,
  mirroring the reference's `Result`.
- [tls13MaxTranscriptBytes] — the SHA-256 FIPS bound.

Porting notes: selection consumes the pending state, and
Dart cannot move values, so reuse after [select] throws
[StateError] loudly instead of silently forking hash
states; the error rendering carries the reference's
`Display` text with the kind `{:?}` spelling embedded (Dart
has a single rendering channel); the cumulative check uses
the subtraction form so no addition can overflow;
negative ceilings join the out-of-range channel (the
reference `u64` cannot express them).
