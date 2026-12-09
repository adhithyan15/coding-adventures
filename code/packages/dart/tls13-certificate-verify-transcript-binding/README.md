# coding_adventures_tls13_certificate_verify_transcript_binding (Dart)

Transcript-bound TLS 1.3 `CertificateVerify` input: frame,
hash, verify, advance, and continue to Finished. The Dart
lane of the Rust `tls13-certificate-verify-transcript-binding`
crate.

```dart
final bound = bindCertificateVerifyTranscript(
  transcript,
  role,
  signedInputOutput,
);
final hashed = hashTranscriptBoundCertificateVerifyInput(
  authorizedScheme,
  bound,
);
```

## API

- [bindCertificateVerifyTranscript] — snapshot one
  selected transcript and frame its exact role input.
- [hashTranscriptBoundCertificateVerifyInput] — hash only
  the retained framed input (infallible).
- [verifyTranscriptBoundCertificateVerify] — verify one
  decoded message against outer hash evidence.
- [verifyAndAdvanceOwnedCertificateVerifyTranscript] —
  the consuming full advance (decode, bind, hash, verify,
  frame, admit).
- [verifyFinishedAfterOwnedCertificateVerify] — continue
  to Finished from the post-signature state.
- [TranscriptBoundCertificateVerifyInput],
  [HashedTranscriptBoundCertificateVerifyInput],
  [VerifiedTranscriptBoundCertificateVerify],
  [OwnedVerifiedCertificateVerifyTranscript],
  [OwnedVerifiedCertificateVerifyFinishedContinuity] —
  the evidence chain.
- [CertificateVerifyTranscriptAdvanceError] (5
  categories) and
  [CertificateVerifyFinishedContinuityError] (3
  categories) — thrown on failure, mirroring the
  reference's `Result`s.

Porting notes: error renderings carry the reference's
`Display` text with the kind `{:?}` spelling embedded (Dart
has a single rendering channel); dependency `{:?}`
spellings transcribe through exhaustive fail-closed
switches; the consuming forms cannot move values in Dart,
so callers must drop the consumed references, mirroring
the ownership transfer — and the continuity check guards
the evidence against aliasing misuse with the exact
reference error; the handshake policy construction after
an exact decode is provably infallible (decoded bodies are
far below the `uint24` ceiling), so it carries no dead
catch arm.
