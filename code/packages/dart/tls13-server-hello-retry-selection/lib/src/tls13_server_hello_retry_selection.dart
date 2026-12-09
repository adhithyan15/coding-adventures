library;

// SPDX-License-Identifier: Apache-2.0
//
// Exact TLS 1.3 HelloRetryRequest-to-ServerHello selection continuity.
//
// A `BoundServerHelloVersionSelection` proves one server message in isolation.
// A retry handshake needs a second relation: the retry and final selections
// must describe one continuous negotiation. This package retains both proofs
// and compares the public fields that must remain stable. It can also attach
// the retry key-share transition to the exact extension data retained by those
// four decoded messages.

import 'dart:typed_data';

import 'package:coding_adventures_tls13_extension_block/tls13_extension_block.dart';
import 'package:coding_adventures_tls13_key_share/tls13_key_share.dart';
import 'package:coding_adventures_tls13_key_share_retry/tls13_key_share_retry.dart';
import 'package:coding_adventures_tls13_named_group_policy/tls13_named_group_policy.dart';
import 'package:coding_adventures_tls13_server_hello_message/tls13_server_hello_message.dart';
import 'package:coding_adventures_tls13_server_hello_version_selection/tls13_server_hello_version_selection.dart';
import 'package:coding_adventures_tls13_supported_groups/tls13_supported_groups.dart';

/// RFC 9846 `key_share` extension type.
const int keyShareExtensionType = 51;

/// Stable continuity failures that retain no handshake or policy payloads.
///
/// Dart carries the `Display` text (single rendering channel);
/// the `{:?}` spelling is exposed as [debugName].
enum ServerHelloRetrySelectionError implements Exception {
  /// The first proof did not retain a HelloRetryRequest.
  expectedHelloRetryRequest(
    'the first retained server message is not HelloRetryRequest',
  ),

  /// The second proof did not retain an ordinary ServerHello.
  expectedServerHello(
    'the final retained server message is not ServerHello',
  ),

  /// The two retained ClientHello random values differed.
  clientRandomChanged(
    'the retained ClientHello random changed after retry',
  ),

  /// The two retained ClientHello legacy session IDs differed.
  legacySessionIdChanged(
    'the retained ClientHello legacy session ID changed after retry',
  ),

  /// The exact cipher-suite offer or its data-driven policy differed.
  cipherSuiteOfferChanged(
    'the retained cipher-suite offer changed after retry',
  ),

  /// The exact supported-version offer differed.
  versionOfferChanged(
    'the retained version offer changed after retry',
  ),

  /// The retained extension-context rule table differed.
  extensionPolicyChanged(
    'the retained extension-context policy changed after retry',
  ),

  /// The policy-authorized cipher-suite descriptor differed.
  cipherSuiteSelectionChanged(
    'the policy-authorized cipher suite changed after retry',
  ),

  /// The selected protocol-version descriptor differed.
  versionSelectionChanged(
    'the selected TLS version changed after retry',
  );

  const ServerHelloRetrySelectionError(this._display);

  final String _display;

  /// The reference `{:?}` spelling.
  String get debugName => switch (this) {
        ServerHelloRetrySelectionError.expectedHelloRetryRequest =>
          'ExpectedHelloRetryRequest',
        ServerHelloRetrySelectionError.expectedServerHello =>
          'ExpectedServerHello',
        ServerHelloRetrySelectionError.clientRandomChanged =>
          'ClientRandomChanged',
        ServerHelloRetrySelectionError.legacySessionIdChanged =>
          'LegacySessionIdChanged',
        ServerHelloRetrySelectionError.cipherSuiteOfferChanged =>
          'CipherSuiteOfferChanged',
        ServerHelloRetrySelectionError.versionOfferChanged =>
          'VersionOfferChanged',
        ServerHelloRetrySelectionError.extensionPolicyChanged =>
          'ExtensionPolicyChanged',
        ServerHelloRetrySelectionError.cipherSuiteSelectionChanged =>
          'CipherSuiteSelectionChanged',
        ServerHelloRetrySelectionError.versionSelectionChanged =>
          'VersionSelectionChanged',
      };

  /// The reference's `Display` rendering.
  @override
  String toString() => _display;
}

/// One retry and final ServerHello pair with stable public selection evidence.
final class BoundServerHelloRetrySelection {
  const BoundServerHelloRetrySelection._(this._retry, this._serverHello);

  final BoundServerHelloVersionSelection _retry;
  final BoundServerHelloVersionSelection _serverHello;

  /// Borrow the exact retained HelloRetryRequest selection proof.
  BoundServerHelloVersionSelection get retry => _retry;

  /// Borrow the exact retained final ServerHello selection proof.
  BoundServerHelloVersionSelection get serverHello => _serverHello;

