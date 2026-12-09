/// Data-driven RSA-PSS algorithm policy.
///
/// The Dart lane of the Rust `rsa-pss-algorithm-policy` crate.
/// RFC 8017 RSA-PSS verification is parameterized by a message
/// hash, an MGF1 hash, a salt length, and a trailer field. This
/// library applies a caller-owned allowlist and salt-work
/// ceiling to those already-decoded public parameters.
///
/// It does not parse an AlgorithmIdentifier, hash, run MGF1,
/// perform RSA arithmetic, or establish a signature verdict.
library;

/// RFC 8017's supported trailer field identifying the `0xbc` trailer octet.
const rsaPssTrailerFieldBc = 1;

/// Repository-owned digest implementations available to future PSS routing.
enum RsaPssDigestAlgorithm {
  /// SHA-256 with a 32-octet output.
  sha256,

  /// SHA-384 with a 48-octet output.
  sha384,

  /// SHA-512 with a 64-octet output.
  sha512;

  /// Return the fixed output length of the selected digest.
  int get outputLength => switch (this) {
        RsaPssDigestAlgorithm.sha256 => 32,
        RsaPssDigestAlgorithm.sha384 => 48,
        RsaPssDigestAlgorithm.sha512 => 64,
      };
}

String _digestDebug(RsaPssDigestAlgorithm digest) => switch (digest) {
      RsaPssDigestAlgorithm.sha256 => 'Sha256',
      RsaPssDigestAlgorithm.sha384 => 'Sha384',
      RsaPssDigestAlgorithm.sha512 => 'Sha512',
    };

/// One caller-allowed message-hash, MGF1-hash, and salt-length combination.
final class RsaPssAlgorithmProfile {
  const RsaPssAlgorithmProfile._({
    required this.messageHash,
    required this.mgf1Hash,
    required this.saltLength,
  });

  /// Construct one explicit public profile value.
  ///
  /// Negative salt lengths are unrepresentable as the reference
  /// `usize` and throw [ArgumentError].
  factory RsaPssAlgorithmProfile(
    RsaPssDigestAlgorithm messageHash,
    RsaPssDigestAlgorithm mgf1Hash,
    int saltLength,
  ) {
    if (saltLength < 0) {
      throw ArgumentError.value(
          saltLength, 'saltLength', 'must not be negative');
    }
    return RsaPssAlgorithmProfile._(
      messageHash: messageHash,
      mgf1Hash: mgf1Hash,
      saltLength: saltLength,
    );
  }

  /// Return the selected message hash.
  final RsaPssDigestAlgorithm messageHash;

  /// Return the selected MGF1 hash.
  final RsaPssDigestAlgorithm mgf1Hash;

  /// Return the selected salt length.
  final int saltLength;

  @override
  bool operator ==(Object other) =>
      other is RsaPssAlgorithmProfile &&
      other.messageHash == messageHash &&
      other.mgf1Hash == mgf1Hash &&
      other.saltLength == saltLength;

  @override
  int get hashCode => Object.hash(messageHash, mgf1Hash, saltLength);

  @override
  String toString() =>
      'RsaPssAlgorithmProfile { message_hash: ${_digestDebug(messageHash)}, '
      'mgf1_hash: ${_digestDebug(mgf1Hash)}, salt_length: $saltLength }';
}

/// Already-decoded public parameters presented for policy validation.
final class RsaPssAlgorithmParameters {
  const RsaPssAlgorithmParameters._({
    required this.profile,
    required this.trailerField,
  });

  /// Construct one candidate parameter set from decoded public values.
  ///
  /// Negative trailer fields are unrepresentable as the
  /// reference `u64` and throw [ArgumentError].
  factory RsaPssAlgorithmParameters(
    RsaPssDigestAlgorithm messageHash,
    RsaPssDigestAlgorithm mgf1Hash,
    int saltLength,
    int trailerField,
  ) {
    if (trailerField < 0) {
      throw ArgumentError.value(
          trailerField, 'trailerField', 'must not be negative');
    }
    return RsaPssAlgorithmParameters._(
      profile: RsaPssAlgorithmProfile(messageHash, mgf1Hash, saltLength),
      trailerField: trailerField,
    );
  }

  /// Return the complete candidate profile.
  final RsaPssAlgorithmProfile profile;

  /// Return the decoded trailer field.
  final int trailerField;

  @override
  bool operator ==(Object other) =>
      other is RsaPssAlgorithmParameters &&
      other.profile == profile &&
      other.trailerField == trailerField;

  @override
  int get hashCode => Object.hash(profile, trailerField);

