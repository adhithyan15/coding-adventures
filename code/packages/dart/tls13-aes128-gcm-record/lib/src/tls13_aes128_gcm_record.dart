library;

// SPDX-License-Identifier: Apache-2.0
//
// Bounded TLS 1.3 AES-128-GCM record protection.
//
// This package composes four already reviewed boundaries without widening any
// of them: selected-suite-bound sequence reservations, TLS inner plaintext,
// exact outer record framing, and fixed-memory AES-128-GCM. Public framing
// and capacity failures occur before nonce consumption. Once a nonce is
// reserved, every result consumes it, including authentication failure.
//
// This is not a TLS connector. It performs no I/O, handshake processing,
// certificate validation, trust decision, revocation check, HTTP action, or
// OAuth effect.

import 'dart:typed_data';

import 'package:coding_adventures_aes_modes/aes_modes.dart';
import 'package:coding_adventures_tls13_cipher_suite_policy/tls13_cipher_suite_policy.dart';
import 'package:coding_adventures_tls13_inner_plaintext/tls13_inner_plaintext.dart';
import 'package:coding_adventures_tls13_record/tls13_record.dart';
import 'package:coding_adventures_tls13_record_protection_state/tls13_record_protection_state.dart';
import 'package:coding_adventures_zeroize/zeroize.dart';

const int _gcmTagLength = 16;
const int _tlsRecordHeaderLength = 5;

/// Stable, payload-free record-protection failure categories.
///
/// The rendering carries the reference `{:?}` spelling via
/// [debugName]; the error type below embeds it in the
/// reference `Display` text (Dart has a single rendering
/// channel).
sealed class RecordProtectionErrorKind {
  const RecordProtectionErrorKind();

  /// The reference `{:?}` spelling.
  String get debugName;
}

/// The state selected a route other than TLS_AES_128_GCM_SHA256.
final class UnsupportedCipherSuite extends RecordProtectionErrorKind {
  const UnsupportedCipherSuite();

  @override
  bool operator ==(Object other) => other is UnsupportedCipherSuite;

  @override
  int get hashCode => 0;

  @override
  String get debugName => 'UnsupportedCipherSuite';
}

/// Bound selected-suite lengths disagreed with the reviewed route.
final class ProtectionInvariantViolation extends RecordProtectionErrorKind {
  const ProtectionInvariantViolation();

  @override
  bool operator ==(Object other) => other is ProtectionInvariantViolation;

  @override
  int get hashCode => 1;

  @override
  String get debugName => 'InvariantViolation';
}

/// Outer TLS record validation failed.
final class RecordFailure extends RecordProtectionErrorKind {
  const RecordFailure(this.kind);

  /// The wrapped record failure category.
  final RecordErrorKind kind;

  @override
  bool operator ==(Object other) =>
      other is RecordFailure && other.kind == kind;

  @override
  int get hashCode => kind.hashCode;

  @override
  String get debugName => 'Record(${kind.debugName})';
}

/// Inner TLS plaintext policy or decoding failed.
final class InnerPlaintextFailure extends RecordProtectionErrorKind {
  const InnerPlaintextFailure(this.kind);

  /// The wrapped inner-plaintext failure category.
  final InnerPlaintextErrorKind kind;

  @override
  bool operator ==(Object other) =>
      other is InnerPlaintextFailure && other.kind == kind;

  @override
  int get hashCode => kind.hashCode;

  @override
  String get debugName => 'InnerPlaintext(${kind.debugName})';
}

/// Nonce reservation or its caller-authorized ceiling failed.
final class StateFailure extends RecordProtectionErrorKind {
  const StateFailure(this.error);

  /// The wrapped reservation failure.
  final RecordProtectionStateError error;

  @override
  bool operator ==(Object other) =>
      other is StateFailure && other.error == error;

  @override
  int get hashCode => error.hashCode;

  @override
  String get debugName => 'State(${error.debugName})';
}

/// The ciphertext fragment could not contain cleartext plus a full tag.
final class CiphertextTooShort extends RecordProtectionErrorKind {
  const CiphertextTooShort();

  @override
  bool operator ==(Object other) => other is CiphertextTooShort;

  @override
  int get hashCode => 5;

  @override
  String get debugName => 'CiphertextTooShort';
}

/// Caller-owned output could not hold the complete result.
final class ProtectionOutputTooSmall extends RecordProtectionErrorKind {
  const ProtectionOutputTooSmall();

  @override
  bool operator ==(Object other) => other is ProtectionOutputTooSmall;

  @override
  int get hashCode => 6;

  @override
  String get debugName => 'OutputTooSmall';
}

