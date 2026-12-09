# coding_adventures_x509_name_value_policy (Dart)

Data-driven X.509 Name attribute-value policy: validated
attribute-type OIDs bound to repository-owned comparison
rules. Removes executable value callbacks from later
certificate-link callers without embedding an attribute
registry or claiming complete RFC 5280 Name equality. The
Dart lane of the Rust `x509-name-value-policy` crate.

```dart
final policy = X509NameValuePolicy([
  X509NameValuePolicyEntry(
      [BigInt.from(2), BigInt.from(5), BigInt.from(4), BigInt.from(3)],
      X509NameValueComparisonRule.directoryStringScalar),
]);
final equal = policy.compareNames(left, right);
```

## API

- [X509NameValuePolicy] — the validated policy (`entries`,
  `compareNames`).
- [X509NameValuePolicyEntry] — one OID + rule pair
  (copy-then-wrap; validation happens at policy build).
- [X509NameValueComparisonRule] — the two rules.
- [X509NameValuePolicyDefinitionError] ([TooManyEntries],
  [InvalidAttributeType], [DuplicateAttributeType]) /
  [X509NameValueComparisonError]
  ([UnconfiguredAttributeType], [InvalidDirectoryString],
  [ComparisonUnsupportedTeletexString]) — thrown on
  failure, mirroring the reference's `Result`s.
- [maxX509NameValuePolicyEntries] — the framing constant
  (64).

Porting notes: OID arcs are `BigInt` (the exact `u64`
domain, consistent with the decoded-arc type), with
explicit negativity rejection the reference gets from its
type. Error renderings carry the reference's `Display` text
(Dart has a single rendering channel); value renderings
mirror the reference's derived `Debug` byte-exactly. The
reference's failure capture around the match callback is
provably dead (preflight validates every attribute and all
compare-time operations are pure deterministic functions of
the same bytes), so this lane omits it with the proof.

## Validation

- **Unit** (`test/mirror_test.dart`): mirrors all 9
  reference tests (policy validation, rule selection,
  cross-encoding scalars, unconfigured rejection,
  malformed/unmapped rejection, preflight priority,
  unordered matching, exact-DER opacity, entry accessors)
  and pins every kind equality and rendering plus entry
  and policy equality and rendering.
- **Edge** (`test/edge_test.dart`): copy isolation both
  directions, arc validation boundaries, negativity,
  prefix-distinct types, exact capacity, preflight
  ordering, and length-mismatched exact values.
- **Property** (`test/prop_test.dart`): 3 seeded properties
  over the in-lane `pbt` package (self-comparison,
  determinism, definition validation).
- **Fuzz** (`test/fuzz_test.dart`): a 2,000-iteration campaign
  over the in-lane `fuzz` package (asserts totality,
  determinism, and success symmetry); 100% line coverage
  with all branches hit.
- **Differential**: twin Rust/Dart drivers over
  policy/name fixtures and seeded random corpora agree
  verdict-for-verdict (see the warehouse notes).
