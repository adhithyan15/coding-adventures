/// Data-driven TLS 1.3 signature-scheme policy.
///
/// The Dart lane of the Rust `tls13-signature-scheme-policy`
/// crate. RFC 8446 assigns separate wire identifiers to each
/// signature algorithm, hash, and public-key encoding
/// combination; keeping those values together in immutable
/// descriptors prevents a later handshake layer from pairing
/// one wire identifier with another scheme's hash, MGF, salt, or
/// key policy. Only the three RSASSA-PSS RSAE schemes are
/// recognized.
library;

/// The number of signature schemes recognized by this package.
const int supportedSignatureSchemeCount = 3;

/// Hash algorithms bound by the recognized TLS signature schemes.
enum SignatureHash {
  /// SHA-256 with a 32-byte output.
  sha256,

  /// SHA-384 with a 48-byte output.
  sha384,

  /// SHA-512 with a 64-byte output.
  sha512,
  ;

  /// The digest output length in bytes.
  int get outputLength => switch (this) {
        SignatureHash.sha256 => 32,
        SignatureHash.sha384 => 48,
        SignatureHash.sha512 => 64,
      };
}

/// Public-key encodings required by recognized schemes.
enum PublicKeyAlgorithm {
  /// X.509 `SubjectPublicKeyInfo` using the `rsaEncryption` OID.
  rsaEncryption,
}

/// The repository-targeted RFC 8446 RSASSA-PSS RSAE schemes.
enum SignatureScheme {
  /// `rsa_pss_rsae_sha256` (`0x0804`).
  rsaPssRsaeSha256,

  /// `rsa_pss_rsae_sha384` (`0x0805`).
  rsaPssRsaeSha384,

  /// `rsa_pss_rsae_sha512` (`0x0806`).
  rsaPssRsaeSha512,
  ;

  /// Decode one exact recognized TLS signature-scheme wire
  /// identifier. Any other value — including values outside the
  /// `u16` range, which the reference's match-all arm also
  /// rejects — throws [UnknownSignatureScheme].
  static SignatureScheme fromWireId(int wireId) => switch (wireId) {
        0x0804 => SignatureScheme.rsaPssRsaeSha256,
        0x0805 => SignatureScheme.rsaPssRsaeSha384,
        0x0806 => SignatureScheme.rsaPssRsaeSha512,
        _ => throw const UnknownSignatureScheme(),
      };

  /// This scheme's two-byte TLS wire identifier.
  int get wireId => switch (this) {
        SignatureScheme.rsaPssRsaeSha256 => 0x0804,
        SignatureScheme.rsaPssRsaeSha384 => 0x0805,
        SignatureScheme.rsaPssRsaeSha512 => 0x0806,
      };

  /// The immutable RFC-bound parameters for this scheme.
  SignatureSchemeParameters get parameters {
    final hash = switch (this) {
      SignatureScheme.rsaPssRsaeSha256 => SignatureHash.sha256,
      SignatureScheme.rsaPssRsaeSha384 => SignatureHash.sha384,
      SignatureScheme.rsaPssRsaeSha512 => SignatureHash.sha512,
    };
    return SignatureSchemeParameters._(
      scheme: this,
      messageHash: hash,
      mgf1Hash: hash,
      publicKeyAlgorithm: PublicKeyAlgorithm.rsaEncryption,
      saltLength: hash.outputLength,
    );
  }
}

/// Immutable parameters bound to one RFC 8446 signature scheme.
///
/// Private fields prevent callers from associating a standard
/// wire identifier with a different hash, mask-generation hash,
/// salt length, or key form.
final class SignatureSchemeParameters {
  const SignatureSchemeParameters._({
    required this.scheme,
    required this.messageHash,
    required this.mgf1Hash,
    required this.publicKeyAlgorithm,
    required this.saltLength,
  });

  /// The scheme to which every remaining field is bound.
  final SignatureScheme scheme;

  /// The hash applied to the complete TLS signature input.
  final SignatureHash messageHash;

  /// The hash used by MGF1.
  final SignatureHash mgf1Hash;

  /// The required certificate public-key algorithm.
  final PublicKeyAlgorithm publicKeyAlgorithm;

  /// The exact RFC-required RSA-PSS salt length in bytes.
  final int saltLength;

