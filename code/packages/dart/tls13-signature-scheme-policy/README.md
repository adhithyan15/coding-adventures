# coding_adventures_tls13_signature_scheme_policy (Dart)

Data-driven TLS 1.3 RSASSA-PSS RSAE signature-scheme policy:
wire identifiers bound to immutable hash/MGF/salt/key
parameters, plus ordered allowlists. The Dart lane of the Rust
`tls13-signature-scheme-policy` crate.

```dart
import 'package:coding_adventures_tls13_signature_scheme_policy/tls13_signature_scheme_policy.dart';

final policy = SignatureSchemePolicy([
  SignatureScheme.rsaPssRsaeSha512,
  SignatureScheme.rsaPssRsaeSha256,
]);
final selected = policy.select(0x0804);
print(selected.parameters.saltLength); // 32
```

## API

- [SignatureScheme] — the three schemes: [fromWireId],
  [SignatureScheme.wireId], [SignatureScheme.parameters].
- [SignatureSchemeParameters] — the bound hash, MGF hash, key
  algorithm, and salt length.
- [SignatureSchemePolicy] — a validated ordered allowlist with
  [SignatureSchemePolicy.select].
- [AuthorizedSignatureScheme] — policy-only authorization.
- [PolicyError] ([UnknownSignatureScheme], [EmptyPolicy],
  [DuplicateSignatureScheme], [DisallowedSignatureScheme]) —
  thrown on failure, mirroring the reference's `Result`.
- [SignatureHash]/[PublicKeyAlgorithm]/
  [supportedSignatureSchemeCount] — the supporting enums and
  registry size (3).

Porting notes: the policy borrows its entries (no copy), like
the reference. Wire-id decoding is total over Dart ints: any
value outside the three recognized ids reports
[UnknownSignatureScheme], exactly like the reference's
match-all arm. Error renderings carry the reference's
`Display` text (Dart has a single rendering channel).

## Validation

- **Unit** (`test/mirror_test.dart`): mirrors all 8 reference
  tests — wire round-trips, parameter binding, order
  preservation, allowlist validation, disallowed/unknown
  rejection, redaction, and the registry count.
- **Edge** (`test/edge_test.dart`): 11 tests — value semantics,
  out-of-range ids, borrowed policies, duplicate positions,
  full/single-member selection, recognition-before-
  membership, and output lengths.
- **Property** (`test/prop_test.dart`): 4 seeded properties over
  the in-lane `pbt` package — wire totality, allowlist
  validation, selection semantics, and determinism.
- **Fuzz** (`test/fuzz_test.dart`): 2,000-iteration campaign over
  the in-lane `fuzz` package; hostile bytes build ids and
  allowlists and the model asserts only-[PolicyError]
  totality, determinism, and selection soundness.
- **Differential**: exhaustive — every `u16` wire id (65,536)
  plus every allowlist shape over the closed enum against
  the Rust reference through twin drivers: zero mismatches.
- **Coverage**: 100% lines, all branches hit, and all callable
  functions.
