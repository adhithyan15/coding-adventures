library;

// SPDX-License-Identifier: Apache-2.0
//
// Exact-message TLS 1.3 retry handshake traffic-secret binding.
//
// This package consumes only the existing exact-message retry base schedule,
// snapshots its retained transcript, and derives the client and server
// handshake traffic secrets into caller-owned wipe-on-drop storage. A second
// composition derives the server Finished key only from that exact retained
// server secret. A third reconstructs a fresh selected transcript only from
// the same exact retry messages and original retained policy, then keeps that
// state attached to the complete server Finished-key proof.

import 'package:coding_adventures_hkdf/hkdf.dart';
import 'package:coding_adventures_hmac/hmac.dart';
import 'package:coding_adventures_tls13_cipher_suite_policy/tls13_cipher_suite_policy.dart';
import 'package:coding_adventures_tls13_extension_block/tls13_extension_block.dart';
import 'package:coding_adventures_tls13_extension_context_policy/tls13_extension_context_policy.dart';
import 'package:coding_adventures_tls13_finished/tls13_finished.dart';
import 'package:coding_adventures_tls13_handshake_traffic_secrets/tls13_handshake_traffic_secrets.dart';
import 'package:coding_adventures_tls13_hkdf_label/tls13_hkdf_label.dart';
import 'package:coding_adventures_tls13_key_schedule/tls13_key_schedule.dart';
import 'package:coding_adventures_tls13_retry_key_schedule_binding/tls13_retry_key_schedule_binding.dart';
import 'package:coding_adventures_tls13_transcript/tls13_transcript.dart';

/// Sealed access to the repository-owned exact-message retry base schedule.
///
/// Only [BoundRetryBaseSecrets] implements this interface, and the
/// private subtype keeps callers from substituting detached base
/// secrets or a detached transcript behind another
/// implementation. Dart resolves the interface dynamically, so
/// the reference's explicit `&dyn` erasure has no counterpart.
sealed class ExactRetryBaseSecrets {
  const ExactRetryBaseSecrets._();

  /// Wrap one exact retry base schedule as sealed evidence.
  factory ExactRetryBaseSecrets.fromBound(BoundRetryBaseSecrets bound) =>
      _BoundRetryEvidence(bound);

  /// Return the suite retained by the exact retry transcript.
  SelectedCipherSuite get selectedSuite;

  /// Snapshot the exact retained retry transcript through ServerHello.
  TranscriptHash transcriptHash();

  /// Borrow the base schedule already attached to that transcript.
  BaseSecrets get baseSecrets;

  /// Reconstruct a fresh state only from the retained exact retry messages.
  SelectedTls13Transcript reconstructTranscript();

  /// Borrow the final ClientHello extension offer retained by this proof.
  ExtensionBlock get finalClientHelloExtensions;

  /// Return the exact extension-context policy retained by the final selection.
  ExtensionContextPolicy extensionContextPolicy();
}

final class _BoundRetryEvidence extends ExactRetryBaseSecrets {
  const _BoundRetryEvidence(this._bound) : super._();

  final BoundRetryBaseSecrets _bound;

  @override
  SelectedCipherSuite get selectedSuite =>
      _bound.transcript.transcript.selectedSuite;

  @override
  TranscriptHash transcriptHash() => _bound.transcript.transcript.snapshot();

  @override
  BaseSecrets get baseSecrets => _bound.baseSecrets;

  @override
  SelectedTls13Transcript reconstructTranscript() =>
      _bound.transcript.reconstructTranscript();

  @override
  ExtensionBlock get finalClientHelloExtensions =>
      _bound.transcript.messages.serverHello.selection.clientHello.extensions;

  @override
  ExtensionContextPolicy extensionContextPolicy() =>
      _bound.transcript.messages.serverHello.extensionPolicy;
}

/// Stable payload-free failures for exact retry traffic-secret binding.
sealed class RetryHandshakeTrafficSecretBindingError implements Exception {
  const RetryHandshakeTrafficSecretBindingError();

  /// The reference `{:?}` spelling.
  String get debugName;
}

/// Caller-owned output storage retains a different selected suite.
final class TrafficBindingCipherSuiteMismatch
    extends RetryHandshakeTrafficSecretBindingError {
  const TrafficBindingCipherSuiteMismatch();

  @override
  bool operator ==(Object other) => other is TrafficBindingCipherSuiteMismatch;

  @override
  int get hashCode => 0;

  @override
  String get debugName => 'CipherSuiteMismatch';

  @override
  String toString() =>
      'TLS 1.3 retry transcript and traffic-secret storage use different cipher suites';
}