/// Checked record-length arithmetic overflowed.
final class ProtectionLengthOverflow extends RecordProtectionErrorKind {
  const ProtectionLengthOverflow();

  @override
  bool operator ==(Object other) => other is ProtectionLengthOverflow;

  @override
  int get hashCode => 7;

  @override
  String get debugName => 'LengthOverflow';
}

/// The record tag did not authenticate.
final class AuthenticationFailed extends RecordProtectionErrorKind {
  const AuthenticationFailed();

  @override
  bool operator ==(Object other) => other is AuthenticationFailed;

  @override
  int get hashCode => 8;

  @override
  String get debugName => 'AuthenticationFailed';
}

/// The fixed-memory AEAD rejected a bound invariant.
final class AeadFailure extends RecordProtectionErrorKind {
  const AeadFailure();

  @override
  bool operator ==(Object other) => other is AeadFailure;

  @override
  int get hashCode => 9;

  @override
  String get debugName => 'AeadFailure';
}

/// One redacted record-protection failure.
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
  String toString() => 'TLS 1.3 AES-128-GCM record error ${kind.debugName}';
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

/// Successful authenticated cleartext retained in caller-owned storage.
///
/// Call [dispose] to clear the exact written prefix; Dart has
/// no destructors to do it on drop.
final class OpenedTls13Record {
  OpenedTls13Record._(
    this._cleartext,
    this._contentType,
    this._contentLength,
    this._paddingLength,
  );

  final Uint8List _cleartext;
  final TlsContentType _contentType;
  final int _contentLength;
  final int _paddingLength;

  /// Return the authenticated protected content type.
  TlsContentType get contentType => _contentType;

  /// Borrow the authenticated content, excluding type and padding.
  Uint8List get content => Uint8List.sublistView(_cleartext, 0, _contentLength);

  /// Return the authenticated zero-padding length.
  int get paddingLength => _paddingLength;

  /// Clear the exact prefix written by the opening operation.
  ///
  /// This is the manual counterpart of the reference `Drop`
  /// wipe. It is idempotent.
  void dispose() => zeroizeBytes(_cleartext);

  /// Byte-exact with the reference's manual `Debug`.
  @override
  String toString() =>
      'OpenedTls13Record { content_type: ${_contentType.debugName}, '
      'content: "[REDACTED]", .. }';
}

void _ensureAes128GcmRoute(RecordProtectionState state) {
  // The AEAD follows from the suite in the policy table (the
  // 128 suite binds Aes128Gcm), so the reference's second
  // route disjunct is dead here: checking the suite alone
  // decides the route identically.
  if (state.selectedSuite.parameters.suite != CipherSuite.tlsAes128GcmSha256) {
    throw const RecordProtectionError(UnsupportedCipherSuite());
  }
}

