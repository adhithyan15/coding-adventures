/// Edge tests: exact diagnostics, value semantics, negative
/// inputs, check ordering, and allowlist isolation.
library;

import 'package:coding_adventures_rsa_pss_algorithm_policy/rsa_pss_algorithm_policy.dart';
import 'package:test/test.dart';

RsaPssAlgorithmProfile _profile(RsaPssDigestAlgorithm messageHash,
        RsaPssDigestAlgorithm mgf1Hash, int saltLength) =>
    RsaPssAlgorithmProfile(messageHash, mgf1Hash, saltLength);

void main() {
  test('error_message_text', () {
    expect(const RsaPssAlgorithmPolicyError(EmptyAllowedProfiles()).toString(),
        'RSA-PSS algorithm policy error EmptyAllowedProfiles');
    expect(
        const RsaPssAlgorithmPolicyError(
                AllowedProfileSaltLengthExceedsMaximum())
            .toString(),
        'RSA-PSS algorithm policy error AllowedProfileSaltLengthExceedsMaximum');
    expect(
        const RsaPssAlgorithmPolicyError(DuplicateAllowedProfile()).toString(),
        'RSA-PSS algorithm policy error DuplicateAllowedProfile');
    expect(
        const RsaPssAlgorithmValidationError(UnsupportedTrailerField())
            .toString(),
        'RSA-PSS algorithm validation error UnsupportedTrailerField');
    expect(
        const RsaPssAlgorithmValidationError(SaltLengthExceedsMaximum())
            .toString(),
        'RSA-PSS algorithm validation error SaltLengthExceedsMaximum');
    expect(const RsaPssAlgorithmValidationError(ProfileNotAllowed()).toString(),
        'RSA-PSS algorithm validation error ProfileNotAllowed');
  });

  test('profile_parameters_policy_and_error_value_semantics', () {
    final sha256 = RsaPssDigestAlgorithm.sha256;
    final sha384 = RsaPssDigestAlgorithm.sha384;
    final sha512 = RsaPssDigestAlgorithm.sha512;
    final base = _profile(sha256, sha256, 32);
    expect(base, _profile(sha256, sha256, 32));
    expect(base.hashCode, _profile(sha256, sha256, 32).hashCode);
    expect(base, isNot(_profile(sha384, sha256, 32)));
    expect(base, isNot(_profile(sha256, sha512, 32)));
    expect(base, isNot(_profile(sha256, sha256, 33)));
    expect(base == 'profile', isFalse);
    expect(base.messageHash, sha256);
    expect(base.mgf1Hash, sha256);
    expect(base.saltLength, 32);
    expect(
        base.toString(),
        'RsaPssAlgorithmProfile { message_hash: Sha256, mgf1_hash: Sha256, '
        'salt_length: 32 }');
    expect(
        _profile(sha384, sha512, 48).toString(),
        'RsaPssAlgorithmProfile { message_hash: Sha384, mgf1_hash: Sha512, '
        'salt_length: 48 }');

    final params = RsaPssAlgorithmParameters(sha256, sha256, 32, 1);
    expect(params, RsaPssAlgorithmParameters(sha256, sha256, 32, 1));
    expect(params.hashCode,
        RsaPssAlgorithmParameters(sha256, sha256, 32, 1).hashCode);
    expect(params, isNot(RsaPssAlgorithmParameters(sha384, sha256, 32, 1)));
    expect(params, isNot(RsaPssAlgorithmParameters(sha256, sha256, 32, 2)));
    expect(params == 'parameters', isFalse);
    expect(params.profile, base);
    expect(params.trailerField, 1);
    expect(
        params.toString(),
        'RsaPssAlgorithmParameters { profile: RsaPssAlgorithmProfile '
        '{ message_hash: Sha256, mgf1_hash: Sha256, salt_length: 32 }, '
        'trailer_field: 1 }');

    final policy = RsaPssAlgorithmPolicy([base], 64);
    expect(policy, RsaPssAlgorithmPolicy([base], 64));
    expect(policy.hashCode, RsaPssAlgorithmPolicy([base], 64).hashCode);
    expect(policy, isNot(RsaPssAlgorithmPolicy([base], 63)));
    expect(policy,
        isNot(RsaPssAlgorithmPolicy([_profile(sha384, sha384, 48)], 64)));
    expect(policy,
        isNot(RsaPssAlgorithmPolicy([base, _profile(sha384, sha384, 48)], 64)));
    expect(policy == 'policy', isFalse);
    expect(policy.allowedProfiles, orderedEquals([base]));
    expect(policy.maximumSaltBytes, 64);
    expect(
        policy.toString(),
        'RsaPssAlgorithmPolicy { allowed_profiles: [RsaPssAlgorithmProfile '
        '{ message_hash: Sha256, mgf1_hash: Sha256, salt_length: 32 }], '
        'maximum_salt_bytes: 64 }');

    expect(const EmptyAllowedProfiles(), const EmptyAllowedProfiles());
    expect(const AllowedProfileSaltLengthExceedsMaximum(),
        const AllowedProfileSaltLengthExceedsMaximum());
    expect(const DuplicateAllowedProfile(), const DuplicateAllowedProfile());
    expect(const UnsupportedTrailerField(), const UnsupportedTrailerField());
    expect(const SaltLengthExceedsMaximum(), const SaltLengthExceedsMaximum());
    expect(const ProfileNotAllowed(), const ProfileNotAllowed());
    expect(
        const EmptyAllowedProfiles(), isNot(const DuplicateAllowedProfile()));
    expect(const UnsupportedTrailerField(), isNot(const ProfileNotAllowed()));
    expect(const EmptyAllowedProfiles().hashCode,
        const EmptyAllowedProfiles().hashCode);
    expect(const AllowedProfileSaltLengthExceedsMaximum().hashCode,
        const AllowedProfileSaltLengthExceedsMaximum().hashCode);
    expect(const DuplicateAllowedProfile().hashCode,
        const DuplicateAllowedProfile().hashCode);
    expect(const UnsupportedTrailerField().hashCode,
        const UnsupportedTrailerField().hashCode);
    expect(const SaltLengthExceedsMaximum().hashCode,
        const SaltLengthExceedsMaximum().hashCode);
    expect(
        const ProfileNotAllowed().hashCode, const ProfileNotAllowed().hashCode);
    expect(const RsaPssAlgorithmPolicyError(EmptyAllowedProfiles()),
        const RsaPssAlgorithmPolicyError(EmptyAllowedProfiles()));
    expect(const RsaPssAlgorithmPolicyError(EmptyAllowedProfiles()).hashCode,
        const RsaPssAlgorithmPolicyError(EmptyAllowedProfiles()).hashCode);
    expect(const RsaPssAlgorithmValidationError(UnsupportedTrailerField()),
        const RsaPssAlgorithmValidationError(UnsupportedTrailerField()));
    expect(
        const RsaPssAlgorithmValidationError(UnsupportedTrailerField())
            .hashCode,
        const RsaPssAlgorithmValidationError(UnsupportedTrailerField())
            .hashCode);
    expect(const RsaPssAlgorithmValidationError(UnsupportedTrailerField()),
        isNot(const RsaPssAlgorithmValidationError(ProfileNotAllowed())));
  });

  test('negative_inputs_throw_argument_error', () {
    expect(
        () => RsaPssAlgorithmProfile(
            RsaPssDigestAlgorithm.sha256, RsaPssDigestAlgorithm.sha256, -1),
        throwsArgumentError);
    expect(
        () => RsaPssAlgorithmParameters(
            RsaPssDigestAlgorithm.sha256, RsaPssDigestAlgorithm.sha256, -1, 1),
        throwsArgumentError);
    expect(
        () => RsaPssAlgorithmParameters(
            RsaPssDigestAlgorithm.sha256, RsaPssDigestAlgorithm.sha256, 32, -1),
        throwsArgumentError);
    expect(
        () => RsaPssAlgorithmPolicy([
              _profile(
                  RsaPssDigestAlgorithm.sha256, RsaPssDigestAlgorithm.sha256, 0)
            ], -1),
        throwsArgumentError);
    expect(rsaPssTrailerFieldBc, 1);
  });

  test('policy_check_order_pins', () {
    final sha256 = RsaPssDigestAlgorithm.sha256;
    final big = _profile(sha256, sha256, 100);
    final small = _profile(sha256, sha256, 8);
    // Index order wins: the over-limit profile at index 0 fires
    // before the duplicate at index 2 is ever examined.
    expect(
        () => RsaPssAlgorithmPolicy([big, small, small], 50),
        throwsA(const RsaPssAlgorithmPolicyError(
            AllowedProfileSaltLengthExceedsMaximum())));
    // A duplicate before a later violation reports as such.
    expect(() => RsaPssAlgorithmPolicy([small, small, big], 50),
        throwsA(const RsaPssAlgorithmPolicyError(DuplicateAllowedProfile())));
    // (Salt-vs-duplicate order within one profile is
    // unobservable: a duplicate of a salt-checked profile
    // necessarily satisfies the ceiling too.)
  });

  test('allowlist_is_copied_and_unmodifiable', () {
    final source = [
      _profile(RsaPssDigestAlgorithm.sha256, RsaPssDigestAlgorithm.sha256, 32)
    ];
    final policy = RsaPssAlgorithmPolicy(source, 64);
    source.clear();
    expect(policy.allowedProfiles.length, 1);
    expect(
        () => policy.allowedProfiles.clear(), throwsA(isA<UnsupportedError>()));
  });
}