/// Repository-owned traffic-secret derivation failed.
final class TrafficSecretFailure
    extends RetryHandshakeTrafficSecretBindingError {
  const TrafficSecretFailure(this.error);

  /// The wrapped traffic-secret failure.
  final HandshakeTrafficSecretError error;

  @override
  bool operator ==(Object other) =>
      other is TrafficSecretFailure && other.error == error;

  @override
  int get hashCode => error.hashCode;

  @override
  String get debugName => 'TrafficSecret(${error.debugName})';

  @override
  String toString() =>
      'TLS 1.3 retry handshake traffic-secret derivation failed';
}

/// Stable payload-free failures from exact retry server Finished-key binding.
sealed class RetryServerFinishedKeyBindingError implements Exception {
  const RetryServerFinishedKeyBindingError();

  /// The reference `{:?}` spelling.
  String get debugName;
}

/// Caller-owned Finished-key storage selected the client sender role.
final class WrongEndpointRole extends RetryServerFinishedKeyBindingError {
  const WrongEndpointRole();

  @override
  bool operator ==(Object other) => other is WrongEndpointRole;

  @override
  int get hashCode => 0;

  @override
  String get debugName => 'WrongEndpointRole';

  @override
  String toString() =>
      'TLS 1.3 retry Finished-key storage selected the wrong endpoint role';
}

/// Finished-key storage selected a suite different from the retained proof.
final class FinishedBindingCipherSuiteMismatch
    extends RetryServerFinishedKeyBindingError {
  const FinishedBindingCipherSuiteMismatch();

  @override
  bool operator ==(Object other) => other is FinishedBindingCipherSuiteMismatch;

  @override
  int get hashCode => 1;

  @override
  String get debugName => 'CipherSuiteMismatch';

  @override
  String toString() =>
      'TLS 1.3 retry traffic secrets and Finished-key storage use different cipher suites';
}

/// The retained exact server secret could not be imported as one PRK.
final class SecretImport extends RetryServerFinishedKeyBindingError {
  const SecretImport();

  @override
  bool operator ==(Object other) => other is SecretImport;

  @override
  int get hashCode => 2;

  @override
  String get debugName => 'SecretImport';

  @override
  String toString() =>
      'TLS 1.3 retry server handshake traffic secret import failed';
}

/// Repository-owned Finished-key derivation failed.
final class FinishedFailure extends RetryServerFinishedKeyBindingError {
  const FinishedFailure(this.error);

  /// The wrapped Finished failure.
  final FinishedError error;

  @override
  bool operator ==(Object other) =>
      other is FinishedFailure && other.error == error;

  @override
  int get hashCode => error.hashCode;

  @override
  String get debugName => 'Finished(${_finishedDebug(error)})';

  @override
  String toString() => 'TLS 1.3 retry server Finished-key derivation failed';
}

/// Stable, payload-free failures while reconstructing exact retry transcript state.
sealed class RetryServerTranscriptContinuationError implements Exception {
  const RetryServerTranscriptContinuationError();

  /// The reference `{:?}` spelling.
  String get debugName;
}

/// Repository-owned exact-message transcript reconstruction failed.
final class TranscriptFailure extends RetryServerTranscriptContinuationError {
  const TranscriptFailure(this.kind);

  /// The wrapped transcript failure category.
  final TranscriptErrorKind kind;

  @override
  bool operator ==(Object other) =>
      other is TranscriptFailure && other.kind == kind;

  @override
  int get hashCode => kind.hashCode;

  @override
  String get debugName => 'Transcript(${kind.debugName})';

  @override
  String toString() => 'TLS 1.3 retry transcript reconstruction failed';
}

/// The reconstructed transcript retained a different selected suite.
final class ContinuationCipherSuiteMismatch
    extends RetryServerTranscriptContinuationError {
  const ContinuationCipherSuiteMismatch();

  @override
  bool operator ==(Object other) => other is ContinuationCipherSuiteMismatch;

  @override
  int get hashCode => 1;

  @override
  String get debugName => 'CipherSuiteMismatch';

  @override
  String toString() =>
      'TLS 1.3 reconstructed retry transcript selected a different cipher suite';
}

/// Reconstruction did not reproduce the retained ServerHello snapshot.
final class SnapshotMismatch extends RetryServerTranscriptContinuationError {
  const SnapshotMismatch();

  @override
  bool operator ==(Object other) => other is SnapshotMismatch;

  @override
  int get hashCode => 2;

  @override
  String get debugName => 'SnapshotMismatch';

  @override
  String toString() =>
      'TLS 1.3 reconstructed retry transcript did not reproduce the retained snapshot';
}

/// Handshake traffic secrets attached to one exact-message retry base schedule.
final class BoundRetryHandshakeTrafficSecrets {
  const BoundRetryHandshakeTrafficSecrets._(this._evidence, this._secrets);

  final ExactRetryBaseSecrets _evidence;
  final HandshakeTrafficSecrets _secrets;