  /// Byte-exact with the reference's manual `Debug`.
  @override
  String toString() => 'BoundServerHelloRetrySelection { retry: "[RETAINED]", '
      'server_hello: "[RETAINED]", continuity: "[POLICY-BOUND]" }';
}

/// Bind one retained retry selection to one retained final selection.
///
/// The comparison is deliberately complete for every public continuity field
/// exposed by the two prior proofs. Extension-specific ClientHello2 changes
/// remain the responsibility of a later retry-transition policy.
BoundServerHelloRetrySelection bindServerHelloRetrySelection(
  BoundServerHelloVersionSelection retry,
  BoundServerHelloVersionSelection serverHello,
) {
  if (retry.kind != Tls13ServerHelloKind.helloRetryRequest) {
    throw ServerHelloRetrySelectionError.expectedHelloRetryRequest;
  }
  if (serverHello.kind != Tls13ServerHelloKind.serverHello) {
    throw ServerHelloRetrySelectionError.expectedServerHello;
  }

  final retrySelection = retry.selection;
  final finalSelection = serverHello.selection;
  if (!_bytesEqual(
    retrySelection.clientHello.random,
    finalSelection.clientHello.random,
  )) {
    throw ServerHelloRetrySelectionError.clientRandomChanged;
  }
  if (!_bytesEqual(
    retrySelection.clientHello.legacySessionId,
    finalSelection.clientHello.legacySessionId,
  )) {
    throw ServerHelloRetrySelectionError.legacySessionIdChanged;
  }
  if (retrySelection.clientOffer != finalSelection.clientOffer) {
    throw ServerHelloRetrySelectionError.cipherSuiteOfferChanged;
  }
  if (retry.versionOffer != serverHello.versionOffer) {
    throw ServerHelloRetrySelectionError.versionOfferChanged;
  }
  if (retry.extensionPolicy != serverHello.extensionPolicy) {
    throw ServerHelloRetrySelectionError.extensionPolicyChanged;
  }
  if (retrySelection.cipherSuite != finalSelection.cipherSuite) {
    throw ServerHelloRetrySelectionError.cipherSuiteSelectionChanged;
  }
  // The reference's final version-descriptor comparison is dead:
  // both selections carry a `SelectedTls13Version`, which its
  // own lane proves is exactly TLS 1.3 at construction, so the
  // two descriptors always compare equal. The error kind stays
  // for exhaustiveness.

  return BoundServerHelloRetrySelection._(retry, serverHello);
}

/// Stable message-composition failures retaining no public handshake payloads.
///
/// Dart carries the `Display` text (single rendering channel);
/// the `{:?}` spelling is exposed as [debugName].
sealed class RetryKeyShareMessageError implements Exception {
  const RetryKeyShareMessageError();

  /// The reference `{:?}` spelling.
  String get debugName;
}

/// The first ClientHello omitted `supported_groups`.
final class MissingInitialSupportedGroups extends RetryKeyShareMessageError {
  const MissingInitialSupportedGroups();

  @override
  String get debugName => 'MissingInitialSupportedGroups';

  @override
  String toString() => 'the first ClientHello is missing supported_groups';

  @override
  bool operator ==(Object other) => other is MissingInitialSupportedGroups;

  @override
  int get hashCode => 0;
}

/// The first ClientHello omitted `key_share`.
final class MissingInitialClientKeyShare extends RetryKeyShareMessageError {
  const MissingInitialClientKeyShare();

  @override
  String get debugName => 'MissingInitialClientKeyShare';

  @override
  String toString() => 'the first ClientHello is missing key_share';

  @override
  bool operator ==(Object other) => other is MissingInitialClientKeyShare;

  @override
  int get hashCode => 1;
}

/// HelloRetryRequest omitted its selected-group `key_share`.
final class MissingRetryKeyShare extends RetryKeyShareMessageError {
  const MissingRetryKeyShare();

  @override
  String get debugName => 'MissingRetryKeyShare';

  @override
  String toString() => 'HelloRetryRequest is missing key_share';

  @override
  bool operator ==(Object other) => other is MissingRetryKeyShare;

  @override
  int get hashCode => 2;
}

/// The second ClientHello omitted its replacement `key_share`.
final class MissingRetriedClientKeyShare extends RetryKeyShareMessageError {
  const MissingRetriedClientKeyShare();

  @override
  String get debugName => 'MissingRetriedClientKeyShare';

  @override
  String toString() => 'the second ClientHello is missing key_share';

  @override
  bool operator ==(Object other) => other is MissingRetriedClientKeyShare;

  @override
  int get hashCode => 3;
}

/// The final ServerHello omitted its selected `key_share`.
final class MissingFinalServerKeyShare extends RetryKeyShareMessageError {
  const MissingFinalServerKeyShare();

  @override
  String get debugName => 'MissingFinalServerKeyShare';

