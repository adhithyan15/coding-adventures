# coding_adventures_tls13_cipher_suite_offer (Dart)

Bounded TLS 1.3 client cipher-suite offer framing and
selection binding: a preference-ordered wire list is
validated against a suite policy, encoded as the RFC 8446
length-prefixed vector, and used to bind server selections.
The Dart lane of the Rust `tls13-cipher-suite-offer` crate.

```dart
final offer = ClientCipherSuiteOffer(wireIds, policy);
final length = offer.encode(output);
final selected = offer.validateServerSelection(wireId);
```

## API

- [ClientCipherSuiteOffer] — the validated offer (`length`,
  `isEmpty`, `get`, `contains`, `encodedLength`, `encode`,
  `validateServerSelection`).
- [CipherSuiteOfferError]/[EmptyOffer]/
  [TooManyCipherSuites]/[DuplicateOfferCipherSuite]/
  [NoPolicyAuthorizedCipherSuite]/[OfferOutputTooSmall]/
  [UnofferedServerSelection]/
  [PolicyRejectedServerSelection] — thrown on failure,
  mirroring the reference's `Result`.
- [maxClientCipherSuiteOfferCount]/
  [maxEncodedClientCipherSuiteOfferLength] — the package
  ceilings (64 entries, 130 bytes).

Porting notes: error renderings carry the reference's
`Display` text (Dart has a single rendering channel; the
`{:?}` spellings are transcribed in the differential driver
instead); the validated identifier list is pinned by copying
(later caller mutation cannot invalidate the proofs);
identifiers outside `u16` throw [ArgumentError] at first use
rather than masking (masking a protocol identifier could
authorize the wrong suite), while out-of-range selections
fail closed as unoffered.
