library;

// SPDX-License-Identifier: Apache-2.0
//
// Data-driven routing for reviewed TLS 1.3 record protection.
//
// The retained selected suite is the only routing input. The dispatcher
// admits the two repository-owned production record routes and rejects the
// recognized AES-256-GCM suite before parsing, encoding, output mutation, or
// nonce consumption. This package is not a TLS connector.

import 'dart:typed_data';

import 'package:coding_adventures_tls13_aes128_gcm_record/tls13_aes128_gcm_record.dart'
    as aes128;
import 'package:coding_adventures_tls13_chacha20_poly1305_record/tls13_chacha20_poly1305_record.dart'
    as chacha20;
import 'package:coding_adventures_tls13_cipher_suite_policy/tls13_cipher_suite_policy.dart';
import 'package:coding_adventures_tls13_inner_plaintext/tls13_inner_plaintext.dart';
import 'package:coding_adventures_tls13_record/tls13_record.dart';
import 'package:coding_adventures_tls13_record_protection_state/tls13_record_protection_state.dart';

/// Stable, payload-free dispatcher failure categories.
sealed class RecordProtectionErrorKind {
  const RecordProtectionErrorKind();

  /// The reference `{:?}` spelling.
  String get debugName;
}

/// The selected suite has no reviewed repository-owned record route.
final class UnsupportedCipherSuite extends RecordProtectionErrorKind {
  const UnsupportedCipherSuite();

  @override
  bool operator ==(Object other) => other is UnsupportedCipherSuite;

  @override
  int get hashCode => 0;

  @override
  String get debugName => 'UnsupportedCipherSuite';
}

/// The AES-128-GCM route rejected the operation.
final class Aes128GcmFailure extends RecordProtectionErrorKind {
  const Aes128GcmFailure(this.kind);

  /// The wrapped route failure category.
  final aes128.RecordProtectionErrorKind kind;

  @override
  bool operator ==(Object other) =>
      other is Aes128GcmFailure && other.kind == kind;

  @override
  int get hashCode => kind.hashCode;

  @override
  String get debugName => 'Aes128Gcm(${kind.debugName})';
}

/// The ChaCha20-Poly1305 route rejected the operation.
final class Chacha20Poly1305Failure extends RecordProtectionErrorKind {
  const Chacha20Poly1305Failure(this.kind);

  /// The wrapped route failure category.
  final chacha20.RecordProtectionErrorKind kind;

  @override
  bool operator ==(Object other) =>
      other is Chacha20Poly1305Failure && other.kind == kind;

  @override
  int get hashCode => kind.hashCode;

  @override
  String get debugName => 'Chacha20Poly1305(${kind.debugName})';
}

/// One redacted dispatcher failure.
final class RecordProtectionError implements Exception {
  const RecordProtectionError(this.kind);

  /// The stable category without peer or secret bytes.
  final RecordProtectionErrorKind kind;

  @override
  bool operator ==(Object other) =>
      other is RecordProtectionError && other.kind == kind;

  @override
  int get hashCode => kind.hashCode;

  /// The reference `{:?}` spelling.
  String get debugName => 'RecordProtectionError { kind: ${kind.debugName} }';

  /// The reference's `Display` rendering.
  @override
  String toString() => 'TLS 1.3 record routing error ${kind.debugName}';
}

/// Borrowed content and protected framing requested for one sealed record.
final class Tls13Plaintext {
  /// Bind content, its protected type, and requested zero padding.
  const Tls13Plaintext(this.contentType, this.content, this.paddingLength);

  /// The protected content type.
  final TlsContentType contentType;

  /// The borrowed content bytes.
  final Uint8List content;

  /// The requested zero-padding length.
  final int paddingLength;

  /// Byte-exact with the reference's manual `Debug`.
  @override
  String toString() =>
      'Tls13Plaintext { content_type: ${contentType.debugName}, '
      'content: "[REDACTED]", '
      'padding_length: $paddingLength }';
}

/// Algorithm-erased route owner for one opened record.
sealed class _OpenedRoute {
  const _OpenedRoute();
}

final class _AesRoute extends _OpenedRoute {
  const _AesRoute(this.opened);

  final aes128.OpenedTls13Record opened;
}

final class _ChachaRoute extends _OpenedRoute {
  const _ChachaRoute(this.opened);

  final chacha20.OpenedTls13Record opened;
}

enum _SelectedRoute {
  aes128Gcm,
  chacha20Poly1305,
}

/// Algorithm-erased authenticated cleartext retained in caller-owned storage.
///
/// The selected route's private opened-record owner clears the
/// exact authenticated prefix when [dispose] runs; Dart has no
/// destructors to do it on drop.
final class OpenedTls13Record {
  const OpenedTls13Record._(this._route);