  @override
  bool operator ==(Object other) =>
      other is SignatureSchemeParameters &&
      other.scheme == scheme &&
      other.messageHash == messageHash &&
      other.mgf1Hash == mgf1Hash &&
      other.publicKeyAlgorithm == publicKeyAlgorithm &&
      other.saltLength == saltLength;

  @override
  int get hashCode => Object.hash(
      scheme, messageHash, mgf1Hash, publicKeyAlgorithm, saltLength);
}

/// Stable, payload-free signature-scheme policy failures.
///
/// Thrown (rather than returned) following the lane convention
/// for the reference's `Result<_, PolicyError>`.
sealed class PolicyError implements Exception {
  const PolicyError();
}

/// The wire identifier is not one of the recognized RSAE schemes.
final class UnknownSignatureScheme extends PolicyError {
  const UnknownSignatureScheme();

  @override
  bool operator ==(Object other) => other is UnknownSignatureScheme;

  @override
  int get hashCode => 0;

  @override
  String toString() => 'unknown TLS 1.3 signature scheme';
}

/// The caller attempted to construct an empty allowlist.
final class EmptyPolicy extends PolicyError {
  const EmptyPolicy();

  @override
  bool operator ==(Object other) => other is EmptyPolicy;

  @override
  int get hashCode => 1;

  @override
  String toString() => 'empty TLS 1.3 signature-scheme policy';
}

/// The caller repeated one scheme in the ordered allowlist.
final class DuplicateSignatureScheme extends PolicyError {
  const DuplicateSignatureScheme();

  @override
  bool operator ==(Object other) => other is DuplicateSignatureScheme;

  @override
  int get hashCode => 2;

  @override
  String toString() => 'duplicate TLS 1.3 signature scheme';
}

/// A recognized scheme was not present in the caller's allowlist.
final class DisallowedSignatureScheme extends PolicyError {
  const DisallowedSignatureScheme();

  @override
  bool operator ==(Object other) => other is DisallowedSignatureScheme;

  @override
  int get hashCode => 3;

  @override
  String toString() => 'TLS 1.3 signature scheme is not allowed';
}

/// One ordered caller-owned signature-scheme allowlist.
///
/// The policy borrows rather than copies its entries. The order
/// is retained for a later extension encoder; this library
/// neither encodes nor sends an offer.
final class SignatureSchemePolicy {
  const SignatureSchemePolicy._(this._allowed);

  /// Validate a non-empty, duplicate-free ordered allowlist.
  factory SignatureSchemePolicy(List<SignatureScheme> allowed) {
    if (allowed.isEmpty) {
      throw const EmptyPolicy();
    }
    for (var index = 0; index < allowed.length; index++) {
      if (allowed.sublist(0, index).contains(allowed[index])) {
        throw const DuplicateSignatureScheme();
      }
    }
    return SignatureSchemePolicy._(allowed);
  }

  final List<SignatureScheme> _allowed;

  /// The exact caller preference order for later syntax composition.
  List<SignatureScheme> get orderedSchemes => _allowed;

  /// Authorize one exact recognized wire identifier under this policy.
  ///
  /// The result proves only policy membership. It does not prove
  /// that a verifier exists, that a peer used the scheme, or that
  /// a signature is valid.
  AuthorizedSignatureScheme select(int wireId) {
    final scheme = SignatureScheme.fromWireId(wireId);
    if (!_allowed.contains(scheme)) {
      throw const DisallowedSignatureScheme();
    }
    return AuthorizedSignatureScheme._(scheme);
  }

  @override
  bool operator ==(Object other) =>
      other is SignatureSchemePolicy && _schemesEqual(other._allowed, _allowed);

  @override
  int get hashCode => Object.hashAll(_allowed);
}

bool _schemesEqual(List<SignatureScheme> a, List<SignatureScheme> b) {
  if (a.length != b.length) {
    return false;
  }
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) {
      return false;
    }
  }
  return true;
}

/// Policy-only authorization for one recognized scheme.
final class AuthorizedSignatureScheme {
  const AuthorizedSignatureScheme._(this._scheme);

  final SignatureScheme _scheme;

  /// The authorized scheme.
  SignatureScheme get scheme => _scheme;

  /// The immutable RFC parameters bound to the scheme.
  SignatureSchemeParameters get parameters => _scheme.parameters;

  @override
  bool operator ==(Object other) =>
      other is AuthorizedSignatureScheme && other._scheme == _scheme;

  @override
  int get hashCode => _scheme.hashCode;
}
