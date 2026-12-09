# coding_adventures_rsa_pss_algorithm_policy (Dart)

Data-driven RSA-PSS algorithm policy: apply a caller-owned
allowlist and salt-work ceiling to decoded public parameters.
The Dart lane of the Rust `rsa-pss-algorithm-policy` crate.

```dart
import 'package:coding_adventures_rsa_pss_algorithm_policy/rsa_pss_algorithm_policy.dart';

final profile = RsaPssAlgorithmProfile(
    RsaPssDigestAlgorithm.sha256,
    RsaPssDigestAlgorithm.sha256,
    32);
final policy = RsaPssAlgorithmPolicy([profile], 64);
final parameters = RsaPssAlgorithmParameters(
    RsaPssDigestAlgorithm.sha256,
    RsaPssDigestAlgorithm.sha256,
    32,
    rsaPssTrailerFieldBc);
final validated =
    validateRsaPssAlgorithmParameters(parameters, policy);
print(validated.saltLength); // 32
```

## API

- [validateRsaPssAlgorithmParameters] — validate one decoded
  parameter set (trailer field, salt-work ceiling, then exact
  profile membership, in that order).
- [RsaPssAlgorithmPolicy] — the validated allowlist with
  [allowedProfiles] and [maximumSaltBytes].
- [RsaPssAlgorithmProfile] — one explicit combination with
  [messageHash], [mgf1Hash], and [saltLength].
- [RsaPssAlgorithmParameters] — one candidate with [profile]
  and [trailerField].
- [RsaPssDigestAlgorithm] ([sha256]/[sha384]/[sha512] with
  [outputLength]).
- [ValidatedRsaPssAlgorithmProfile] — the evidence with
  [profile], [messageHash], [mgf1Hash], and [saltLength].
- [RsaPssAlgorithmPolicyError] ([EmptyAllowedProfiles],
  [AllowedProfileSaltLengthExceedsMaximum],
  [DuplicateAllowedProfile]) and
  [RsaPssAlgorithmValidationError] ([UnsupportedTrailerField],
  [SaltLengthExceedsMaximum], [ProfileNotAllowed]) — thrown on
  failure, mirroring the reference's `Result`s.

Porting notes: negative lengths are unrepresentable as the
reference `usize` and throw [ArgumentError]. Error renderings
are byte-exact with the reference's `Display`s, and value
renderings mirror its `Debug` forms.

## Validation

- **Unit** (`test/mirror_test.dart`): mirrors all 9 reference
  tests — per-profile validation, output lengths, public
  configuration, empty/over-ceiling/duplicate policies,
  cross-hash and zero-salt profiles, deterministic order,
  and redacted errors.
- **Edge** (`test/edge_test.dart`): 5 tests — exact message
  text, profile/parameters/policy/error value semantics,
  negative inputs, policy check ordering, and allowlist
  isolation.
- **Property** (`test/prop_test.dart`): 4 seeded properties over
  the in-lane `pbt` package — allowlist round-trips,
  determinism, the validation model, and fixed renderings.
- **Fuzz** (`test/fuzz_test.dart`): 2,000-iteration campaign over
  the in-lane `fuzz` package; hostile bytes frame profiles
  and candidates and the model asserts only-lane-error
  totality and determinism.
- **Differential**: 2 × 1,000 generated cases (two seeds)
  against the Rust reference through twin drivers, comparing
  policies, outcomes, profiles, and renderings: zero
  mismatches.
- **Coverage**: 100% lines, all branches hit, and all callable
  functions.
