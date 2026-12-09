/// Mirror tests for `coding_adventures_rsa_pss_algorithm_policy`:
/// the reference
/// `rsa-pss-algorithm-policy/tests/rsa_pss_algorithm_policy.rs`
/// suite, ported 1:1.
library;

import 'package:coding_adventures_rsa_pss_algorithm_policy/rsa_pss_algorithm_policy.dart';
import 'package:test/test.dart';

final _sha256_32 = RsaPssAlgorithmProfile(
  RsaPssDigestAlgorithm.sha256,
  RsaPssDigestAlgorithm.sha256,
  32,
);
final _sha384_48 = RsaPssAlgorithmProfile(
  RsaPssDigestAlgorithm.sha384,
  RsaPssDigestAlgorithm.sha384,
  48,
);
final _sha512_64 = RsaPssAlgorithmProfile(
  RsaPssDigestAlgorithm.sha512,
  RsaPssDigestAlgorithm.sha512,
  64,
);

void main() {
  test('validates_each_allowlisted_digest_profile', () {
    final profiles = [_sha256_32, _sha384_48, _sha512_64];
    final policy = RsaPssAlgorithmPolicy(profiles, 64);
    for (final profile in profiles) {
      final parameters = RsaPssAlgorithmParameters(
        profile.messageHash,
        profile.mgf1Hash,
        profile.saltLength,
        rsaPssTrailerFieldBc,
      );
      expect(parameters.profile, profile);
      expect(parameters.trailerField, 1);
      final validated = validateRsaPssAlgorithmParameters(parameters, policy);
      expect(validated.profile, profile);
      expect(validated.messageHash, profile.messageHash);
      expect(validated.mgf1Hash, profile.mgf1Hash);
      expect(validated.saltLength, profile.saltLength);
      expect(validated.toString(), 'ValidatedRsaPssAlgorithmProfile');
    }
  });

  test('reports_digest_output_lengths', () {
    expect(RsaPssDigestAlgorithm.sha256.outputLength, 32);
    expect(RsaPssDigestAlgorithm.sha384.outputLength, 48);
    expect(RsaPssDigestAlgorithm.sha512.outputLength, 64);
  });

  test('policy_exposes_complete_public_configuration', () {
    final profiles = [_sha256_32, _sha384_48];
    final policy = RsaPssAlgorithmPolicy(profiles, 96);
    expect(policy.allowedProfiles, orderedEquals(profiles));
    expect(policy.maximumSaltBytes, 96);
  });

  test('policy_rejects_empty_allowlist', () {
    try {
      RsaPssAlgorithmPolicy([], 64);
      fail('expected an error');
    } on RsaPssAlgorithmPolicyError catch (e) {
      expect(e.kind, const EmptyAllowedProfiles());
    }
  });

  test('policy_rejects_profile_over_salt_ceiling', () {
    try {
      RsaPssAlgorithmPolicy([_sha512_64], 63);
      fail('expected an error');
    } on RsaPssAlgorithmPolicyError catch (e) {
      expect(e.kind, const AllowedProfileSaltLengthExceedsMaximum());
    }
  });

  test('policy_rejects_duplicate_profile', () {
    try {
      RsaPssAlgorithmPolicy([_sha256_32, _sha256_32], 64);
      fail('expected an error');
    } on RsaPssAlgorithmPolicyError catch (e) {
      expect(e.kind, const DuplicateAllowedProfile());
    }
  });

  test('supports_explicit_cross_hash_and_zero_salt_profiles', () {
    final crossHash = RsaPssAlgorithmProfile(
      RsaPssDigestAlgorithm.sha256,
      RsaPssDigestAlgorithm.sha512,
      0,
    );
    final profiles = [crossHash];
    final policy = RsaPssAlgorithmPolicy(profiles, 0);
    final parameters = RsaPssAlgorithmParameters(
      RsaPssDigestAlgorithm.sha256,
      RsaPssDigestAlgorithm.sha512,
      0,
      1,
    );
    final validated = validateRsaPssAlgorithmParameters(parameters, policy);
    expect(validated.profile, crossHash);
  });

  test('rejects_in_deterministic_trailer_ceiling_profile_order', () {
    final policy = RsaPssAlgorithmPolicy([_sha256_32], 32);

    final wrongTrailer = RsaPssAlgorithmParameters(
      RsaPssDigestAlgorithm.sha512,
      RsaPssDigestAlgorithm.sha384,
      64,
      2,
    );
    try {
      validateRsaPssAlgorithmParameters(wrongTrailer, policy);
      fail('expected an error');
    } on RsaPssAlgorithmValidationError catch (e) {
      expect(e.kind, const UnsupportedTrailerField());
    }

    final excessiveSalt = RsaPssAlgorithmParameters(
      RsaPssDigestAlgorithm.sha512,
      RsaPssDigestAlgorithm.sha384,
      64,
      1,
    );
    try {
      validateRsaPssAlgorithmParameters(excessiveSalt, policy);
      fail('expected an error');
    } on RsaPssAlgorithmValidationError catch (e) {
      expect(e.kind, const SaltLengthExceedsMaximum());
    }

    final unlisted = RsaPssAlgorithmParameters(
      RsaPssDigestAlgorithm.sha256,
      RsaPssDigestAlgorithm.sha384,
      32,
      1,
    );
    try {
      validateRsaPssAlgorithmParameters(unlisted, policy);
      fail('expected an error');
    } on RsaPssAlgorithmValidationError catch (e) {
      expect(e.kind, const ProfileNotAllowed());
    }
  });

  test('errors_are_stable_and_redacted', () {
    late final RsaPssAlgorithmPolicyError policyError;
    try {
      RsaPssAlgorithmPolicy([_sha512_64], 63);
      fail('expected an error');
    } on RsaPssAlgorithmPolicyError catch (e) {
      policyError = e;
    }
    expect(policyError.toString(),
        'RSA-PSS algorithm policy error AllowedProfileSaltLengthExceedsMaximum');

    final policy = RsaPssAlgorithmPolicy([_sha256_32], 64);
    final parameters = RsaPssAlgorithmParameters(
      RsaPssDigestAlgorithm.sha384,
      RsaPssDigestAlgorithm.sha384,
      48,
      1,
    );
    late final RsaPssAlgorithmValidationError error;
    try {
      validateRsaPssAlgorithmParameters(parameters, policy);
      fail('expected an error');
    } on RsaPssAlgorithmValidationError catch (e) {
      error = e;
    }
    expect(error.toString(),
        'RSA-PSS algorithm validation error ProfileNotAllowed');
    for (final rendered in [
      policyError.toString(),
      error.toString(),
    ]) {
      expect(rendered.contains('63'), isFalse);
      expect(rendered.contains('48'), isFalse);
    }
  });
}
