library;

// SPDX-License-Identifier: Apache-2.0
//
// TLS 1.3 retry key-share transition evidence.
//
// RFC 9846 permits a server to request one mutually supported key-exchange
// group in `HelloRetryRequest`. The selected group must have appeared in the
// first `supported_groups` list, must not have appeared in the first
// `key_share` list, and must become the only share in the second
// `ClientHello`. The final ServerHello share must then select from that exact
// retained replacement offer.

import 'dart:typed_data';

import 'package:coding_adventures_tls13_key_share/tls13_key_share.dart';
import 'package:coding_adventures_tls13_named_group_policy/tls13_named_group_policy.dart';
import 'package:coding_adventures_tls13_supported_groups/tls13_supported_groups.dart';

/// Stable retry-transition failures retaining no peer or policy payloads.
///
/// Dart carries the `Display` text (single rendering channel);
/// the `{:?}` spelling is exposed as [debugName].
sealed class RetryKeyShareError implements Exception {
  const RetryKeyShareError();

  /// The reference `{:?}` spelling.
  String get debugName;
}

/// HelloRetryRequest key-share extension data was not exactly two bytes.
final class InvalidSelectedGroupLength extends RetryKeyShareError {
  const InvalidSelectedGroupLength();

  @override
  String get debugName => 'InvalidSelectedGroupLength';

  @override
  String toString() => 'invalid HelloRetryRequest selected-group length';

  @override
  bool operator ==(Object other) => other is InvalidSelectedGroupLength;

  @override
  int get hashCode => 0;
}

/// The selected identifier was unknown or disallowed by named-group policy.
final class SelectedGroupPolicyFailure extends RetryKeyShareError {
  const SelectedGroupPolicyFailure(this.cause);

  /// The retained dependency failure (never rendered).
  final PolicyError cause;

  @override
  String get debugName => 'NamedGroupPolicy(${switch (cause) {
        UnknownNamedGroup() => 'UnknownNamedGroup',
        EmptyPolicy() => 'EmptyPolicy',
        DuplicateNamedGroup() => 'DuplicateNamedGroup',
        DisallowedNamedGroup() => 'DisallowedNamedGroup',
        InvalidKeyExchangeLength() => 'InvalidKeyExchangeLength',
        InvalidSharedSecretLength() => 'InvalidSharedSecretLength',
      }})';

  @override
  String toString() =>
      'HelloRetryRequest selected group failed named-group policy';

  @override
  bool operator ==(Object other) =>
      other is SelectedGroupPolicyFailure && other.cause == cause;

  @override
  int get hashCode => cause.hashCode;
}

/// The selected group was absent from the first supported-group list.
final class SelectedGroupNotSupported extends RetryKeyShareError {
  const SelectedGroupNotSupported();

  @override
  String get debugName => 'SelectedGroupNotSupported';

  @override
  String toString() => 'HelloRetryRequest selected an unsupported group';

  @override
  bool operator ==(Object other) => other is SelectedGroupNotSupported;

  @override
  int get hashCode => 1;
}

/// The selected group already had a share in the first ClientHello.
final class SelectedGroupAlreadyOffered extends RetryKeyShareError {
  const SelectedGroupAlreadyOffered();

  @override
  String get debugName => 'SelectedGroupAlreadyOffered';

  @override
  String toString() => 'HelloRetryRequest selected a group already offered';

  @override
  bool operator ==(Object other) => other is SelectedGroupAlreadyOffered;

  @override
  int get hashCode => 2;
}

/// The second ClientHello did not contain exactly one key-share entry.
final class RetriedShareCount extends RetryKeyShareError {
  const RetriedShareCount();

  @override
  String get debugName => 'RetriedShareCount';

  @override
  String toString() => 'retried ClientHello must contain exactly one key share';

  @override
  bool operator ==(Object other) => other is RetriedShareCount;

  @override
  int get hashCode => 3;
}

/// The sole second-ClientHello share used a different group.
final class RetriedGroupMismatch extends RetryKeyShareError {
  const RetriedGroupMismatch();

  @override
  String get debugName => 'RetriedGroupMismatch';

  @override
  String toString() =>
      'retried ClientHello key-share group does not match the retry';

  @override
  bool operator ==(Object other) => other is RetriedGroupMismatch;

  @override
  int get hashCode => 4;
}

/// Final ServerHello key-share decoding or offer binding failed.
final class FinalServerShare extends RetryKeyShareError {
  const FinalServerShare(this.cause);

  /// The retained dependency failure category (never rendered).
  final KeyShareErrorKind cause;

  @override
  String get debugName => 'FinalServerShare(${cause.debugName})';

  @override
  String toString() => 'final ServerHello key share failed retry-offer binding';

  @override
  bool operator ==(Object other) =>
      other is FinalServerShare && other.cause == cause;

  @override
  int get hashCode => cause.hashCode;
}

/// A policy-authorized retry selection bound to the exact first ClientHello
/// group evidence.
///
/// It consumes both decoded lists so later composition cannot silently
/// substitute either one.
final class RetrySelectedGroup {
  const RetrySelectedGroup._(
    this._extensionData,
    this._supportedGroups,
    this._initialClientShares,
    this._selectedGroup,
  );

