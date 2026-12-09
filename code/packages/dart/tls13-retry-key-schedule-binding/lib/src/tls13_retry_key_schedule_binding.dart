library;

// SPDX-License-Identifier: Apache-2.0
//
// Exact-message TLS 1.3 retry key-schedule binding.
//
// This package joins a message-bound retry transcript and message-bound X25519
// secret only when they retain the same exact four-message selection proof.
// It accepts no detached message, suite, transcript hash, or secret input.

import 'package:coding_adventures_tls13_key_schedule/tls13_key_schedule.dart';
import 'package:coding_adventures_tls13_retry_transcript_binding/tls13_retry_transcript_binding.dart';
import 'package:coding_adventures_tls13_x25519_key_share_binding/tls13_x25519_key_share_binding.dart';

/// Stable payload-free retry schedule binding failures.
///
/// The rendering carries the reference `Display` text (Dart
/// has a single rendering channel); [debugName] carries the
/// reference `{:?}` spelling.
sealed class RetryKeyScheduleBindingError implements Exception {
  const RetryKeyScheduleBindingError();

  /// The reference `{:?}` spelling.
  String get debugName;
}

/// The transcript and X25519 secret retain different message proofs.
final class MessageProofMismatch extends RetryKeyScheduleBindingError {
  const MessageProofMismatch();

  @override
  bool operator ==(Object other) => other is MessageProofMismatch;

  @override
  int get hashCode => 0;

  @override
  String get debugName => 'MessageProofMismatch';

  @override
  String toString() =>
      'TLS 1.3 retry transcript and shared secret use different message proofs';
}

/// Caller-owned schedule storage retains a different selected suite.
final class BindingCipherSuiteMismatch extends RetryKeyScheduleBindingError {
  const BindingCipherSuiteMismatch();

  @override
  bool operator ==(Object other) => other is BindingCipherSuiteMismatch;

  @override
  int get hashCode => 1;

  @override
  String get debugName => 'CipherSuiteMismatch';

  @override
  String toString() =>
      'TLS 1.3 retry transcript and base-secret storage use different cipher suites';
}

/// Repository-owned base-secret derivation failed.
final class KeyScheduleFailure extends RetryKeyScheduleBindingError {
  const KeyScheduleFailure(this.kind);

  /// The wrapped schedule failure category.
  final KeyScheduleError kind;

  @override
  bool operator ==(Object other) =>
      other is KeyScheduleFailure && other.kind == kind;

  @override
  int get hashCode => kind.hashCode;

  @override
  String get debugName => 'KeySchedule(${kind.debugName})';

  @override
  String toString() => 'TLS 1.3 retry base-secret derivation failed';
}

/// Base secrets attached to the exact retry transcript and X25519 proof.
final class BoundRetryBaseSecrets {
  const BoundRetryBaseSecrets._(
    this._sharedSecret,
    this._transcript,
    this._baseSecrets,
  );

  final MessageBoundRetryX25519SharedSecret _sharedSecret;
  final BoundRetryTranscript _transcript;
  final BaseSecrets _baseSecrets;

  /// Borrow the exact message-bound X25519 secret proof.
  MessageBoundRetryX25519SharedSecret get sharedSecret => _sharedSecret;

  /// Borrow the exact message-bound retry transcript.
  BoundRetryTranscript get transcript => _transcript;

  /// Borrow the base-secret view into caller-owned wipe-on-drop storage.
  BaseSecrets get baseSecrets => _baseSecrets;

  /// Byte-exact with the reference's manual `Debug`.
  @override
  String toString() => 'BoundRetryBaseSecrets { shared_secret: "[SECRET]", '
      'transcript: "[RETAINED]", base_secrets: "[SECRET]" }';
}

/// Bind one exact retry exchange to the repository-owned no-PSK base schedule.
///
/// Proof and suite substitution fail before schedule derivation
/// can clear or write `storage`.
BoundRetryBaseSecrets bindRetryKeySchedule(
  MessageBoundRetryX25519SharedSecret sharedSecret,
  BoundRetryTranscript transcript,
  BaseSecretStorage storage,
) {
  final secretMessages = sharedSecret.messages.messages.selection;
  if (!identical(secretMessages, transcript.messages)) {
    throw const MessageProofMismatch();
  }

  if (storage.selectedSuite != transcript.transcript.selectedSuite) {
    throw const BindingCipherSuiteMismatch();
  }

  // The shared secret is always exactly 32 bytes, so the
  // schedule derivation below is infallible (neither empty nor
  // over the work bound) and the reference's failure mapping
  // is dead and omitted: a dependency throw would propagate
  // raw and loud.
  final baseSecrets = deriveEphemeralBaseSecrets(
    sharedSecret.sharedSecret.asBytes,
    storage,
  );
  return BoundRetryBaseSecrets._(sharedSecret, transcript, baseSecrets);
}
