// SPDX-License-Identifier: Apache-2.0
//
// Selected-group-bound TLS 1.3 X25519 execution.
//
// TLS named-group negotiation is useful only if the selected
// group remains attached to the key-agreement implementation
// that consumes it. This library supplies that narrow bridge
// for X25519: it accepts the policy-selected group, refuses
// every other route before reading secret or peer bytes, and
// delegates scalar multiplication to the X25519 primitive.
//
// The shared secret is written into caller-owned fixed
// storage only after all validation and primitive execution
// succeed. The caller's private scalar remains borrowed and
// caller-owned; this package neither generates nor wipes it.

import 'dart:typed_data';

import 'package:coding_adventures_tls13_named_group_policy/tls13_named_group_policy.dart';
import 'package:coding_adventures_x25519/x25519.dart';
import 'package:coding_adventures_zeroize/zeroize.dart';

/// Stable key-agreement failure categories retaining no caller payloads.
sealed class KeyAgreementErrorKind {
  const KeyAgreementErrorKind();

  /// The reference `{:?}` spelling, embedded in the error rendering.
  String get _debug;
}

/// The selected named group does not route to X25519.
final class UnsupportedSelectedGroup extends KeyAgreementErrorKind {
  const UnsupportedSelectedGroup();

  @override
  String get _debug => 'UnsupportedSelectedGroup';

  @override
  bool operator ==(Object other) => other is UnsupportedSelectedGroup;

  @override
  int get hashCode => 0;
}

/// Selected-group length policy rejected peer or derived material.
final class NamedGroupPolicyViolation extends KeyAgreementErrorKind {
  const NamedGroupPolicyViolation(this.error);

  /// The wrapped length-policy failure.
  final PolicyError error;

  @override
  String get _debug => 'NamedGroupPolicy(${_policyDebug(error)})';

  @override
  bool operator ==(Object other) =>
      other is NamedGroupPolicyViolation && other.error == error;

  @override
  int get hashCode => error.hashCode;
}

/// The repository X25519 primitive rejected the peer public key.
final class PeerPublicKeyRejected extends KeyAgreementErrorKind {
  const PeerPublicKeyRejected();

  @override
  String get _debug => 'PeerPublicKeyRejected';

  @override
  bool operator ==(Object other) => other is PeerPublicKeyRejected;

  @override
  int get hashCode => 2;
}

// The dependency `{:?}` spellings, transcribed exhaustively:
// the sealed type keeps this fail-closed.
String _policyDebug(PolicyError error) => switch (error) {
      UnknownNamedGroup() => 'UnknownNamedGroup',
      EmptyPolicy() => 'EmptyPolicy',
      DuplicateNamedGroup() => 'DuplicateNamedGroup',
      DisallowedNamedGroup() => 'DisallowedNamedGroup',
      InvalidKeyExchangeLength() => 'InvalidKeyExchangeLength',
      InvalidSharedSecretLength() => 'InvalidSharedSecretLength',
    };

/// A redacted selected-group-bound key-agreement failure.
///
/// The rendering carries the reference `Display` text (Dart
/// has a single rendering channel).
final class KeyAgreementError implements Exception {
  const KeyAgreementError(this.kind);

  /// The stable payload-free failure category.
  final KeyAgreementErrorKind kind;

  @override
  bool operator ==(Object other) =>
      other is KeyAgreementError && other.kind == kind;

  @override
  int get hashCode => kind.hashCode;

  @override
  String toString() => 'TLS 1.3 key-agreement error ${kind._debug}';
}

/// One selected-group-bound shared secret in caller-owned storage.
///
/// Call [dispose] to wipe the exact caller-owned output array;
/// unlike the reference `Drop`, nothing runs automatically —
/// Dart has no destructor. There is deliberately no value
/// equality: the reference value is neither `Copy` nor `Clone`.
final class X25519SharedSecret {
  X25519SharedSecret._(this._selectedGroup, Uint8List output)
      : _output = ZeroizingBytes(output);

  final SelectedNamedGroup _selectedGroup;
  final ZeroizingBytes _output;

  /// Return the exact policy-selected group used for key agreement.
  SelectedNamedGroup get selectedGroup => _selectedGroup;

  /// Borrow the derived shared-secret bytes. Throws [StateError]
  /// after [dispose].
  Uint8List get asBytes => _output.bytes;

  /// Wipe the exact caller-owned output array. Idempotent.
  void dispose() => _output.dispose();

  /// Whether [dispose] has already run.
  bool get isDisposed => _output.isDisposed;

  @override
  String toString() => 'X25519SharedSecret';
}

/// Derive one X25519 shared secret through the exact selected
/// named group.
///
/// Route and length checks complete before `privateScalar`,
/// `peerKeyExchange`, or `output` are read or changed.
/// Primitive rejection also leaves `output` unchanged. [output]
/// must hold exactly 32 bytes; any other length throws
/// [ArgumentError] after all key-agreement checks pass, since
/// the reference `&mut [u8; 32]` cannot express it. A
/// non-32-byte `privateScalar` likewise throws the primitive's
/// [ArgumentError] at execution time, preserving the
/// reference check order.
X25519SharedSecret deriveX25519SharedSecret(
  SelectedNamedGroup selectedGroup,
  Uint8List privateScalar,
  Uint8List peerKeyExchange,
  Uint8List output,
) {
  if (selectedGroup.parameters.keyAgreement != KeyAgreementAlgorithm.x25519) {
    throw const KeyAgreementError(UnsupportedSelectedGroup());
  }

  try {
    selectedGroup.validateKeyExchangeLength(peerKeyExchange.length);
  } on PolicyError catch (error) {
    throw KeyAgreementError(NamedGroupPolicyViolation(error));
  }
  // The peer length is now proven exactly 32, matching the
  // reference infallible conversion.

  final Uint8List derived;
  try {
    derived = x25519(privateScalar, peerKeyExchange);
  } on X25519LowOrderPoint {
    throw const KeyAgreementError(PeerPublicKeyRejected());
  }
  final guarded = ZeroizingBytes(derived);
  try {
    // The route check pins X25519 (shared-secret length 32)
    // and the primitive returns exactly 32 bytes or throws,
    // so this validation always passes; it still runs to
    // mirror the reference check order.
    selectedGroup.validateSharedSecretLength(derived.length);

    if (output.length != 32) {
      throw ArgumentError.value(
        output,
        'output',
        'must hold exactly 32 bytes',
      );
    }
    output.setRange(0, 32, guarded.bytes);
  } finally {
    guarded.dispose();
  }
  return X25519SharedSecret._(selectedGroup, output);
}