  final Uint8List _extensionData;
  final NamedGroupList _supportedGroups;
  final DecodedClientKeyShares _initialClientShares;
  final SelectedNamedGroup _selectedGroup;

  /// Borrow the exact two-byte HelloRetryRequest extension data.
  Uint8List get extensionData => _extensionData;

  /// Borrow the exact first-ClientHello supported-group list.
  NamedGroupList get supportedGroups => _supportedGroups;

  /// Borrow the exact first-ClientHello key-share offer.
  DecodedClientKeyShares get initialClientShares => _initialClientShares;

  /// Return the policy-authorized requested group descriptor.
  SelectedNamedGroup get selectedGroup => _selectedGroup;

  /// Byte-exact with the reference's opaque `Debug`.
  @override
  String toString() => 'RetrySelectedGroup';
}

/// Decode and bind one HelloRetryRequest selected group.
///
/// The extension data is exactly the two-byte `NamedGroup` value: unlike the
/// ClientHello list, it has no vector-length prefix. Success consumes and
/// retains the exact first-ClientHello group evidence.
RetrySelectedGroup bindRetrySelectedGroup(
  Uint8List extensionData,
  NamedGroupPolicy policy,
  NamedGroupList supportedGroups,
  DecodedClientKeyShares initialClientShares,
) {
  if (extensionData.length != 2) {
    throw const InvalidSelectedGroupLength();
  }
  final wireGroup = (extensionData[0] << 8) | extensionData[1];
  final SelectedNamedGroup selectedGroup;
  try {
    selectedGroup = policy.select(wireGroup);
  } on PolicyError catch (cause) {
    throw SelectedGroupPolicyFailure(cause);
  }
  if (!supportedGroups.contains(wireGroup)) {
    throw const SelectedGroupNotSupported();
  }
  final selected = selectedGroup.parameters.group;
  if (initialClientShares.entries.any(
    (entry) => entry.selectedGroup.parameters.group == selected,
  )) {
    throw const SelectedGroupAlreadyOffered();
  }

  return RetrySelectedGroup._(
    extensionData,
    supportedGroups,
    initialClientShares,
    selectedGroup,
  );
}

/// Complete retry key-share evidence retaining both ClientHello offers.
///
/// This value proves only the public group transition. In particular, it does
/// not prove how the second entry's public key bytes or private scalar were
/// generated.
final class BoundRetryKeyShare {
  const BoundRetryKeyShare._(this._selection, this._retriedClientShares);

  final RetrySelectedGroup _selection;
  final DecodedClientKeyShares _retriedClientShares;

  /// Borrow the exact retained retry selection and initial evidence.
  RetrySelectedGroup get selection => _selection;

  /// Borrow the exact retained second-ClientHello key-share vector.
  DecodedClientKeyShares get retriedClientShares => _retriedClientShares;

  /// Return the policy-authorized group common to retry and replacement.
  SelectedNamedGroup get selectedGroup => _selection.selectedGroup;

  /// Byte-exact with the reference's opaque `Debug`.
  @override
  String toString() => 'BoundRetryKeyShare';
}

/// Require one second-ClientHello share for exactly the retry-selected group.
BoundRetryKeyShare bindRetriedClientKeyShare(
  RetrySelectedGroup selection,
  DecodedClientKeyShares retriedClientShares,
) {
  if (retriedClientShares.length != 1) {
    throw const RetriedShareCount();
  }
  // Infallible: the count check proves exactly one entry exists.
  final retriedGroup =
      retriedClientShares.entries.first.selectedGroup.parameters.group;
  if (retriedGroup != selection.selectedGroup.parameters.group) {
    throw const RetriedGroupMismatch();
  }

  return BoundRetryKeyShare._(selection, retriedClientShares);
}

/// Final ServerHello key-share evidence bound to one completed retry transition.
///
/// It borrows the completed retry transition and retains the decoded final
/// server share whose offered-client-shares reference points at that
/// transition's exact retained second-ClientHello vector.
final class BoundRetryServerKeyShare {
  const BoundRetryServerKeyShare._(this._transition, this._serverShare);

  final BoundRetryKeyShare _transition;
  final DecodedServerKeyShare _serverShare;

  /// Borrow the exact completed retry transition used for final decoding.
  BoundRetryKeyShare get transition => _transition;

  /// Borrow the exact decoded final ServerHello key share.
  DecodedServerKeyShare get serverShare => _serverShare;

  /// Byte-exact with the reference's opaque `Debug`.
  @override
  String toString() => 'BoundRetryServerKeyShare';
}

/// Decode a final ServerHello share against the transition's exact retry offer.
///
/// Decoding occurs inside this boundary so callers cannot substitute a
/// different client offer between retry validation and final server selection.
BoundRetryServerKeyShare bindRetryServerKeyShare(
  BoundRetryKeyShare transition,
  Uint8List serverExtensionData,
  NamedGroupPolicy policy,
) {
  final DecodedServerKeyShare serverShare;
  try {
    serverShare = decodeServerKeyShare(
      serverExtensionData,
      policy,
      transition.retriedClientShares,
    );
  } on KeyShareError catch (error) {
    throw FinalServerShare(error.kind);
  }

  return BoundRetryServerKeyShare._(transition, serverShare);
}