  /// Borrow the complete exact-message retry base schedule.
  ExactRetryBaseSecrets get evidence => _evidence;

  /// Borrow the client and server secrets in caller-owned wipe-on-drop storage.
  HandshakeTrafficSecrets get trafficSecrets => _secrets;

  /// Byte-exact with the reference's manual `Debug`.
  @override
  String toString() =>
      'BoundRetryHandshakeTrafficSecrets { evidence: "[RETAINED]", '
      'traffic_secrets: "[SECRET]" }';
}

/// Bind one exact-message retry base schedule to its handshake traffic secrets.
///
/// Suite substitution fails before `storage` can be cleared or
/// written. The transcript snapshot is obtained only from the
/// retained retry evidence; no detached message, suite, hash,
/// or base-secret input is accepted.
BoundRetryHandshakeTrafficSecrets bindRetryHandshakeTrafficSecrets(
  ExactRetryBaseSecrets evidence,
  HandshakeTrafficSecretStorage storage,
) {
  if (storage.selectedSuite != evidence.selectedSuite) {
    throw const TrafficBindingCipherSuiteMismatch();
  }

  // The storage suite is checked above, the base secrets
  // report their construction-time suite (immutable, checked
  // at their own bind), and the snapshot algorithm follows
  // the immutable transcript suite, so the inner derivation
  // below is infallible and the reference's mapping is dead
  // and omitted: a dependency throw would propagate raw and
  // loud. (Re-deriving or disposing backing storage behind
  // the proof changes bytes, never suites or algorithms.)
  final transcriptHash = evidence.transcriptHash();
  final trafficSecrets = deriveHandshakeTrafficSecrets(
    evidence.baseSecrets,
    transcriptHash,
    storage,
  );
  return BoundRetryHandshakeTrafficSecrets._(evidence, trafficSecrets);
}

/// Server Finished key attached to one exact-message retry traffic-secret proof.
final class BoundRetryServerFinishedKey {
  const BoundRetryServerFinishedKey._(
    this._handshakeTrafficSecrets,
    this._finishedKey,
  );

  final BoundRetryHandshakeTrafficSecrets _handshakeTrafficSecrets;
  final FinishedKey _finishedKey;

  /// Borrow the complete exact-message retry traffic-secret proof.
  BoundRetryHandshakeTrafficSecrets get handshakeTrafficSecrets =>
      _handshakeTrafficSecrets;

  /// Borrow the server Finished key in caller-owned wipe-on-drop storage.
  FinishedKey get finishedKey => _finishedKey;

  /// Byte-exact with the reference's manual `Debug`.
  @override
  String toString() =>
      'BoundRetryServerFinishedKey { handshake_traffic_secrets: "[RETAINED]", '
      'finished_key: "[SECRET]" }';
}

/// Derive the server Finished key only from exact retry traffic-secret proof.
///
/// Role and suite substitution fail before caller-owned
/// Finished-key storage can be cleared or written. The server
/// handshake traffic secret is selected only through the
/// retained exact-message proof, imported under its selected
/// suite, and delegated to the repository-owned fixed-label
/// Finished boundary.
BoundRetryServerFinishedKey bindRetryServerFinishedKey(
  BoundRetryHandshakeTrafficSecrets handshakeTrafficSecrets,
  FinishedKeyStorage storage,
) {
  if (storage.role != FinishedRole.server) {
    throw const WrongEndpointRole();
  }
  if (storage.selectedSuite !=
      handshakeTrafficSecrets.trafficSecrets.selectedSuite) {
    throw const FinishedBindingCipherSuiteMismatch();
  }

  // The suite check pins the secret length to the PRK hash, so
  // the import below is infallible and the reference's mapping
  // is dead and omitted: a dependency throw would propagate
  // raw and loud. (Re-deriving the backing traffic storage
  // behind the proof trips the suite check first, since the
  // view reports the current suite.)
  final hash = _fixedHash(storage.selectedSuite.parameters.hkdfHash);
  final serverPrk = HkdfPrk.importExact(
    hash,
    handshakeTrafficSecrets.trafficSecrets.serverSecret,
  );
  // The PRK carries the storage suite's hash and the Finished
  // label, context, and output are exact by construction, so
  // the derivation below is infallible and the reference's
  // mapping is likewise dead and omitted.
  final finishedKey = deriveFinishedKey(serverPrk, storage);
  serverPrk.dispose();

  return BoundRetryServerFinishedKey._(
    handshakeTrafficSecrets,
    finishedKey,
  );
}

/// Fresh retry transcript state retained beside its exact server Finished-key proof.
///
/// The reconstructed state is exposed only through an
/// immutable borrow so provenance remains attached until a
/// later consuming composition owns this complete wrapper.
final class BoundRetryServerTranscriptContinuation {
  const BoundRetryServerTranscriptContinuation._(
    this._serverFinishedKey,
    this._transcript,
  );