  final _OpenedRoute _route;

  /// Return the authenticated protected content type.
  TlsContentType get contentType => switch (_route) {
        _AesRoute(:final opened) => opened.contentType,
        _ChachaRoute(:final opened) => opened.contentType,
      };

  /// Borrow the authenticated content, excluding type and padding.
  Uint8List get content => switch (_route) {
        _AesRoute(:final opened) => opened.content,
        _ChachaRoute(:final opened) => opened.content,
      };

  /// Return the authenticated zero-padding length.
  int get paddingLength => switch (_route) {
        _AesRoute(:final opened) => opened.paddingLength,
        _ChachaRoute(:final opened) => opened.paddingLength,
      };

  /// Clear the exact authenticated prefix via the route owner.
  ///
  /// This is the manual counterpart of the reference `Drop`
  /// wipe. It is idempotent.
  void dispose() {
    switch (_route) {
      case _AesRoute(:final opened):
        opened.dispose();
      case _ChachaRoute(:final opened):
        opened.dispose();
    }
  }

  /// Byte-exact with the reference's manual `Debug`.
  @override
  String toString() =>
      'OpenedTls13Record { content_type: ${contentType.debugName}, '
      'content: "[REDACTED]", '
      'padding_length: $paddingLength }';
}

_SelectedRoute _selectedRoute(RecordProtectionState state) {
  switch (state.selectedSuite.parameters.suite) {
    case CipherSuite.tlsAes128GcmSha256:
      return _SelectedRoute.aes128Gcm;
    case CipherSuite.tlsChacha20Poly1305Sha256:
      return _SelectedRoute.chacha20Poly1305;
    case CipherSuite.tlsAes256GcmSha384:
      throw const RecordProtectionError(UnsupportedCipherSuite());
  }
}

/// Seal one protected content value through the selected reviewed route.
///
/// AES-256-GCM fails before either concrete route sees caller
/// scratch or output. Admitted routes retain their reviewed
/// preflight and nonce-consumption semantics.
///
/// Returns the number of record bytes written to `output`.
int sealTls13Record(
  RecordProtectionState state,
  Tls13CiphertextPolicy ciphertextPolicy,
  Tls13InnerPlaintextPolicy innerPolicy,
  Tls13Plaintext plaintext,
  Uint8List cleartextScratch,
  Uint8List output,
) {
  switch (_selectedRoute(state)) {
    case _SelectedRoute.aes128Gcm:
      try {
        return aes128.sealTls13Aes128GcmRecord(
          state,
          ciphertextPolicy,
          innerPolicy,
          aes128.Tls13Plaintext(
            plaintext.contentType,
            plaintext.content,
            plaintext.paddingLength,
          ),
          cleartextScratch,
          output,
        );
      } on aes128.RecordProtectionError catch (error) {
        throw RecordProtectionError(Aes128GcmFailure(error.kind));
      }
    case _SelectedRoute.chacha20Poly1305:
      try {
        return chacha20.sealTls13Chacha20Record(
          state,
          ciphertextPolicy,
          innerPolicy,
          chacha20.Tls13Plaintext(
            plaintext.contentType,
            plaintext.content,
            plaintext.paddingLength,
          ),
          cleartextScratch,
          output,
        );
      } on chacha20.RecordProtectionError catch (error) {
        throw RecordProtectionError(Chacha20Poly1305Failure(error.kind));
      }
  }
}

/// Authenticate and open one record through the selected reviewed route.
///
/// AES-256-GCM fails before outer-record parsing or
/// caller-output mutation. Admitted routes preserve
/// authentication-before-release and wipe-on-dispose.
OpenedTls13Record openTls13Record(
  RecordProtectionState state,
  Tls13CiphertextPolicy ciphertextPolicy,
  Tls13InnerPlaintextPolicy innerPolicy,
  Uint8List input,
  Uint8List output,
) {
  switch (_selectedRoute(state)) {
    case _SelectedRoute.aes128Gcm:
      try {
        return OpenedTls13Record._(
          _AesRoute(
            aes128.openTls13Aes128GcmRecord(
              state,
              ciphertextPolicy,
              innerPolicy,
              input,
              output,
            ),
          ),
        );
      } on aes128.RecordProtectionError catch (error) {
        throw RecordProtectionError(Aes128GcmFailure(error.kind));
      }
    case _SelectedRoute.chacha20Poly1305:
      try {
        return OpenedTls13Record._(
          _ChachaRoute(
            chacha20.openTls13Chacha20Record(
              state,
              ciphertextPolicy,
              innerPolicy,
              input,
              output,
            ),
          ),
        );
      } on chacha20.RecordProtectionError catch (error) {
        throw RecordProtectionError(Chacha20Poly1305Failure(error.kind));
      }
  }
}