  @override
  String toString() => 'RsaPssAlgorithmParameters { profile: $profile, '
      'trailer_field: $trailerField }';
}

/// Stable policy-definition failures that retain no caller policy values.
sealed class RsaPssAlgorithmPolicyErrorKind {
  const RsaPssAlgorithmPolicyErrorKind();

  /// The Rust `{:?}` spelling, for the byte-exact
  /// [RsaPssAlgorithmPolicyError] rendering.
  String get _debug;
}

/// No algorithm profile is allowed.
final class EmptyAllowedProfiles extends RsaPssAlgorithmPolicyErrorKind {
  const EmptyAllowedProfiles();

  @override
  String get _debug => 'EmptyAllowedProfiles';

  @override
  bool operator ==(Object other) => other is EmptyAllowedProfiles;

  @override
  int get hashCode => 0;
}

/// One allowed profile exceeds the policy salt-work ceiling.
final class AllowedProfileSaltLengthExceedsMaximum
    extends RsaPssAlgorithmPolicyErrorKind {
  const AllowedProfileSaltLengthExceedsMaximum();

  @override
  String get _debug => 'AllowedProfileSaltLengthExceedsMaximum';

  @override
  bool operator ==(Object other) =>
      other is AllowedProfileSaltLengthExceedsMaximum;

  @override
  int get hashCode => 1;
}

/// The allowlist repeats an identical profile.
final class DuplicateAllowedProfile extends RsaPssAlgorithmPolicyErrorKind {
  const DuplicateAllowedProfile();

  @override
  String get _debug => 'DuplicateAllowedProfile';

  @override
  bool operator ==(Object other) => other is DuplicateAllowedProfile;

  @override
  int get hashCode => 2;
}

/// A redacted RSA-PSS algorithm-policy construction failure.
///
/// Thrown (rather than returned) following the lane convention
/// for the reference's `Result<_, RsaPssAlgorithmPolicyError>`.
final class RsaPssAlgorithmPolicyError implements Exception {
  const RsaPssAlgorithmPolicyError(this.kind);

  /// Return the stable redacted failure category.
  final RsaPssAlgorithmPolicyErrorKind kind;

  @override
  bool operator ==(Object other) =>
      other is RsaPssAlgorithmPolicyError && other.kind == kind;

  @override
  int get hashCode => kind.hashCode;

  @override
  String toString() => 'RSA-PSS algorithm policy error ${kind._debug}';
}

/// Validated caller-owned allowlist for RSA-PSS verification parameters.
final class RsaPssAlgorithmPolicy {
  const RsaPssAlgorithmPolicy._(this._allowedProfiles, this.maximumSaltBytes);

  /// Validate an explicit profile allowlist and public salt-work ceiling.
  ///
  /// A zero ceiling is valid when every allowed profile uses an
  /// empty salt. A negative ceiling is unrepresentable as the
  /// reference `usize` and throws [ArgumentError].
  factory RsaPssAlgorithmPolicy(
    List<RsaPssAlgorithmProfile> allowedProfiles,
    int maximumSaltBytes,
  ) {
    if (maximumSaltBytes < 0) {
      throw ArgumentError.value(
          maximumSaltBytes, 'maximumSaltBytes', 'must not be negative');
    }
    if (allowedProfiles.isEmpty) {
      throw const RsaPssAlgorithmPolicyError(EmptyAllowedProfiles());
    }
    for (var index = 0; index < allowedProfiles.length; index++) {
      final profile = allowedProfiles[index];
      if (profile.saltLength > maximumSaltBytes) {
        throw const RsaPssAlgorithmPolicyError(
            AllowedProfileSaltLengthExceedsMaximum());
      }
      if (allowedProfiles.sublist(0, index).contains(profile)) {
        throw const RsaPssAlgorithmPolicyError(DuplicateAllowedProfile());
      }
    }
    return RsaPssAlgorithmPolicy._(
      List<RsaPssAlgorithmProfile>.unmodifiable(List.of(allowedProfiles)),
      maximumSaltBytes,
    );
  }

  final List<RsaPssAlgorithmProfile> _allowedProfiles;

  /// Return the complete caller-owned profile allowlist.
  List<RsaPssAlgorithmProfile> get allowedProfiles =>
      List<RsaPssAlgorithmProfile>.unmodifiable(_allowedProfiles);

  /// Return the caller-owned salt-work ceiling.
  final int maximumSaltBytes;

  @override
  bool operator ==(Object other) =>
      other is RsaPssAlgorithmPolicy &&
      other.maximumSaltBytes == maximumSaltBytes &&
      _profilesEqual(other._allowedProfiles, _allowedProfiles);