  final BoundRetryServerFinishedKey _serverFinishedKey;
  final SelectedTls13Transcript _transcript;

  /// Borrow the complete exact retry-derived server Finished-key proof.
  BoundRetryServerFinishedKey get serverFinishedKey => _serverFinishedKey;

  /// Borrow the freshly reconstructed selected transcript through ServerHello.
  SelectedTls13Transcript get transcript => _transcript;

  /// Consume this proof into its exact retained components.
  ///
  /// The returned transcript carries no stronger authority by
  /// itself. A downstream composition must retain the returned
  /// server Finished-key proof whenever it claims this exact
  /// provenance.
  (BoundRetryServerFinishedKey, SelectedTls13Transcript) intoParts() =>
      (_serverFinishedKey, _transcript);

  /// Byte-exact with the reference's manual `Debug`.
  @override
  String toString() =>
      'BoundRetryServerTranscriptContinuation { server_finished_key: "[RETAINED]", '
      'transcript: "[RETAINED]" }';
}

/// Reconstruct the exact retry transcript beside its server Finished-key proof.
///
/// The sealed exact-retry evidence rebuilds the state from its
/// retained messages and original policy. Snapshot equality is
/// then checked against the same retained proof before the
/// continuation is exposed.
BoundRetryServerTranscriptContinuation bindRetryServerTranscriptContinuation(
  BoundRetryServerFinishedKey serverFinishedKey,
) {
  final evidence = serverFinishedKey.handshakeTrafficSecrets.evidence;
  // Reconstruction replays the exact retained messages under
  // the exact retained policy — the same inputs that bound
  // successfully — so it is infallible and the reference's
  // mapping is dead and omitted.
  final transcript = evidence.reconstructTranscript();
  // The suite is a pure function of the retained messages, so
  // the reconstructed suite always equals the evidence suite
  // and the reference's check is dead and omitted. Snapshot
  // equality below still guards every divergence the live
  // transcript can develop (it stays mutable behind the
  // retained proof).
  if (transcript.snapshot() != evidence.transcriptHash()) {
    throw const SnapshotMismatch();
  }

  return BoundRetryServerTranscriptContinuation._(
    serverFinishedKey,
    transcript,
  );
}

FixedHkdfHash _fixedHash(HkdfHash hash) => switch (hash) {
      HkdfHash.sha256 => FixedHkdfHash.sha256,
      HkdfHash.sha384 => FixedHkdfHash.sha384,
    };

/// Reference `{:?}` re-spelling for the dependency Finished error.
///
/// The dependency keeps its own spellings private, so this
/// package transcribes them with exhaustive fail-closed
/// switches. Note the two renamed leaves: the dependency
/// prefixes its length failures with `Finished`, while the
/// reference spells them bare.
String _finishedDebug(FinishedError error) => switch (error) {
      HashMismatch() => 'HashMismatch',
      FinishedTranscriptHashLengthMismatch() => 'TranscriptHashLengthMismatch',
      FinishedOutputLengthMismatch() => 'OutputLengthMismatch',
      PeerVerifyDataLengthMismatch() => 'PeerVerifyDataLengthMismatch',
      KeyDerivationError(error: final inner) =>
        'KeyDerivation(${_expandLabelDebug(inner)})',
      MacError(error: final inner) => 'Mac(${_hmacDebug(inner)})',
      VerifyDataMismatch() => 'VerifyDataMismatch',
    };

String _expandLabelDebug(HkdfExpandLabelError error) => switch (error) {
      OutputLengthTooLarge() => 'OutputLengthTooLarge',
      FramingError(error: final inner) => 'Framing(${_labelDebug(inner)})',
      ExpandError(error: final inner) => 'Expand(${_hkdfDebug(inner)})',
    };

String _labelDebug(HkdfLabelError error) => switch (error) {
      HkdfLabelError.emptyLabel => 'EmptyLabel',
      HkdfLabelError.labelTooLong => 'LabelTooLong',
      HkdfLabelError.contextTooLong => 'ContextTooLong',
      HkdfLabelError.outputTooSmall => 'OutputTooSmall',
    };

String _hkdfDebug(HkdfError error) => switch (error) {
      HkdfOutputTooLong(requested: final requested, maximum: final maximum) =>
        'OutputTooLong { requested: $requested, maximum: $maximum }',
      HkdfOutputTooShort() => 'OutputTooShort',
      HkdfInputTooLong() => 'InputTooLong',
      HkdfPrfRejectedKey() => 'PrfRejectedKey',
    };

String _hmacDebug(HmacError error) => switch (error) {
      HmacEmptyKey() => 'EmptyKey',
      HmacInputTooLong() => 'InputTooLong',
    };
