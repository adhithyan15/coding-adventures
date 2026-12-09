/// Property tests for `coding_adventures_rsa_pss_algorithm_policy`,
/// using the in-lane `pbt` package: allowlist round-trips,
/// determinism, the validation model, and fixed renderings —
/// all with fixed seeds.
library;

import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:coding_adventures_rsa_pss_algorithm_policy/rsa_pss_algorithm_policy.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

const _digests = [
  RsaPssDigestAlgorithm.sha256,
  RsaPssDigestAlgorithm.sha384,
  RsaPssDigestAlgorithm.sha512,
];

Object _tryPolicy(List<RsaPssAlgorithmProfile> profiles, int maximum) {
  try {
    return RsaPssAlgorithmPolicy(profiles, maximum);
  } on RsaPssAlgorithmPolicyError catch (e) {
    return e;
  }
}

Object _tryValidate(
    RsaPssAlgorithmParameters parameters, RsaPssAlgorithmPolicy policy) {
  try {
    return validateRsaPssAlgorithmParameters(parameters, policy);
  } on RsaPssAlgorithmValidationError catch (e) {
    return e;
  }
}

const _messages = [
  'RSA-PSS algorithm policy error EmptyAllowedProfiles',
  'RSA-PSS algorithm policy error AllowedProfileSaltLengthExceedsMaximum',
  'RSA-PSS algorithm policy error DuplicateAllowedProfile',
  'RSA-PSS algorithm validation error UnsupportedTrailerField',
  'RSA-PSS algorithm validation error SaltLengthExceedsMaximum',
  'RSA-PSS algorithm validation error ProfileNotAllowed',
];