  @override
  int get hashCode =>
      Object.hash(Object.hashAll(_allowedProfiles), maximumSaltBytes);

  @override
  String toString() =>
      'RsaPssAlgorithmPolicy { allowed_profiles: [${_allowedProfiles.join(', ')}], '
      'maximum_salt_bytes: $maximumSaltBytes }';
}

bool _profilesEqual(
    List<RsaPssAlgorithmProfile> a, List<RsaPssAlgorithmProfile> b) {
  if (a.length != b.length) {
    return false;
  }
  for (var index = 0; index < a.length; index++) {
    if (a[index] != b[index]) {
      return false;
    }
  }
  return true;
}

/// Stable validation failures that retain no caller values.
sealed class RsaPssAlgorithmValidationErrorKind {
  const RsaPssAlgorithmValidationErrorKind();

  /// The Rust `{:?}` spelling, for the byte-exact
  /// [RsaPssAlgorithmValidationError] rendering.
  String get _debug;
}

/// Only RFC 8017's trailer field value 1 is supported.
final class UnsupportedTrailerField extends RsaPssAlgorithmValidationErrorKind {
  const UnsupportedTrailerField();

  @override
  String get _debug => 'UnsupportedTrailerField';

  @override
  bool operator ==(Object other) => other is UnsupportedTrailerField;

  @override
  int get hashCode => 0;
}

/// The candidate salt length exceeds the caller-owned work ceiling.
final class SaltLengthExceedsMaximum
    extends RsaPssAlgorithmValidationErrorKind {
  const SaltLengthExceedsMaximum();

  @override
  String get _debug => 'SaltLengthExceedsMaximum';

  @override
  bool operator ==(Object other) => other is SaltLengthExceedsMaximum;

  @override
  int get hashCode => 1;
}

/// The exact hash, MGF1-hash, and salt combination is not allowlisted.
final class ProfileNotAllowed extends RsaPssAlgorithmValidationErrorKind {
  const ProfileNotAllowed();

  @override
  String get _debug => 'ProfileNotAllowed';

  @override
  bool operator ==(Object other) => other is ProfileNotAllowed;

  @override
  int get hashCode => 2;
}

/// A redacted RSA-PSS algorithm-parameter validation failure.
///
/// Thrown (rather than returned) following the lane convention
/// for the reference's `Result<_, RsaPssAlgorithmValidationError>`.
final class RsaPssAlgorithmValidationError implements Exception {
  const RsaPssAlgorithmValidationError(this.kind);

  /// Return the stable redacted failure category.
  final RsaPssAlgorithmValidationErrorKind kind;

  @override
  bool operator ==(Object other) =>
      other is RsaPssAlgorithmValidationError && other.kind == kind;

  @override
  int get hashCode => kind.hashCode;

  @override
  String toString() => 'RSA-PSS algorithm validation error ${kind._debug}';
}

/// Non-copyable evidence that one exact decoded parameter set passed policy.
final class ValidatedRsaPssAlgorithmProfile {
  const ValidatedRsaPssAlgorithmProfile._(this._profile);

  final RsaPssAlgorithmProfile _profile;

  /// Return the exact allowlisted profile.
  RsaPssAlgorithmProfile get profile => _profile;

  /// Return the selected message hash.
  RsaPssDigestAlgorithm get messageHash => _profile.messageHash;

  /// Return the selected MGF1 hash.
  RsaPssDigestAlgorithm get mgf1Hash => _profile.mgf1Hash;

  /// Return the selected salt length.
  int get saltLength => _profile.saltLength;

  /// Bare redacted rendering, byte-exact with the reference's
  /// `Debug` impl.
  @override
  String toString() => 'ValidatedRsaPssAlgorithmProfile';
}

/// Validate one already-decoded RSA-PSS parameter set against caller policy.
///
/// Validation order is trailer field, salt-work ceiling, then
/// exact profile membership. The result selects no implementation
/// and proves no signature.
ValidatedRsaPssAlgorithmProfile validateRsaPssAlgorithmParameters(
  RsaPssAlgorithmParameters parameters,
  RsaPssAlgorithmPolicy policy,
) {
  if (parameters.trailerField != rsaPssTrailerFieldBc) {
    throw const RsaPssAlgorithmValidationError(UnsupportedTrailerField());
  }
  if (parameters.profile.saltLength > policy.maximumSaltBytes) {
    throw const RsaPssAlgorithmValidationError(SaltLengthExceedsMaximum());
  }
  if (!policy.allowedProfiles.contains(parameters.profile)) {
    throw const RsaPssAlgorithmValidationError(ProfileNotAllowed());
  }
  return ValidatedRsaPssAlgorithmProfile._(parameters.profile);
}
