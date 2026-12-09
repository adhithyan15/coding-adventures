# coding_adventures_x509_revocation_policy (Dart)

Fail-closed X.509 revocation-observation policy: one explicit
caller-supplied status observation at one explicit validated
time. Authenticates no observation and reads no clock. The
Dart lane of the Rust `x509-revocation-policy` crate.

```dart
final accepted = evaluateX509RevocationObservation(
    observation, observationTime);
```

## API

- [evaluateX509RevocationObservation] — evaluate one
  observation (stable failure order: presence, status,
  endpoint presence, interval ordering, then the explicit
  time; endpoints inclusive).
- [X509RevocationObservation] — the policy input (status,
  optional endpoints).
- [X509RevocationStatus] — the three caller classifications.
- [X509RevocationPolicyAcceptance] — non-copyable evidence
  retaining the exact observation and time.
- [X509RevocationPolicyError] ([MissingObservation],
  [PolicyRevoked], [PolicyUnknown], [MissingThisUpdate],
  [MissingNextUpdate], [InvertedUpdateRange],
  [FutureThisUpdate], [StaleNextUpdate]) — thrown on
  failure, mirroring the reference's `Result`.

Porting notes: error renderings carry the reference's
`Display` text (Dart has a single rendering channel; both
reference renderings carry exactly the kind). The
observation and acceptance renderings mirror the reference's
`Debug` shapes byte-exactly (full fields and bare marker
respectively).

## Validation

- **Unit** (`test/mirror_test.dart`): mirrors all 5
  reference tests (inclusive endpoints, closed statuses,
  mandatory endpoints, range failures, stable redacted
  errors) and pins every kind equality and rendering plus
  observation equality and rendering.
- **Edge** (`test/edge_test.dart`): failure-order
  shadowing, single-instant intervals, the status shape,
  and object retention.
- **Property** (`test/prop_test.dart`): 2 seeded properties
  over the in-lane `pbt` package (decision-table agreement,
  determinism).
- **Fuzz** (`test/fuzz_test.dart`): a 2,000-iteration campaign
  over the in-lane `fuzz` package (asserts totality,
  determinism, and acceptance invariants); 100% line
  coverage with all branches hit.
- **Differential**: twin Rust/Dart drivers over status
  fixtures and seeded random corpora agree verdict-for-verdict
  (see the warehouse notes).