  @override
  String toString() => 'the final ServerHello is missing key_share';

  @override
  bool operator ==(Object other) => other is MissingFinalServerKeyShare;

  @override
  int get hashCode => 4;
}

/// The exact first-ClientHello supported-group list was malformed.
final class InitialSupportedGroups extends RetryKeyShareMessageError {
  const InitialSupportedGroups(this.cause);

  /// The retained dependency failure (never rendered).
  final NamedGroupListError cause;

  @override
  String get debugName => 'InitialSupportedGroups(${switch (cause) {
        InvalidLimit() => 'InvalidLimit',
        MissingListLength() => 'MissingListLength',
        EmptyList() => 'EmptyList',
        OddListLength() => 'OddListLength',
        ListLengthMismatch() => 'ListLengthMismatch',
        TooManyGroups() => 'TooManyGroups',
      }})';

  @override
  String toString() =>
      'the first ClientHello supported_groups value is invalid';

  @override
  bool operator ==(Object other) =>
      other is InitialSupportedGroups && other.cause == cause;

  @override
  int get hashCode => cause.hashCode;
}

/// The exact first-ClientHello key-share vector was malformed or disallowed.
final class InitialClientKeyShare extends RetryKeyShareMessageError {
  const InitialClientKeyShare(this.cause);

  /// The retained dependency failure category (never rendered).
  final KeyShareErrorKind cause;

  @override
  String get debugName => 'InitialClientKeyShare(${cause.debugName})';

  @override
  String toString() => 'the first ClientHello key_share value is invalid';

  @override
  bool operator ==(Object other) =>
      other is InitialClientKeyShare && other.cause == cause;

  @override
  int get hashCode => cause.hashCode;
}

/// The exact second-ClientHello key-share vector was malformed or disallowed.
final class RetriedClientKeyShare extends RetryKeyShareMessageError {
  const RetriedClientKeyShare(this.cause);

  /// The retained dependency failure category (never rendered).
  final KeyShareErrorKind cause;

  @override
  String get debugName => 'RetriedClientKeyShare(${cause.debugName})';

  @override
  String toString() => 'the second ClientHello key_share value is invalid';

  @override
  bool operator ==(Object other) =>
      other is RetriedClientKeyShare && other.cause == cause;

  @override
  int get hashCode => cause.hashCode;
}

/// The exact retry transition failed public group-policy checks.
final class RetryTransition extends RetryKeyShareMessageError {
  const RetryTransition(this.cause);

  /// The retained dependency failure (never rendered).
  final RetryKeyShareError cause;

  @override
  String get debugName => 'RetryTransition(${cause.debugName})';

  @override
  String toString() => 'the retained retry key-share transition is invalid';

  @override
  bool operator ==(Object other) =>
      other is RetryTransition && other.cause == cause;

  @override
  int get hashCode => cause.hashCode;
}

/// The exact final ServerHello share failed retry-offer binding.
final class FinalServerShareMessage extends RetryKeyShareMessageError {
  const FinalServerShareMessage(this.cause);

  /// The retained dependency failure (never rendered).
  final RetryKeyShareError cause;

  @override
  String get debugName => 'FinalServerShare(${cause.debugName})';

  @override
  String toString() =>
      'the retained final ServerHello key_share value is invalid';

  @override
  bool operator ==(Object other) =>
      other is FinalServerShareMessage && other.cause == cause;

  @override
  int get hashCode => cause.hashCode;
}

/// One retry key-share transition attached to four exact decoded messages.
///
/// The retained named-group policy is the only policy later used to decode the
/// final ServerHello share.
final class BoundRetryKeyShareMessages {
  const BoundRetryKeyShareMessages._(
    this._selection,
    this._namedGroupPolicy,
    this._transition,
  );

  final BoundServerHelloRetrySelection _selection;
  final NamedGroupPolicy _namedGroupPolicy;
  final BoundRetryKeyShare _transition;

  /// Borrow the complete retry-to-final selection proof.
  BoundServerHelloRetrySelection get selection => _selection;

  /// Return the exact named-group policy retained for every key-share decode.
  NamedGroupPolicy get namedGroupPolicy => _namedGroupPolicy;

  /// Borrow the exact retry key-share transition extracted from the messages.
  BoundRetryKeyShare get transition => _transition;

  /// Byte-exact with the reference's manual `Debug`.
  @override
  String toString() => 'BoundRetryKeyShareMessages { selection: "[RETAINED]", '
      'named_group_policy: "[POLICY-BOUND]", transition: "[RETAINED]" }';
}