void main() {
  group('properties', () {
    test('allowlisted_profiles_validate', () {
      final digestGen = Gen.integer(BigInt.zero, BigInt.from(2));
      final saltGen = Gen.integer(BigInt.zero, BigInt.from(64));
      final profileGen = Gen.tuple3(digestGen, digestGen, saltGen);
      final profilesGen = Gen.list(1, 4, profileGen);
      _check(
        'allowlist-map',
        checkProperty<List<(BigInt, BigInt, BigInt)>>(
          BigInt.from(10901),
          PbtOptions(numTests: 300, seed: BigInt.from(10901)),
          (rng) => profilesGen.sample(rng),
          (raw) {
            final seen = <String>{};
            final profiles = <RsaPssAlgorithmProfile>[];
            var ceiling = 0;
            for (final (m, g, s) in raw) {
              final key = '${m.toInt()},${g.toInt()},${s.toInt()}';
              if (!seen.add(key)) {
                continue;
              }
              final salt = s.toInt();
              if (salt > ceiling) {
                ceiling = salt;
              }
              profiles.add(RsaPssAlgorithmProfile(
                  _digests[m.toInt()], _digests[g.toInt()], salt));
            }
            final policyResult = _tryPolicy(profiles, ceiling);
            if (policyResult is! RsaPssAlgorithmPolicy) {
              return false;
            }
            for (final profile in profiles) {
              final parameters = RsaPssAlgorithmParameters(profile.messageHash,
                  profile.mgf1Hash, profile.saltLength, rsaPssTrailerFieldBc);
              final validated = _tryValidate(parameters, policyResult);
              if (validated is! ValidatedRsaPssAlgorithmProfile) {
                return false;
              }
              if (validated.profile != profile) {
                return false;
              }
            }
            return true;
          },
        ),
      );
    });

    test('policy_and_validation_are_deterministic', () {
      final digestGen = Gen.integer(BigInt.zero, BigInt.from(2));
      final saltGen = Gen.integer(BigInt.zero, BigInt.from(64));
      final profileGen = Gen.tuple3(digestGen, digestGen, saltGen);
      final profilesGen = Gen.list(0, 4, profileGen);
      final limitGen = Gen.integer(BigInt.zero, BigInt.from(96));
      final gen = Gen.tuple2(profilesGen, limitGen);
      _check(
        'determinism',
        checkProperty<(List<(BigInt, BigInt, BigInt)>, BigInt)>(
          BigInt.from(10902),
          PbtOptions(numTests: 300, seed: BigInt.from(10902)),
          (rng) => gen.sample(rng),
          (pair) {
            Object run() {
              final profiles = [
                for (final (m, g, s) in pair.$1)
                  RsaPssAlgorithmProfile(
                      _digests[m.toInt()], _digests[g.toInt()], s.toInt())
              ];
              final policyResult = _tryPolicy(profiles, pair.$2.toInt());
              if (policyResult is! RsaPssAlgorithmPolicy) {
                return policyResult;
              }
              final parameters = RsaPssAlgorithmParameters(
                  RsaPssDigestAlgorithm.sha256,
                  RsaPssDigestAlgorithm.sha256,
                  32,
                  rsaPssTrailerFieldBc);
              return _tryValidate(parameters, policyResult);
            }

            final a = run();
            final b = run();
            if (a is ValidatedRsaPssAlgorithmProfile &&
                b is ValidatedRsaPssAlgorithmProfile) {
              return a.profile == b.profile;
            }
            return a == b;
          },
        ),
      );
    });

    test('validation_matches_the_model', () {
      final digestGen = Gen.integer(BigInt.zero, BigInt.from(2));
      final saltGen = Gen.integer(BigInt.zero, BigInt.from(64));
      final profileGen = Gen.tuple3(digestGen, digestGen, saltGen);
      final profilesGen = Gen.list(0, 4, profileGen);
      final limitGen = Gen.integer(BigInt.zero, BigInt.from(96));
      final trailerGen = Gen.integer(BigInt.zero, BigInt.from(3));
      final gen = Gen.tuple2(Gen.tuple2(profilesGen, limitGen),
          Gen.tuple2(profileGen, trailerGen));
      _check(
        'policy-model',
        checkProperty<
            (
              (List<(BigInt, BigInt, BigInt)>, BigInt),
              ((BigInt, BigInt, BigInt), BigInt)
            )>(
          BigInt.from(10903),
          PbtOptions(numTests: 500, seed: BigInt.from(10903)),
          (rng) => gen.sample(rng),
          (tuple) {
            final profiles = [
              for (final (m, g, s) in tuple.$1.$1)
                RsaPssAlgorithmProfile(
                    _digests[m.toInt()], _digests[g.toInt()], s.toInt())
            ];
            final limit = tuple.$1.$2.toInt();
            final candidate = tuple.$2.$1;
            final trailer = tuple.$2.$2.toInt();
            // Independent model of the reference order.
            if (profiles.isEmpty) {
              return _tryPolicy(profiles, limit) is RsaPssAlgorithmPolicyError;
            }
            String? policyFailure;
            final seen = <RsaPssAlgorithmProfile>[];
            for (final profile in profiles) {
              if (profile.saltLength > limit) {
                policyFailure = 'ceiling';
                break;
              }
              if (seen.contains(profile)) {
                policyFailure = 'duplicate';
                break;
              }
              seen.add(profile);
            }
            final policyResult = _tryPolicy(profiles, limit);
            if (policyFailure == 'ceiling') {
              return policyResult is RsaPssAlgorithmPolicyError &&
                  policyResult.kind is AllowedProfileSaltLengthExceedsMaximum;
            }
            if (policyFailure == 'duplicate') {
              return policyResult is RsaPssAlgorithmPolicyError &&
                  policyResult.kind is DuplicateAllowedProfile;
            }
            if (policyResult is! RsaPssAlgorithmPolicy) {
              return false;
            }
            final parameters = RsaPssAlgorithmParameters(
                _digests[candidate.$1.toInt()],
                _digests[candidate.$2.toInt()],
                candidate.$3.toInt(),
                trailer);
            final result = _tryValidate(parameters, policyResult);
            if (trailer != rsaPssTrailerFieldBc) {
              return result is RsaPssAlgorithmValidationError &&
                  result.kind is UnsupportedTrailerField;
            }
            if (candidate.$3.toInt() > limit) {
              return result is RsaPssAlgorithmValidationError &&
                  result.kind is SaltLengthExceedsMaximum;
            }
            final member = profiles.any((profile) =>
                profile.messageHash == parameters.profile.messageHash &&
                profile.mgf1Hash == parameters.profile.mgf1Hash &&
                profile.saltLength == parameters.profile.saltLength);
            if (!member) {
              return result is RsaPssAlgorithmValidationError &&
                  result.kind is ProfileNotAllowed;
            }
            return result is ValidatedRsaPssAlgorithmProfile;
          },
        ),
      );
    });

    test('renderings_are_fixed_messages', () {
      final digestGen = Gen.integer(BigInt.zero, BigInt.from(2));
      final saltGen = Gen.integer(BigInt.zero, BigInt.from(64));
      final profileGen = Gen.tuple3(digestGen, digestGen, saltGen);
      final profilesGen = Gen.list(0, 4, profileGen);
      final limitGen = Gen.integer(BigInt.zero, BigInt.from(96));
      final gen = Gen.tuple2(profilesGen, limitGen);
      _check(
        'fixed-text',
        checkProperty<(List<(BigInt, BigInt, BigInt)>, BigInt)>(
          BigInt.from(10904),
          PbtOptions(numTests: 300, seed: BigInt.from(10904)),
          (rng) => gen.sample(rng),
          (pair) {
            final profiles = [
              for (final (m, g, s) in pair.$1)
                RsaPssAlgorithmProfile(
                    _digests[m.toInt()], _digests[g.toInt()], s.toInt())
            ];
            final result = _tryPolicy(profiles, pair.$2.toInt());
            if (result is RsaPssAlgorithmPolicy) {
              final text = result.toString();
              if (!text.startsWith('RsaPssAlgorithmPolicy { ')) {
                return false;
              }
              return text.contains('maximum_salt_bytes: ${pair.$2.toInt()}');
            }
            if (result is! RsaPssAlgorithmPolicyError) {
              return false;
            }
            return _messages.contains(result.toString());
          },
        ),
      );
    });
  });
}
