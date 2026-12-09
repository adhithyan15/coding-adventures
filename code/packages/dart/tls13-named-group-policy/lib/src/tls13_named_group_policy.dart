// SPDX-License-Identifier: Apache-2.0
//
// Data-driven TLS 1.3 named-group policy and immutable
// parameters. This library deliberately stops at policy
// metadata: it parses no key share, generates no secret, and
// provides no TLS.

/// Number of named groups recognized by this package.
const int supportedNamedGroupCount = 2;

/// Repository-targeted key-agreement algorithm identifiers.
///
/// These are routing metadata. Possessing one does not prove
/// that an implementation exists or is suitable for production
/// use.
enum KeyAgreementAlgorithm {
  /// ECDH over the NIST P-256 curve.
  ecdhSecp256r1,

  /// X25519 scalar multiplication as used by TLS named group `0x001d`.
  x25519,
}

/// Named groups with reviewed standard parameter descriptors.
enum NamedGroup {
  /// ECDH over secp256r1 (`0x0017`).
  secp256r1(0x0017, 0),

  /// X25519 (`0x001d`).
  x25519(0x001d, 1);

  const NamedGroup(this.wireId, this.policyIndex);

  /// Decode one exact recognized named-group wire identifier.
  ///
  /// Out-of-range integers (including negatives, which the
  /// reference's `u16` cannot represent) miss the two known
  /// identifiers and fail closed.
  static NamedGroup fromWireId(int wireId) => switch (wireId) {
        0x0017 => NamedGroup.secp256r1,
        0x001d => NamedGroup.x25519,
        _ => throw const UnknownNamedGroup(),
      };

  /// This group's two-byte TLS wire identifier.
  final int wireId;

  final int policyIndex;

  /// The immutable standard parameters bound to this group.
  NamedGroupParameters get parameters => switch (this) {
        NamedGroup.secp256r1 => const NamedGroupParameters._(
            NamedGroup.secp256r1,
            KeyAgreementAlgorithm.ecdhSecp256r1,
            65,
            32,
          ),
        NamedGroup.x25519 => const NamedGroupParameters._(
            NamedGroup.x25519, KeyAgreementAlgorithm.x25519, 32, 32),
      };
}

/// Immutable RFC-bound parameters for one recognized group.
///
/// Fields are private so callers cannot associate a standard
/// wire identifier with different algorithm or length metadata.
final class NamedGroupParameters {
  const NamedGroupParameters._(
    this.group,
    this.keyAgreement,
    this.keyExchangeLength,
    this.sharedSecretLength,
  );

  final NamedGroup group;
  final KeyAgreementAlgorithm keyAgreement;
  final int keyExchangeLength;
  final int sharedSecretLength;

  // Parameters are pure functions of the group (the only two
  // instances come from `NamedGroup.parameters`), so group
  // equality is exactly structural equality; comparing the
  // derived fields would leave provably-dead arms.
  @override
  bool operator ==(Object other) =>
      other is NamedGroupParameters && other.group == group;

  @override
  int get hashCode => group.hashCode;

  /// Byte-exact with the reference's derived `Debug`.
  @override
  String toString() => 'NamedGroupParameters { group: ${_groupDebug(group)}, '
      'key_agreement: ${_algorithmDebug(keyAgreement)}, '
      'key_exchange_length: $keyExchangeLength, '
      'shared_secret_length: $sharedSecretLength }';

  static String _groupDebug(NamedGroup group) => switch (group) {
        NamedGroup.secp256r1 => 'Secp256r1',
        NamedGroup.x25519 => 'X25519',
      };

  static String _algorithmDebug(KeyAgreementAlgorithm algorithm) =>
      switch (algorithm) {
        KeyAgreementAlgorithm.ecdhSecp256r1 => 'EcdhSecp256r1',
        KeyAgreementAlgorithm.x25519 => 'X25519',
      };
}

/// Stable named-group policy failures.
///
/// Errors retain neither wire identifiers nor observed lengths.
sealed class PolicyError implements Exception {
  const PolicyError();
}

/// The wire identifier has no reviewed parameter descriptor.
final class UnknownNamedGroup extends PolicyError {
  const UnknownNamedGroup();

  @override
  bool operator ==(Object other) => other is UnknownNamedGroup;

  @override
  int get hashCode => 0;

  @override
  String toString() => 'unknown TLS named group';
}