/// Extract and bind retry key-share evidence from exact retained messages.
///
/// The earlier version-selection proofs have already applied one exact
/// extension-context policy to both ClientHello/server-message pairs. This
/// function therefore performs semantic decoding only after locating types 10
/// and 51 inside those policy-authorized blocks.
BoundRetryKeyShareMessages bindRetryKeyShareMessages(
  BoundServerHelloRetrySelection selection,
  NamedGroupPolicy namedGroupPolicy,
  NamedGroupListLimits supportedGroupLimits,
  KeyShareLimits keyShareLimits,
) {
  final supportedGroupsType = ExtensionType.fromWireValue(
    supportedGroupsExtensionType,
  );
  final keyShareType = ExtensionType.fromWireValue(keyShareExtensionType);
  final initialClientExtensions =
      selection.retry.selection.clientHello.extensions;
  final retryExtensions = selection.retry.selection.serverHello.extensions;
  final retriedClientExtensions =
      selection.serverHello.selection.clientHello.extensions;

  final supportedGroupsEntry = initialClientExtensions.find(
    supportedGroupsType,
  );
  if (supportedGroupsEntry == null) {
    throw const MissingInitialSupportedGroups();
  }
  final initialKeyShareEntry = initialClientExtensions.find(keyShareType);
  if (initialKeyShareEntry == null) {
    throw const MissingInitialClientKeyShare();
  }
  final retryKeyShareEntry = retryExtensions.find(keyShareType);
  if (retryKeyShareEntry == null) {
    throw const MissingRetryKeyShare();
  }
  final retriedKeyShareEntry = retriedClientExtensions.find(keyShareType);
  if (retriedKeyShareEntry == null) {
    throw const MissingRetriedClientKeyShare();
  }

  final NamedGroupList supportedGroups;
  try {
    supportedGroups = decodeSupportedGroups(
      supportedGroupsEntry.data,
      supportedGroupLimits,
    );
  } on NamedGroupListError catch (cause) {
    throw InitialSupportedGroups(cause);
  }
  final DecodedClientKeyShares initialClientShares;
  try {
    initialClientShares = decodeClientKeyShares(
      initialKeyShareEntry.data,
      namedGroupPolicy,
      keyShareLimits,
    );
  } on KeyShareError catch (error) {
    throw InitialClientKeyShare(error.kind);
  }
  final RetrySelectedGroup retrySelection;
  try {
    retrySelection = bindRetrySelectedGroup(
      retryKeyShareEntry.data,
      namedGroupPolicy,
      supportedGroups,
      initialClientShares,
    );
  } on RetryKeyShareError catch (cause) {
    throw RetryTransition(cause);
  }
  final DecodedClientKeyShares retriedClientShares;
  try {
    retriedClientShares = decodeClientKeyShares(
      retriedKeyShareEntry.data,
      namedGroupPolicy,
      keyShareLimits,
    );
  } on KeyShareError catch (error) {
    throw RetriedClientKeyShare(error.kind);
  }
  final BoundRetryKeyShare transition;
  try {
    transition = bindRetriedClientKeyShare(
      retrySelection,
      retriedClientShares,
    );
  } on RetryKeyShareError catch (cause) {
    throw RetryTransition(cause);
  }

  return BoundRetryKeyShareMessages._(
    selection,
    namedGroupPolicy,
    transition,
  );
}

/// Final ServerHello key-share evidence that remains attached to all messages.
final class BoundRetryServerKeyShareMessages {
  const BoundRetryServerKeyShareMessages._(this._messages, this._serverShare);

  final BoundRetryKeyShareMessages _messages;
  final BoundRetryServerKeyShare _serverShare;

  /// Borrow the complete message-bound retry transition.
  BoundRetryKeyShareMessages get messages => _messages;

  /// Borrow the final share decoded from the retained ordinary ServerHello.
  BoundRetryServerKeyShare get serverShare => _serverShare;

  /// Byte-exact with the reference's manual `Debug`.
  @override
  String toString() =>
      'BoundRetryServerKeyShareMessages { messages: "[RETAINED]", '
      'server_share: "[RETAINED]" }';
}

/// Decode the final ServerHello share from the same retained message proof.
BoundRetryServerKeyShareMessages bindFinalServerKeyShareMessage(
  BoundRetryKeyShareMessages messages,
) {
  final keyShareType = ExtensionType.fromWireValue(keyShareExtensionType);
  final serverKeyShareEntry = messages
      .selection.serverHello.selection.serverHello.extensions
      .find(keyShareType);
  if (serverKeyShareEntry == null) {
    throw const MissingFinalServerKeyShare();
  }
  final BoundRetryServerKeyShare serverShare;
  try {
    serverShare = bindRetryServerKeyShare(
      messages.transition,
      serverKeyShareEntry.data,
      messages.namedGroupPolicy,
    );
  } on RetryKeyShareError catch (cause) {
    throw FinalServerShareMessage(cause);
  }

  return BoundRetryServerKeyShareMessages._(messages, serverShare);
}

bool _bytesEqual(Uint8List a, Uint8List b) {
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
