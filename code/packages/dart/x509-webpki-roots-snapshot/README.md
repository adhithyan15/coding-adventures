# coding_adventures_x509_webpki_roots_snapshot (Dart)

Reviewed Mozilla public-Web-PKI trust-anchor snapshot data:
this library parses only its repository-pinned canonical
anchor snapshot. It is not a certificate parser, path
validator, signature verifier, trust decision, TLS stack, or
network transport. The Dart lane of the Rust
`x509-webpki-roots-snapshot` crate.

```dart
final snapshot = reviewedWebpkiRoots();
snapshot.validate();
for (final anchor in snapshot.iter()) {
  // anchor.subject, anchor.subjectPublicKeyInfo,
  // anchor.nameConstraints
}
```

## API

- [reviewedWebpkiRoots] — the exact reviewed
  `webpki-roots` 1.0.9 snapshot (immutable bytes).
- [TrustAnchorSnapshot] — bytes plus an independently
  reviewed root count (`fromBytes`, `encoded`,
  `expectedCount`, `iter`, `validate`).
- [TrustAnchor] — one borrowed anchor (`subject`,
  `subjectPublicKeyInfo`, `nameConstraints`).
- [TrustAnchorSnapshotError] (8 kinds with local byte
  offsets) — thrown on failure, mirroring the
  reference's `Result`.
- [upstreamRelease]/[upstreamTag]/[upstreamCommit]/
  [cratesIoArchiveSha256]/[reviewedRootCount]/
  [rootSetSha256]/[snapshotMetadataJson] — the reviewed
  provenance pins.

Porting notes: the 56,539 snapshot bytes ship as base64 in
`lib/src/snapshot_data.dart` (generated from the vendored
`data/webpki-roots-1.0.9.bin`; the digest mirror pins them);
error renderings carry the reference's `Display` text (Dart
has a single rendering channel); the lazy `Iterator` becomes
a `sync*` iterable (a throw ends iteration, matching the
reference fused tail); the `u64` overflow check runs in
32-bit halves (all partial sums stay below 2^33); lengths at
or above 2^63 fall through to truncation, since no list
reaches 2^63 bytes; borrows alias, while each
`reviewedWebpkiRoots` call hands out a fresh copy so the
reviewed bytes stay unpoisonable. The reference `tools/`
generator and
its Python regression test are not ported: the bytes they
produce are vendored here instead.