/// The caller attempted to construct a policy with no groups.
final class EmptyPolicy extends PolicyError {
  const EmptyPolicy();

  @override
  bool operator ==(Object other) => other is EmptyPolicy;

  @override
  int get hashCode => 1;

  @override
  String toString() => 'empty TLS named-group policy';
}

/// The caller repeated a group in one allowlist.
final class DuplicateNamedGroup extends PolicyError {
  const DuplicateNamedGroup();

  @override
  bool operator ==(Object other) => other is DuplicateNamedGroup;

  @override
  int get hashCode => 2;

  @override
  String toString() => 'duplicate TLS named group';
}

/// A known group was not present in the caller's allowlist.
final class DisallowedNamedGroup extends PolicyError {
  const DisallowedNamedGroup();

  @override
  bool operator ==(Object other) => other is DisallowedNamedGroup;

  @override
  int get hashCode => 3;

  @override
  String toString() => 'TLS named group is not allowed';
}

/// A key-exchange value did not match the selected group's exact length.
final class InvalidKeyExchangeLength extends PolicyError {
  const InvalidKeyExchangeLength();

  @override
  bool operator ==(Object other) => other is InvalidKeyExchangeLength;

  @override
  int get hashCode => 4;

  @override
  String toString() => 'invalid TLS named-group key-exchange length';
}

/// A derived shared secret did not match the selected group's exact length.
final class InvalidSharedSecretLength extends PolicyError {
  const InvalidSharedSecretLength();

  @override
  bool operator ==(Object other) => other is InvalidSharedSecretLength;

  @override
  int get hashCode => 5;

  @override
  String toString() => 'invalid TLS named-group shared-secret length';
}

/// Allocation-free allowlist for recognized named groups.
final class NamedGroupPolicy {
  const NamedGroupPolicy._(this._secp256r1, this._x25519);

  /// Validate a non-empty, duplicate-free group allowlist.
  factory NamedGroupPolicy(List<NamedGroup> groups) {
    if (groups.isEmpty) {
      throw const EmptyPolicy();
    }

    var secp256r1 = false;
    var x25519 = false;
    for (final group in groups) {
      switch (group) {
        case NamedGroup.secp256r1:
          if (secp256r1) {
            throw const DuplicateNamedGroup();
          }
          secp256r1 = true;
        case NamedGroup.x25519:
          if (x25519) {
            throw const DuplicateNamedGroup();
          }
          x25519 = true;
      }
    }
    return NamedGroupPolicy._(secp256r1, x25519);
  }

  final bool _secp256r1;
  final bool _x25519;

  /// Select one exact wire identifier already authorized by this policy.
  SelectedNamedGroup select(int wireId) {
    final group = NamedGroup.fromWireId(wireId);
    if (!allows(group)) {
      throw const DisallowedNamedGroup();
    }
    return SelectedNamedGroup._(group.parameters);
  }

  /// Return whether one typed group is in this policy.
  bool allows(NamedGroup group) => switch (group) {
        NamedGroup.secp256r1 => _secp256r1,
        NamedGroup.x25519 => _x25519,
      };

  @override
  bool operator ==(Object other) =>
      other is NamedGroupPolicy &&
      other._secp256r1 == _secp256r1 &&
      other._x25519 == _x25519;

  @override
  int get hashCode => Object.hash(_secp256r1, _x25519);

  /// Byte-exact with the reference's derived `Debug`.
  @override
  String toString() => 'NamedGroupPolicy { allowed: [$_secp256r1, $_x25519] }';
}

/// One policy-authorized group with all routing and length metadata bound.
final class SelectedNamedGroup {
  const SelectedNamedGroup._(this.parameters);

  /// The immutable standard descriptor.
  final NamedGroupParameters parameters;

  /// Validate the exact public key-exchange length for this selected group.
  void validateKeyExchangeLength(int length) {
    if (length != parameters.keyExchangeLength) {
      throw const InvalidKeyExchangeLength();
    }
  }

  /// Validate the exact derived shared-secret length for this selected group.
  void validateSharedSecretLength(int length) {
    if (length != parameters.sharedSecretLength) {
      throw const InvalidSharedSecretLength();
    }
  }

  @override
  bool operator ==(Object other) =>
      other is SelectedNamedGroup && other.parameters == parameters;

  @override
  int get hashCode => parameters.hashCode;

  /// Byte-exact with the reference's derived `Debug`.
  @override
  String toString() => 'SelectedNamedGroup { parameters: $parameters }';
}
