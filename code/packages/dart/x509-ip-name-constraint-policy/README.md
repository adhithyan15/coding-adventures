# coding_adventures_x509_ip_name_constraint_policy (Dart)

Bounded IP-address NameConstraints policy: CIDR range
validation and presented-address evaluation. DER parsing and
certificate/path evidence remain separate. The Dart lane of
the Rust `x509-ip-name-constraint-policy` crate.

```dart
final evidence = evaluateIpNameConstraints(
    permitted, excluded, presented);
```

## API

- [evaluateIpNameConstraints] — evaluate presented
  addresses (capacities, then all constraints, then each
  address: excluded first, permitted next).
- [ConstrainedIpAddresses] — the count evidence (`count`,
  `isEmpty`).
- [IpNameConstraintError] (8 categories with collection
  indexes) — thrown on failure, mirroring the reference's
  `Result`.
- [IpConstraintSyntaxError]/
  [PresentedIpAddressSyntaxError] — the syntax payloads.
- [maxPermittedIpConstraints]/[maxExcludedIpConstraints]/
  [maxPresentedIpAddresses] — the work bounds (256 each).

Porting notes: error renderings carry the reference's
`Display` text (Dart has a single rendering channel; both
reference renderings carry exactly the kind and index); the
evidence rendering mirrors the reference's derived `Debug`
byte-exactly. Capacity failures report the bound as the
index, exactly as in the reference.

## Validation

- **Unit** (`test/mirror_test.dart`): mirrors all 10
  reference tests (IPv4/IPv6 evaluation, exclusion
  precedence, absent permitted sets, all CIDR prefixes,
  noncontiguous masks, length validation, validate-first
  ordering, exact ceilings, stable redacted errors) and
  pins every kind equality and rendering plus evidence
  equality and rendering.
- **Edge** (`test/edge_test.dart`): mask shapes, exact and
  partial matching, ordering across stages, index
  attribution, and family separation.
- **Property** (`test/prop_test.dart`): 3 seeded properties
  over the in-lane `pbt` package (CIDR membership model,
  exclusion precedence, determinism).
- **Fuzz** (`test/fuzz_test.dart`): a 2,000-iteration campaign
  over the in-lane `fuzz` package (asserts totality,
  determinism, and count consistency); 100% line coverage
  with all branches hit.
- **Differential**: twin Rust/Dart drivers over constraint
  fixtures and seeded random corpora agree verdict-for-verdict
  (see the warehouse notes).
