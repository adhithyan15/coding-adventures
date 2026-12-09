library;

// SPDX-License-Identifier: Apache-2.0
//
// Exact selected-transcript binding for TLS 1.3 Finished verification.
//
// This library snapshots one immutable repository-owned selected transcript and
// passes only that snapshot to one already-derived Finished key. Exact
// selected-suite equality is checked before HMAC work, and successful evidence
// retains the transcript, its snapshot, and the repository-owned Finished
// verdict together. A consuming form owns the selected transcript in its
// success evidence and withholds that state entirely on failure.
//
// It does not decide which handshake encodings entered the transcript, choose
// the correct BaseKey or sender role, sequence a handshake, authenticate a
// certificate, protect records, perform I/O, or provide TLS, HTTPS, HTTP, or
// OAuth authority.

import 'dart:typed_data';

import 'package:coding_adventures_tls13_finished/tls13_finished.dart';
import 'package:coding_adventures_tls13_transcript/tls13_transcript.dart';

/// Stable, payload-free selected-transcript Finished failure categories.
enum TranscriptBoundFinishedErrorKind {
  /// The Finished key and transcript retain different selected suites.
  cipherSuiteMismatch,

  /// The Finished key unexpectedly rejected the transcript-hash algorithm.
  hashMismatch,

  /// The exact peer verify-data length was not Hash.length.
  peerVerifyDataLengthMismatch,

  /// Repository-owned Finished verify-data computation failed.
  finishedComputation,

  /// The peer verify-data did not authenticate the exact transcript snapshot.
  verifyDataMismatch;

  /// The reference `{:?}` spelling.
  String get debugName => switch (this) {
        TranscriptBoundFinishedErrorKind.cipherSuiteMismatch =>
          'CipherSuiteMismatch',
        TranscriptBoundFinishedErrorKind.hashMismatch => 'HashMismatch',
        TranscriptBoundFinishedErrorKind.peerVerifyDataLengthMismatch =>
          'PeerVerifyDataLengthMismatch',
        TranscriptBoundFinishedErrorKind.finishedComputation =>
          'FinishedComputation',
        TranscriptBoundFinishedErrorKind.verifyDataMismatch =>
          'VerifyDataMismatch',
      };
}

/// One redacted selected-transcript Finished verification failure.
final class TranscriptBoundFinishedError implements Exception {
  const TranscriptBoundFinishedError(this.kind);

  final TranscriptBoundFinishedErrorKind kind;

  @override
  bool operator ==(Object other) =>
      other is TranscriptBoundFinishedError && other.kind == kind;

  @override
  int get hashCode => kind.hashCode;

  /// The reference's `Display` rendering: Dart has a single
  /// rendering channel, so `Display` wins over `Debug`; the
  /// embedded kind spelling is the reference `{:?}`.
  @override
  String toString() =>
      'TLS 1.3 transcript-bound Finished error ${kind.debugName}';
}

/// Non-copyable evidence retaining one exact transcript and Finished verdict.
final class VerifiedTranscriptBoundFinished {
  const VerifiedTranscriptBoundFinished._({
    required this.transcript,
    required this.snapshot,
    required this.verification,
  });

  /// Return the exact selected transcript that was snapshot and verified.
  final SelectedTls13Transcript transcript;

  /// Return the exact suite-bound snapshot supplied to Finished verification.
  final TranscriptHash snapshot;

  /// Return the repository-owned Finished verification evidence.
  final VerifiedFinished verification;

  /// Bare redacted rendering, byte-exact with the reference's
  /// `Debug` impl.
  @override
  String toString() => 'VerifiedTranscriptBoundFinished';
}

/// Non-copyable evidence owning one exact transcript and Finished verdict.
///
/// Ownership makes this form suitable for a later consuming handshake state
/// machine: the selected transcript is available only after Finished has
/// authenticated its internally captured snapshot. A failure returns no
/// transcript state for caller retry or reuse.
///
/// Dart cannot move values, so callers must drop the transcript reference
/// after the consuming form, mirroring the reference's ownership transfer.
/// Reuse keeps working on the retained state.
final class OwnedVerifiedTranscriptBoundFinished {
  const OwnedVerifiedTranscriptBoundFinished._({
    required this.transcript,
    required this.snapshot,
    required this.verification,
  });

