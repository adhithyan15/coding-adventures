library;

// SPDX-License-Identifier: Apache-2.0
//
// Exact TLS 1.3 X25519 key-share binding.
//
// This package composes one decoded ServerHello key share, its exact retained
// ClientHello offer, and one caller-owned X25519 private scalar. The scalar's
// derived public key must match the exact offered X25519 public share before
// the decoded server public share can reach repository-owned X25519 execution.
//
// This boundary does not generate, own, or wipe the caller's private scalar.

import 'dart:typed_data';

import 'package:coding_adventures_ct_compare/coding_adventures_ct_compare.dart';
import 'package:coding_adventures_tls13_key_share/tls13_key_share.dart';
import 'package:coding_adventures_tls13_named_group_policy/tls13_named_group_policy.dart';
import 'package:coding_adventures_tls13_server_hello_retry_selection/tls13_server_hello_retry_selection.dart';
import 'package:coding_adventures_tls13_x25519_key_agreement/tls13_x25519_key_agreement.dart'
    as agreement;
import 'package:coding_adventures_x25519/x25519.dart';

/// Stable key-share binding failure categories retaining no caller payloads.
sealed class KeyShareBindingErrorKind {
  const KeyShareBindingErrorKind();

  /// The reference `{:?}` spelling.
  String get debugName;
}

/// The decoded server share does not route to X25519.
final class UnsupportedSelectedGroup extends KeyShareBindingErrorKind {
  const UnsupportedSelectedGroup();

  @override
  bool operator ==(Object other) => other is UnsupportedSelectedGroup;

  @override
  int get hashCode => 0;

  @override
  String get debugName => 'UnsupportedSelectedGroup';
}

/// The retained offer does not contain the selected client share.
final class SelectedClientShareMissing extends KeyShareBindingErrorKind {
  const SelectedClientShareMissing();

  @override
  bool operator ==(Object other) => other is SelectedClientShareMissing;

  @override
  int get hashCode => 1;

  @override
  String get debugName => 'SelectedClientShareMissing';
}

/// The repository X25519 primitive rejected public-key derivation.
final class ClientPublicKeyDerivationRejected extends KeyShareBindingErrorKind {
  const ClientPublicKeyDerivationRejected();

  @override
  bool operator ==(Object other) => other is ClientPublicKeyDerivationRejected;

  @override
  int get hashCode => 2;

  @override
  String get debugName => 'ClientPublicKeyDerivationRejected';
}

/// The supplied scalar does not produce the retained client public share.
final class PrivateScalarDoesNotMatchOffer extends KeyShareBindingErrorKind {
  const PrivateScalarDoesNotMatchOffer();

  @override
  bool operator ==(Object other) => other is PrivateScalarDoesNotMatchOffer;

  @override
  int get hashCode => 3;

  @override
  String get debugName => 'PrivateScalarDoesNotMatchOffer';
}

/// Selected-group-bound shared-secret derivation failed.
final class KeyAgreementFailure extends KeyShareBindingErrorKind {
  const KeyAgreementFailure(this.kind);

  /// The wrapped key-agreement failure category.
  final agreement.KeyAgreementErrorKind kind;

  @override
  bool operator ==(Object other) =>
      other is KeyAgreementFailure && other.kind == kind;

  @override
  int get hashCode => kind.hashCode;

  @override
  String get debugName => 'KeyAgreement(${_keyAgreementDebug(kind)})';
}

/// A redacted X25519 key-share binding failure.
final class KeyShareBindingError implements Exception {
  const KeyShareBindingError(this.kind);

  /// The stable payload-free failure category.
  final KeyShareBindingErrorKind kind;

  @override
  bool operator ==(Object other) =>
      other is KeyShareBindingError && other.kind == kind;

  @override
  int get hashCode => kind.hashCode;

  /// The reference `{:?}` spelling.
  String get debugName => 'KeyShareBindingError { kind: ${kind.debugName} }';

  /// The reference's `Display` rendering.
  @override
  String toString() =>
      'TLS 1.3 X25519 key-share binding error ${kind.debugName}';
}

