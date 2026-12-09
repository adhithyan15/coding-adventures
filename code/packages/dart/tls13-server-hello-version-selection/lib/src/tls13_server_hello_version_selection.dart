library;

// SPDX-License-Identifier: Apache-2.0
//
// Exact TLS 1.3 ServerHello version and extension-context binding.
//
// `tls13_server_hello_selection` first binds one decoded ServerHello or
// HelloRetryRequest to the exact decoded ClientHello, exact cipher-suite
// offer, and exact session-ID echo. This package carries that non-copyable
// evidence through the next public-data boundary: extension placement,
// response-offer binding, and the mandatory `supported_versions` selection.

import 'dart:typed_data';

import 'package:coding_adventures_tls13_extension_block/tls13_extension_block.dart';
import 'package:coding_adventures_tls13_extension_context_policy/tls13_extension_context_policy.dart';
import 'package:coding_adventures_tls13_server_hello_message/tls13_server_hello_message.dart';
import 'package:coding_adventures_tls13_server_hello_selection/tls13_server_hello_selection.dart';
import 'package:coding_adventures_tls13_supported_versions/tls13_supported_versions.dart';

/// RFC 8446 `supported_versions` extension type.
const int supportedVersionsExtensionType = 43;

/// Stable failures that retain no handshake, extension, version, or policy data.
///
/// Dart carries the `Display` text (single rendering channel);
/// the `{:?}` spelling is exposed as [debugName].
sealed class ServerHelloVersionSelectionError implements Exception {
  const ServerHelloVersionSelectionError();

  /// The reference `{:?}` spelling.
  String get debugName;
}

/// The selected data-driven extension policy rejected either exact block.
final class ExtensionPolicy extends ServerHelloVersionSelectionError {
  const ExtensionPolicy(this.cause);

  /// The retained dependency failure (never rendered).
  final ExtensionContextPolicyError cause;

  @override
  String get debugName => 'ExtensionPolicy(${cause.debugName})';

  @override
  String toString() =>
      'TLS extension context policy rejected ServerHello evidence';

  @override
  bool operator ==(Object other) =>
      other is ExtensionPolicy && other.cause == cause;

  @override
  int get hashCode => cause.hashCode;
}

/// The exact ClientHello omitted its required version offer extension.
final class MissingClientSupportedVersions
    extends ServerHelloVersionSelectionError {
  const MissingClientSupportedVersions();

  @override
  String get debugName => 'MissingClientSupportedVersions';

  @override
  String toString() => 'the exact ClientHello is missing supported_versions';

  @override
  bool operator ==(Object other) => other is MissingClientSupportedVersions;

  @override
  int get hashCode => 0;
}

/// The exact server message omitted its required version selection extension.
final class MissingServerSupportedVersions
    extends ServerHelloVersionSelectionError {
  const MissingServerSupportedVersions();

  @override
  String get debugName => 'MissingServerSupportedVersions';

  @override
  String toString() => 'the exact server message is missing supported_versions';

  @override
  bool operator ==(Object other) => other is MissingServerSupportedVersions;

  @override
  int get hashCode => 1;
}

/// The supplied policy offer did not encode to the exact ClientHello data.
final class ClientVersionOfferMismatch
    extends ServerHelloVersionSelectionError {
  const ClientVersionOfferMismatch();

  @override
  String get debugName => 'ClientVersionOfferMismatch';

  @override
  String toString() => 'version offer does not match the exact ClientHello';

  @override
  bool operator ==(Object other) => other is ClientVersionOfferMismatch;

  @override
  int get hashCode => 2;
}

/// The exact server extension did not select offered, supported TLS 1.3.
final class VersionSelection extends ServerHelloVersionSelectionError {
  const VersionSelection(this.cause);

  /// The retained dependency failure (never rendered).
  final VersionError cause;

  @override
  String get debugName => 'VersionSelection(${cause.debugName})';

  @override
  String toString() => 'server supported_versions selection was not authorized';

  @override
  bool operator ==(Object other) =>
      other is VersionSelection && other.cause == cause;