  /// Borrow the exact selected transcript consumed by verification.
  final SelectedTls13Transcript transcript;

  /// Return the exact suite-bound snapshot supplied to Finished verification.
  final TranscriptHash snapshot;

  /// Return the repository-owned Finished verification evidence.
  final VerifiedFinished verification;

  /// Bare redacted rendering, byte-exact with the reference's
  /// `Debug` impl.
  @override
  String toString() => 'OwnedVerifiedTranscriptBoundFinished';
}

/// Verify peer Finished data only against an internally captured snapshot of
/// the exact selected transcript.
///
/// A selected-suite mismatch fails before snapshotting or HMAC work. On
/// success the immutable transcript borrow prevents that state from advancing
/// while the retained proof is live.
VerifiedTranscriptBoundFinished verifyTranscriptBoundFinished(
  SelectedTls13Transcript transcript,
  FinishedKey finishedKey,
  Uint8List peerVerifyData,
) {
  if (transcript.selectedSuite != finishedKey.selectedSuite) {
    throw const TranscriptBoundFinishedError(
      TranscriptBoundFinishedErrorKind.cipherSuiteMismatch,
    );
  }

  final snapshot = transcript.snapshot();
  final verification = _verifyPeerChecked(
    finishedKey,
    snapshot.asBytes(),
    peerVerifyData,
  );

  return VerifiedTranscriptBoundFinished._(
    transcript: transcript,
    snapshot: snapshot,
    verification: verification,
  );
}

/// Consume one selected transcript and verify peer Finished data against only
/// its internally captured snapshot.
///
/// A selected-suite mismatch fails before snapshotting or HMAC work. Any
/// failure consumes and drops the transcript instead of returning state that a
/// caller could retry or reuse. Success owns the exact transcript together
/// with the snapshot and repository-owned verdict.
OwnedVerifiedTranscriptBoundFinished verifyOwnedTranscriptBoundFinished(
  SelectedTls13Transcript transcript,
  FinishedKey finishedKey,
  Uint8List peerVerifyData,
) {
  if (transcript.selectedSuite != finishedKey.selectedSuite) {
    throw const TranscriptBoundFinishedError(
      TranscriptBoundFinishedErrorKind.cipherSuiteMismatch,
    );
  }

  final snapshot = transcript.snapshot();
  final verification = _verifyPeerChecked(
    finishedKey,
    snapshot.asBytes(),
    peerVerifyData,
  );

  return OwnedVerifiedTranscriptBoundFinished._(
    transcript: transcript,
    snapshot: snapshot,
    verification: verification,
  );
}

VerifiedFinished _verifyPeerChecked(
  FinishedKey finishedKey,
  Uint8List transcriptHash,
  Uint8List peerVerifyData,
) {
  // Only two dependency failures are reachable here, so only two
  // are caught; the rest are provably dead arms, removed with
  // their proofs instead of inert markers:
  //
  // - HashMismatch fires only inside deriveFinishedKey, which
  //   produced this already-live key, so it cannot fire here.
  // - FinishedTranscriptHashLengthMismatch compares the snapshot
  //   length against the key's hash length, which agree because
  //   the selected suites were just proven equal (the suite
  //   determines the hash).
  // - FinishedOutputLengthMismatch fires only inside
  //   writeVerifyData, a different method this path never calls.
  // - KeyDerivationError and MacError are unreachable inside the
  //   dependency itself (its comments prove fixed valid shapes);
  //   should a dependency ever tighten, the raw error still
  //   escapes instead of verifying.
  try {
    return finishedKey.verifyPeer(transcriptHash, peerVerifyData);
  } on PeerVerifyDataLengthMismatch {
    throw const TranscriptBoundFinishedError(
      TranscriptBoundFinishedErrorKind.peerVerifyDataLengthMismatch,
    );
  } on VerifyDataMismatch {
    throw const TranscriptBoundFinishedError(
      TranscriptBoundFinishedErrorKind.verifyDataMismatch,
    );
  }
}
