# coding_adventures_tls13_finished_transcript_binding (Dart)

Exact selected-transcript binding for TLS 1.3 Finished
verification: snapshot one selected transcript and pass
only that snapshot to one derived Finished key. The Dart
lane of the Rust `tls13-finished-transcript-binding` crate.

```dart
final verified = verifyTranscriptBoundFinished(
  transcript,
  finishedKey,
  peerVerifyData,
);
```

## API

- [verifyTranscriptBoundFinished] — verify peer data
  against an internally captured snapshot (borrows the
  transcript).
- [verifyOwnedTranscriptBoundFinished] — the consuming
  form (owns the transcript in its success evidence).
- [VerifiedTranscriptBoundFinished] — the evidence
  (`transcript`, `snapshot`, `verification`).
- [OwnedVerifiedTranscriptBoundFinished] — the owned
  evidence (same getters).
- [TranscriptBoundFinishedError] (5 categories) — thrown
  on failure, mirroring the reference's `Result`.

Porting notes: the error rendering carries the reference's
`Display` text with the kind `{:?}` spelling embedded (Dart
has a single rendering channel); the consuming form cannot
move values in Dart, so callers must drop the transcript
reference after it, mirroring the ownership transfer; only
the reachable dependency failures are caught (the rest are
provably dead arms, removed with their proofs instead of
inert markers).
