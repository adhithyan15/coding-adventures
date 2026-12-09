library;

// SPDX-License-Identifier: Apache-2.0
//
// Exact TLS 1.3 ServerHello-to-ClientHello selection binding.
//
// A structurally valid `Tls13ServerHello` is not yet an authorized server
// selection. RFC 8446 requires its legacy session ID to echo the client's
// exact value and its cipher suite to come from the client's offer. This
// package makes those relations explicit without parsing either message again.

import 'dart:typed_data';

import 'package:coding_adventures_tls13_cipher_suite_offer/tls13_cipher_suite_offer.dart';
import 'package:coding_adventures_tls13_cipher_suite_policy/tls13_cipher_suite_policy.dart';
import 'package:coding_adventures_tls13_client_hello_message/tls13_client_hello_message.dart';
import 'package:coding_adventures_tls13_server_hello_message/tls13_server_hello_message.dart';

/// Stable binding failures that retain no handshake or policy payloads.
///
/// Dart carries the `Display` text (single rendering channel);
/// the `{:?}` spelling is exposed as [debugName].
sealed class ServerHelloSelectionError implements Exception {
  const ServerHelloSelectionError();

  /// The reference `{:?}` spelling.
  String get debugName;
}

/// The supplied policy offer was not the exact ordered ClientHello vector.
final class ClientOfferMismatch extends ServerHelloSelectionError {
  const ClientOfferMismatch();

  @override
  String get debugName => 'ClientOfferMismatch';

  @override
  String toString() =>
      'cipher-suite offer does not match the exact ClientHello';

  @override
  bool operator ==(Object other) => other is ClientOfferMismatch;

  @override
  int get hashCode => 0;
}

/// The server did not echo the exact ClientHello legacy session ID.
final class LegacySessionIdEchoMismatch extends ServerHelloSelectionError {
  const LegacySessionIdEchoMismatch();

  @override
  String get debugName => 'LegacySessionIdEchoMismatch';

  @override
  String toString() =>
      'ServerHello legacy session ID does not match the ClientHello';

  @override
  bool operator ==(Object other) => other is LegacySessionIdEchoMismatch;

  @override
  int get hashCode => 1;
}

/// The exact client offer or its policy rejected the server's selection.
final class CipherSuiteSelection extends ServerHelloSelectionError {
  const CipherSuiteSelection(this.cause);

  /// The retained dependency failure (never rendered).
  final CipherSuiteOfferError cause;

  @override
  String get debugName => 'CipherSuiteSelection(${switch (cause) {
        EmptyOffer() => 'EmptyOffer',
        TooManyCipherSuites() => 'TooManyCipherSuites',
        // NOTE: the Dart class names differ from the reference
        // `{:?}` spellings re-spelled here.
        DuplicateOfferCipherSuite() => 'DuplicateCipherSuite',
        NoPolicyAuthorizedCipherSuite() => 'NoPolicyAuthorizedCipherSuite',
        OfferOutputTooSmall() => 'OutputTooSmall',
        UnofferedServerSelection() => 'UnofferedServerSelection',
        PolicyRejectedServerSelection(:final error) =>
          'PolicyRejectedServerSelection(${switch (error) {
            PolicyError.unknownCipherSuite => 'UnknownCipherSuite',
            PolicyError.emptyPolicy => 'EmptyPolicy',
            PolicyError.duplicateCipherSuite => 'DuplicateCipherSuite',
            PolicyError.invalidRecordLimit => 'InvalidRecordLimit',
            PolicyError.recordLimitExceeded => 'RecordLimitExceeded',
            PolicyError.disallowedCipherSuite => 'DisallowedCipherSuite',
          }})',
      }})';

  @override
  String toString() => 'ServerHello cipher-suite selection was not authorized';

  @override
  bool operator ==(Object other) =>
      other is CipherSuiteSelection && other.cause == cause;

  @override
  int get hashCode => cause.hashCode;
}

/// Public negotiated selection bound to one exact ClientHello.
///
/// All three inputs are retained so later composition cannot
/// substitute independently decoded messages or a different
/// offer after this check.
final class BoundServerHelloSelection {
  const BoundServerHelloSelection._(
    this._clientHello,
    this._clientOffer,
    this._serverHello,
    this._cipherSuite,
  );

  final ClientHelloMessage _clientHello;
  final ClientCipherSuiteOffer _clientOffer;
  final Tls13ServerHello _serverHello;
  final SelectedCipherSuite _cipherSuite;

  /// Borrow the exact decoded ClientHello retained by this binding.
  ClientHelloMessage get clientHello => _clientHello;

  /// Return the exact policy-bearing offer retained by this binding.
  ClientCipherSuiteOffer get clientOffer => _clientOffer;

  /// Borrow the exact decoded ServerHello retained by this binding.
  Tls13ServerHello get serverHello => _serverHello;

  /// Return whether the decoded wire message was ordinary or a retry request.
  Tls13ServerHelloKind get kind => _serverHello.kind;

  /// Return the policy-authorized suite and its complete algorithm descriptor.
  SelectedCipherSuite get cipherSuite => _cipherSuite;

  /// Byte-exact with the reference's manual `Debug`.
  @override
  String toString() =>
      'BoundServerHelloSelection { client_hello: "[RETAINED]", '
      'client_offer: "[POLICY-BOUND]", server_hello: "[RETAINED]", '
      'kind: ${_serverHello.kind.debugName}, '
      'cipher_suite: "[POLICY-BOUND]" }';
}

/// Bind one decoded ServerHello selection to the exact decoded ClientHello.
///
/// The comparison is deliberately ordered and complete. Merely proving that
/// the server's identifier occurs in both inputs would permit a caller to
/// substitute a different policy-bearing offer and silently change which
/// client advertisement the policy evidence describes.
BoundServerHelloSelection bindServerHelloSelection(
  ClientHelloMessage clientHello,
  ClientCipherSuiteOffer clientOffer,
  Tls13ServerHello serverHello,
) {
  if (clientOffer.length != clientHello.cipherSuiteCount) {
    throw const ClientOfferMismatch();
  }
  final wireSuites = clientHello.cipherSuites.toList();
  for (var index = 0; index < wireSuites.length; index++) {
    if (clientOffer.get(index) != wireSuites[index]) {
      throw const ClientOfferMismatch();
    }
  }

  if (!_bytesEqual(
    serverHello.sessionIdEcho,
    clientHello.legacySessionId,
  )) {
    throw const LegacySessionIdEchoMismatch();
  }

  final SelectedCipherSuite cipherSuite;
  try {
    cipherSuite = clientOffer.validateServerSelection(
      serverHello.cipherSuite.wireValue,
    );
  } on CipherSuiteOfferError catch (cause) {
    throw CipherSuiteSelection(cause);
  }

  return BoundServerHelloSelection._(
    clientHello,
    clientOffer,
    serverHello,
    cipherSuite,
  );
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