/// Bind a caller's X25519 scalar to the exact offered and selected key shares.
///
/// The decoded server share must route to X25519 before
/// `privateScalar`, the retained client public share, the
/// server public share, or `output` are read. A scalar-to-offer
/// mismatch and every downstream failure leave `output`
/// unchanged. On success, call [agreement.X25519SharedSecret.dispose] on
/// the returned view to wipe the complete output array.
///
/// `privateScalar` must hold exactly 32 bytes and `output`
/// exactly 32 bytes; any other length throws the underlying
/// [ArgumentError], since the reference fixed arrays cannot
/// express it.
agreement.X25519SharedSecret deriveBoundX25519SharedSecret(
  DecodedServerKeyShare serverShare,
  Uint8List privateScalar,
  Uint8List output,
) {
  final selectedGroup = serverShare.selectedGroup;
  if (selectedGroup.parameters.keyAgreement != KeyAgreementAlgorithm.x25519) {
    throw const KeyShareBindingError(UnsupportedSelectedGroup());
  }

  // The decoder rejects un-offered server groups, so the
  // selected entry is always present; `firstWhere` without an
  // `orElse` documents that infallibility (a missing entry
  // would throw the collection's StateError rather than
  // masking it as a binding failure). Decoded entries also
  // carry group-exact key-exchange lengths, so the selected
  // X25519 offer is exactly 32 bytes and the reference's
  // infallible conversion needs no Dart check.
  final offered = serverShare.offeredClientShares.entries
      .firstWhere((entry) => entry.selectedGroup == selectedGroup)
      .keyExchange;

  // The reference maps a base-point rejection that cannot fire:
  // clamped scalars lie in [2^254, 2^255), are 0 mod 8, and no
  // multiple of the group order in that range is 0 mod 8, so
  // the ladder never returns all zeros here. The mapping is
  // omitted: a dependency throw would propagate raw and loud.
  // (A non-32-byte scalar throws the primitive's ArgumentError
  // the same way, since the reference fixed array cannot
  // express it.)
  final derivedPublicKey = x25519Base(privateScalar);
  if (!ctEqFixed(derivedPublicKey, offered)) {
    throw const KeyShareBindingError(PrivateScalarDoesNotMatchOffer());
  }

  try {
    return agreement.deriveX25519SharedSecret(
      selectedGroup,
      privateScalar,
      serverShare.keyExchange,
      output,
    );
  } on agreement.KeyAgreementError catch (error) {
    throw KeyShareBindingError(KeyAgreementFailure(error.kind));
  }
}

/// One X25519 secret that remains attached to exact retry-message evidence.
///
/// The shared-secret field retains wipe-on-dispose behavior,
/// while the borrowed message proof prevents later composition
/// from substituting a detached ClientHello offer or ServerHello
/// share.
final class MessageBoundRetryX25519SharedSecret {
  const MessageBoundRetryX25519SharedSecret._(this._messages, this._secret);

  final BoundRetryServerKeyShareMessages _messages;
  final agreement.X25519SharedSecret _secret;

  /// Borrow the exact CH1, HRR, CH2, and final-ServerHello evidence.
  BoundRetryServerKeyShareMessages get messages => _messages;

  /// Borrow the selected-group-bound shared secret.
  agreement.X25519SharedSecret get sharedSecret => _secret;

  /// Wipe the exact caller-owned output array via the route owner.
  ///
  /// This is the manual counterpart of the reference `Drop`
  /// wipe. It is idempotent.
  void dispose() => _secret.dispose();

  /// Byte-exact with the reference's manual `Debug`.
  @override
  String toString() =>
      'MessageBoundRetryX25519SharedSecret { messages: "[RETAINED]", '
      'shared_secret: "[SECRET]" }';
}

/// Derive X25519 only from one exact retained retry-message proof.
///
/// The decoded ServerHello share is obtained internally from
/// `messages`; this API accepts no detached offer, share, or
/// named-group policy. All scalar matching, selected-group
/// routing, output invariants, and secret wiping are delegated
/// to [deriveBoundX25519SharedSecret].
MessageBoundRetryX25519SharedSecret deriveMessageBoundRetryX25519SharedSecret(
  BoundRetryServerKeyShareMessages messages,
  Uint8List privateScalar,
  Uint8List output,
) {
  final sharedSecret = deriveBoundX25519SharedSecret(
    messages.serverShare.serverShare,
    privateScalar,
    output,
  );
  return MessageBoundRetryX25519SharedSecret._(messages, sharedSecret);
}

/// Reference `{:?}` re-spelling for the dependency agreement error.
///
/// The dependency keeps its own spelling private, so this
/// package transcribes it with an exhaustive fail-closed
/// switch.
String _keyAgreementDebug(agreement.KeyAgreementErrorKind kind) =>
    switch (kind) {
      agreement.UnsupportedSelectedGroup() => 'UnsupportedSelectedGroup',
      agreement.NamedGroupPolicyViolation(error: final error) =>
        'NamedGroupPolicy(${_policyDebug(error)})',
      agreement.PeerPublicKeyRejected() => 'PeerPublicKeyRejected',
    };

String _policyDebug(PolicyError error) => switch (error) {
      UnknownNamedGroup() => 'UnknownNamedGroup',
      EmptyPolicy() => 'EmptyPolicy',
      DuplicateNamedGroup() => 'DuplicateNamedGroup',
      DisallowedNamedGroup() => 'DisallowedNamedGroup',
      InvalidKeyExchangeLength() => 'InvalidKeyExchangeLength',
      InvalidSharedSecretLength() => 'InvalidSharedSecretLength',
    };