  @override
  int get hashCode => cause.hashCode;
}

/// One exact ServerHello version selection attached to prior selection evidence.
final class BoundServerHelloVersionSelection {
  const BoundServerHelloVersionSelection._(
    this._selection,
    this._versionOffer,
    this._extensionPolicy,
    this._version,
  );

  final BoundServerHelloSelection _selection;
  final ClientVersionOffer _versionOffer;
  final ExtensionContextPolicy _extensionPolicy;
  final SelectedTls13Version _version;

  /// Borrow the complete earlier ClientHello-to-ServerHello selection proof.
  BoundServerHelloSelection get selection => _selection;

  /// Return whether the retained server message is ordinary or retry-shaped.
  Tls13ServerHelloKind get kind => _selection.kind;

  /// Return the exact ClientHello version offer proven to match retained wire data.
  ClientVersionOffer get versionOffer => _versionOffer;

  /// Return the exact caller-selected context policy used for both messages.
  ExtensionContextPolicy get extensionPolicy => _extensionPolicy;

  /// Return the selected protocol version proven to be exactly TLS 1.3.
  SelectedTls13Version get version => _version;

  /// Byte-exact with the reference's manual `Debug`.
  @override
  String toString() =>
      'BoundServerHelloVersionSelection { selection: "[RETAINED]", '
      'kind: ${_selection.kind.debugName}, '
      'version_offer: "[POLICY-BOUND]", '
      'extension_policy: "[POLICY-BOUND]", version: "[POLICY-BOUND]" }';
}

/// Bind exact extension and TLS 1.3 version evidence to a prior selection.
///
/// Context policy runs before semantic decoding so an extension that is
/// recognized but forbidden in this message cannot become negotiation
/// evidence. The complete detached version offer is then compared against the
/// exact ClientHello extension data before it may authorize the server value.
BoundServerHelloVersionSelection bindServerHelloVersionSelection(
  BoundServerHelloSelection selection,
  ClientVersionOffer versionOffer,
  ExtensionContextPolicy extensionPolicy,
) {
  final clientExtensions = selection.clientHello.extensions;
  final serverExtensions = selection.serverHello.extensions;

  final serverContext = switch (selection.kind) {
    Tls13ServerHelloKind.serverHello => ServerExtensionContext.serverHello,
    Tls13ServerHelloKind.helloRetryRequest =>
      ServerExtensionContext.helloRetryRequest,
  };
  try {
    extensionPolicy.validateServerMessage(
      serverContext,
      serverExtensions,
      clientExtensions,
    );
  } on ExtensionContextPolicyError catch (cause) {
    throw ExtensionPolicy(cause);
  }

  final supportedVersions =
      ExtensionType.fromWireValue(supportedVersionsExtensionType);
  final clientEntry = clientExtensions.find(supportedVersions);
  if (clientEntry == null) {
    throw const MissingClientSupportedVersions();
  }
  final serverEntry = serverExtensions.find(supportedVersions);
  if (serverEntry == null) {
    throw const MissingServerSupportedVersions();
  }

  if (!_offerMatchesClientData(versionOffer, clientEntry.data)) {
    throw const ClientVersionOfferMismatch();
  }

  final SelectedTls13Version version;
  try {
    version = versionOffer.validateServerSelection(serverEntry.data);
  } on VersionError catch (cause) {
    throw VersionSelection(cause);
  }

  return BoundServerHelloVersionSelection._(
    selection,
    versionOffer,
    extensionPolicy,
    version,
  );
}

bool _offerMatchesClientData(ClientVersionOffer offer, Uint8List data) {
  // Validated offers are never empty, so length-equal `data`
  // always carries the length byte: a separate emptiness arm
  // would be dead.
  if (data.length != offer.encodedLength || data[0] != offer.length * 2) {
    return false;
  }

  for (var index = 0; index < offer.length; index++) {
    final wire = (data[1 + 2 * index] << 8) | data[2 + 2 * index];
    if (offer.get(index) != wire) {
      return false;
    }
  }
  return true;
}
