library;

// SPDX-License-Identifier: Apache-2.0
//
// Bounded TLS 1.3 no-PSK server-flight sequencing.
//
// After a caller has validated a no-PSK `ServerHello`, the TLS 1.3 server
// authentication flight is `EncryptedExtensions`, an optional
// `CertificateRequest`, `Certificate`, `CertificateVerify`, and `Finished`.
// This library advances only that public message-type sequence and retains
// whether the server requested client authentication.
//
// It does not establish that a `ServerHello` selected no PSK, decode a body,
// update a transcript, authenticate a message, process certificates, access
// credentials, invoke cryptography, send an alert, protect records, or perform
// I/O. Completion is ordering evidence only, not handshake authentication.

import 'package:coding_adventures_tls13_handshake/tls13_handshake.dart';

/// The next expected position in a no-PSK server authentication flight.
enum ServerFlightState {
  /// No server-flight message has been accepted yet.
  expectEncryptedExtensions,

  /// Encrypted extensions were accepted; client auth may be requested once.
  expectCertificateRequestOrCertificate,

  /// A certificate request was accepted; the server certificate is next.
  expectCertificate,

  /// The server certificate was accepted; its proof is next.
  expectCertificateVerify,

  /// The server certificate proof was accepted; Finished is next.
  expectFinished,

  /// Every required server-flight message was accepted exactly once.
  complete;

  /// The reference `{:?}` spelling.
  String get debugName => switch (this) {
        ServerFlightState.expectEncryptedExtensions =>
          'ExpectEncryptedExtensions',
        ServerFlightState.expectCertificateRequestOrCertificate =>
          'ExpectCertificateRequestOrCertificate',
        ServerFlightState.expectCertificate => 'ExpectCertificate',
        ServerFlightState.expectCertificateVerify => 'ExpectCertificateVerify',
        ServerFlightState.expectFinished => 'ExpectFinished',
        ServerFlightState.complete => 'Complete',
      };
}

/// Stable payload-free no-PSK server-flight failure categories.
enum ServerFlightErrorKind {
  /// The received recognized type was not valid in the current state.
  unexpectedMessage,

  /// A message was presented after the server flight completed.
  alreadyComplete;

  /// The reference `{:?}` spelling.
  String get debugName => switch (this) {
        ServerFlightErrorKind.unexpectedMessage => 'UnexpectedMessage',
        ServerFlightErrorKind.alreadyComplete => 'AlreadyComplete',
      };
}

/// One failure that retains no received message type or peer bytes.
final class ServerFlightError implements Exception {
  const ServerFlightError(this.kind);

  final ServerFlightErrorKind kind;

  @override
  bool operator ==(Object other) =>
      other is ServerFlightError && other.kind == kind;

  @override
  int get hashCode => kind.hashCode;

  /// The reference's `Display` rendering: Dart has a single
  /// rendering channel, so `Display` wins over `Debug`; the
  /// embedded kind spelling is the reference `{:?}`.
  @override
  String toString() => 'TLS 1.3 no-PSK server-flight error ${kind.debugName}';
}

/// Mutable ordering policy for one no-PSK server authentication flight.
final class NoPskServerFlight {
  /// Start immediately after a separately validated no-PSK `ServerHello`.
  NoPskServerFlight()
      : _state = ServerFlightState.expectEncryptedExtensions,
        _clientAuthenticationRequested = false;

  ServerFlightState _state;
  bool _clientAuthenticationRequested;

  /// Return the next expected server-flight position.
  ServerFlightState get state => _state;

  /// Return whether one accepted `CertificateRequest` requires a client reply.
  bool get clientAuthenticationRequested => _clientAuthenticationRequested;

  /// Return whether all required server-flight types were accepted in order.
  bool get isComplete => _state == ServerFlightState.complete;

  /// Accept one already decoded core handshake-message type.
  ///
  /// Unexpected input throws a payload-free error without changing the
  /// current state or the retained client-authentication requirement.
  /// Returns the next expected position.
  ServerFlightState accept(Tls13HandshakeType received) {
    if (isComplete) {
      throw const ServerFlightError(ServerFlightErrorKind.alreadyComplete);
    }

    final (nextState, clientAuthenticationRequested) =
        switch ((_state, received)) {
      (
        ServerFlightState.expectEncryptedExtensions,
        Tls13HandshakeType.encryptedExtensions,
      ) =>
        (ServerFlightState.expectCertificateRequestOrCertificate, false),
      (
        ServerFlightState.expectCertificateRequestOrCertificate,
        Tls13HandshakeType.certificateRequest,
      ) =>
        (ServerFlightState.expectCertificate, true),
      (
        ServerFlightState.expectCertificateRequestOrCertificate,
        Tls13HandshakeType.certificate,
      ) =>
        (ServerFlightState.expectCertificateVerify, false),
      (
        ServerFlightState.expectCertificate,
        Tls13HandshakeType.certificate,
      ) =>
        (
          ServerFlightState.expectCertificateVerify,
          _clientAuthenticationRequested
        ),
      (
        ServerFlightState.expectCertificateVerify,
        Tls13HandshakeType.certificateVerify,
      ) =>
        (ServerFlightState.expectFinished, _clientAuthenticationRequested),
      (
        ServerFlightState.expectFinished,
        Tls13HandshakeType.finished,
      ) =>
        (ServerFlightState.complete, _clientAuthenticationRequested),
      _ => throw const ServerFlightError(
          ServerFlightErrorKind.unexpectedMessage,
        ),
    };

    _state = nextState;
    _clientAuthenticationRequested = clientAuthenticationRequested;
    return nextState;
  }

  @override
  bool operator ==(Object other) =>
      other is NoPskServerFlight &&
      other._state == _state &&
      other._clientAuthenticationRequested == _clientAuthenticationRequested;

  @override
  int get hashCode => Object.hash(_state, _clientAuthenticationRequested);

  /// Byte-exact with the reference's derived `Debug`.
  @override
  String toString() => 'NoPskServerFlight { state: ${_state.debugName}, '
      'client_authentication_requested: $_clientAuthenticationRequested }';
}
