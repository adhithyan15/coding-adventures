# coding_adventures_tls13_cipher_suite_policy (Dart)

Data-driven TLS 1.3 cipher-suite and per-key record policy: a
cipher suite names one AEAD and one HKDF hash and fixes the
key, IV, and tag lengths, and a policy allowlists suites with
explicit per-key record ceilings. The Dart lane of the Rust
`tls13-cipher-suite-policy` crate.

```dart
final policy = CipherSuitePolicy([
  CipherSuitePolicyEntry(
    CipherSuite.tlsAes128GcmSha256,
    BigInt.from(1 << 20),
  ),
]);
final selected = policy.select(0x1301);
```

## API

- [CipherSuite] — the three supported suites (`fromWireId`,
  `wireId`, `parameters`).
- [CipherSuiteParameters] — the immutable RFC-bound
  descriptor (`suite`, `aead`, `hkdfHash`, `keyLength`,
  `ivLength`, `tagLength`, `maximumRecordsPerKey`).
- [CipherSuitePolicyEntry] — one validated authorization
  (`suite`, `recordLimit`).
- [CipherSuitePolicy] — the allowlist (`select`, `allows`).
- [SelectedCipherSuite] — the bound selection
  (`parameters`, `recordLimit`).
- [AeadAlgorithm]/[HkdfHash] — the routing identifiers
  (`outputLength` on the hash).
- [PolicyError] (6 categories) — thrown on failure,
  mirroring the reference's `Result`.
- [aesGcmMaxRecordsPerKey]/
  [supportedCipherSuiteCount] — the package ceilings.

Porting notes: record limits are [BigInt], since the
ChaCha20 maximum is `u64::MAX` (unrepresentable as a Dart
`int`; comparisons stay exact); negative limits join the
zero channel and out-of-`u16` wire identifiers join the
unknown-suite channel, matching the reference's
fail-closed posture; value renderings mirror the
reference's derived `Debug` shapes exactly.