/// Seal one protected content value into one complete TLS 1.3 record.
///
/// Public route, inner-policy, length, and output-capacity
/// failures precede nonce consumption. After successful inner
/// encoding, the used scratch prefix is cleared on every
/// return. A successful reservation is never rolled back.
///
/// Returns the number of record bytes written to `output`.
int sealTls13Aes128GcmRecord(
  RecordProtectionState state,
  Tls13CiphertextPolicy ciphertextPolicy,
  Tls13InnerPlaintextPolicy innerPolicy,
  Tls13Plaintext plaintext,
  Uint8List cleartextScratch,
  Uint8List output,
) {
  _ensureAes128GcmRoute(state);

  final int cleartextLength;
  try {
    cleartextLength = encodeTls13InnerPlaintext(
      innerPolicy,
      plaintext.contentType,
      plaintext.content,
      plaintext.paddingLength,
      cleartextScratch,
    );
  } on InnerPlaintextError catch (error) {
    throw RecordProtectionError(InnerPlaintextFailure(error.kind));
  }
  try {
    final fragmentLength = cleartextLength + _gcmTagLength;
    if (fragmentLength > ciphertextPolicy.maximumFragmentLength) {
      throw const RecordProtectionError(
        RecordFailure(RecordErrorKind.fragmentTooLong),
      );
    }
    final recordLength = _tlsRecordHeaderLength + fragmentLength;
    if (output.length < recordLength) {
      throw const RecordProtectionError(ProtectionOutputTooSmall());
    }
    // Both reference length-overflow arms are dead here: the
    // policy ceiling (at most 2^14 + 256) already bounds the
    // fragment far below the u16 header field, and the
    // 5-byte header addition cannot overflow a Dart integer
    // over memory-sized inputs.
    final versionHigh = (tls13LegacyRecordVersion >> 8) & 0xff;
    final versionLow = tls13LegacyRecordVersion & 0xff;
    final header = Uint8List.fromList([
      TlsContentType.applicationData.wireValue,
      versionHigh,
      versionLow,
      (fragmentLength >> 8) & 0xff,
      fragmentLength & 0xff,
    ]);

    final RecordProtectionReservation reservation;
    try {
      reservation = state.reserveNext();
    } on RecordProtectionStateError catch (error) {
      throw RecordProtectionError(StateFailure(error));
    }
    // The route check plus suite-bound reservation lengths
    // (key 16, nonce 12, tag 16, Aes128Gcm) make the
    // reference's reservation guards dead here.
    final key = reservation.key;
    final nonce = reservation.nonce;

    final headerOutput = Uint8List.sublistView(
      output,
      0,
      _tlsRecordHeaderLength,
    );
    final ciphertextOutput = Uint8List.sublistView(
      output,
      _tlsRecordHeaderLength,
      _tlsRecordHeaderLength + cleartextLength,
    );
    final tagOutput = Uint8List.sublistView(
      output,
      _tlsRecordHeaderLength + cleartextLength,
      recordLength,
    );
    // Every AEAD input is exact by construction (16-byte key,
    // 12-byte nonce, 5-byte header, exact outputs), so the
    // reference's AEAD mappings are dead and omitted: a
    // dependency throw would propagate raw and loud.
    aes128GcmEncryptFixed(
      Uint8List.sublistView(cleartextScratch, 0, cleartextLength),
      key,
      nonce,
      header,
      ciphertextOutput,
      tagOutput,
    );
    headerOutput.setRange(0, _tlsRecordHeaderLength, header);
    return recordLength;
  } finally {
    zeroizeBytes(
      Uint8List.sublistView(cleartextScratch, 0, cleartextLength),
    );
  }
}

/// Authenticate and open one exact TLS 1.3 ciphertext record.
///
/// Exact outer framing and output capacity are validated
/// before reserving a nonce. Authentication failure consumes
/// the reservation while leaving output unchanged. Successful
/// plaintext remains borrowed; call [OpenedTls13Record.dispose]
/// to clear it.
OpenedTls13Record openTls13Aes128GcmRecord(
  RecordProtectionState state,
  Tls13CiphertextPolicy ciphertextPolicy,
  Tls13InnerPlaintextPolicy innerPolicy,
  Uint8List input,
  Uint8List output,
) {
  _ensureAes128GcmRoute(state);
  final Tls13CiphertextRecord record;
  try {
    record = decodeTls13Ciphertext(ciphertextPolicy, input);
  } on RecordError catch (error) {
    throw RecordProtectionError(RecordFailure(error.kind));
  }
  final fragment = record.fragment;
  if (fragment.length <= _gcmTagLength) {
    throw const RecordProtectionError(CiphertextTooShort());
  }
  final cleartextLength = fragment.length - _gcmTagLength;
  if (output.length < cleartextLength) {
    throw const RecordProtectionError(ProtectionOutputTooSmall());
  }

  final RecordProtectionReservation reservation;
  try {
    reservation = state.reserveNext();
  } on RecordProtectionStateError catch (error) {
    throw RecordProtectionError(StateFailure(error));
  }
  // As in seal: the route check plus suite-bound reservation
  // lengths make the reference's guards dead here.
  final key = reservation.key;
  final nonce = reservation.nonce;

  final ciphertext = Uint8List.sublistView(fragment, 0, cleartextLength);
  final tag = Uint8List.sublistView(fragment, cleartextLength);
  final cleartextOutput = Uint8List.sublistView(output, 0, cleartextLength);
  try {
    aes128GcmDecryptFixed(
      ciphertext,
      key,
      nonce,
      Uint8List.sublistView(input, 0, _tlsRecordHeaderLength),
      tag,
      cleartextOutput,
    );
  } on GcmFixedAuthenticationFailed {
    throw const RecordProtectionError(AuthenticationFailed());
  }
  // The remaining AEAD failures are unreachable over exact
  // verified inputs and propagate raw and loud (see seal).

  final Tls13InnerPlaintext decoded;
  try {
    decoded = decodeTls13InnerPlaintext(innerPolicy, cleartextOutput);
  } on InnerPlaintextError catch (error) {
    zeroizeBytes(cleartextOutput);
    throw RecordProtectionError(InnerPlaintextFailure(error.kind));
  }

  return OpenedTls13Record._(
    cleartextOutput,
    decoded.contentType,
    decoded.content.length,
    decoded.paddingLength,
  );
}
