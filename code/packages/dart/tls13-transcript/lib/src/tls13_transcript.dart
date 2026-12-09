library;

// SPDX-License-Identifier: Apache-2.0
//
// Fixed-memory TLS 1.3 transcript hashing.
//
// TLS hashes the ClientHello before the server-selected cipher suite tells the
// client whether the key schedule uses SHA-256 or SHA-384.  This library keeps
// both repository-owned hash states until selection, then consumes one
// policy-authorized `SelectedCipherSuite` and retains only its bound state.
//
// The caller supplies exact bytes from caller-accepted handshake message
// encodings. Parsing framing and deciding whether a message is valid at the
// current state transition belong to later layers.
// A caller-selected cumulative byte ceiling bounds external work before either
// state changes.

import 'dart:typed_data';

import 'package:coding_adventures_sha256/coding_adventures_sha256.dart'
    as sha256;
import 'package:coding_adventures_sha384/sha384.dart' as sha384;
import 'package:coding_adventures_tls13_cipher_suite_policy/tls13_cipher_suite_policy.dart';

/// SHA-256's FIPS 180-4 byte limit, the stricter admitted transcript bound.
const int tls13MaxTranscriptBytes = (1 << 61) - 1;

/// Stable, payload-free transcript policy and state failures.
enum TranscriptErrorKind {
  /// A cumulative wire-byte ceiling of zero or above the hash bound was used.
  transcriptLimitOutOfRange,

  /// New caller bytes would exceed the configured cumulative ceiling.
  transcriptLimitExceeded,

  /// A repository hash rejected the cumulative FIPS message length.
  hashMessageTooLong,

  /// The synthetic HelloRetryRequest rewrite was requested more than once.
  helloRetryRequestAlreadyApplied;

  /// The reference `{:?}` spelling.
  String get debugName => switch (this) {
        TranscriptErrorKind.transcriptLimitOutOfRange =>
          'TranscriptLimitOutOfRange',
        TranscriptErrorKind.transcriptLimitExceeded =>
          'TranscriptLimitExceeded',
        TranscriptErrorKind.hashMessageTooLong => 'HashMessageTooLong',
        TranscriptErrorKind.helloRetryRequestAlreadyApplied =>
          'HelloRetryRequestAlreadyApplied',
      };
}

/// One redacted transcript failure.
///
/// Only the stable category is retained; no handshake bytes, digest bytes,
/// caller length, cipher suite, or hash identifier enters the error value.
final class TranscriptError implements Exception {
  const TranscriptError(this.kind);

  final TranscriptErrorKind kind;

  @override
  bool operator ==(Object other) =>
      other is TranscriptError && other.kind == kind;

  @override
  int get hashCode => kind.hashCode;

  /// The reference's `Display` rendering: Dart has a single
  /// rendering channel, so `Display` wins over `Debug`; the
  /// embedded kind spelling is the reference `{:?}`.
  @override
  String toString() => 'TLS 1.3 transcript error ${kind.debugName}';
}

/// Caller-owned cumulative transcript work policy.
final class TranscriptPolicy {
  const TranscriptPolicy._(this.maximumObservedBytes);

  /// Validate a nonzero cumulative byte ceiling. A negative
  /// ceiling is unrepresentable as the reference `u64` and
  /// joins the out-of-range channel.
  factory TranscriptPolicy(int maximumObservedBytes) {
    if (maximumObservedBytes <= 0 ||
        maximumObservedBytes > tls13MaxTranscriptBytes) {
      throw const TranscriptError(
        TranscriptErrorKind.transcriptLimitOutOfRange,
      );
    }
    return TranscriptPolicy._(maximumObservedBytes);
  }

  /// Return the validated cumulative wire-byte ceiling.
  final int maximumObservedBytes;

  @override
  bool operator ==(Object other) =>
      other is TranscriptPolicy &&
      other.maximumObservedBytes == maximumObservedBytes;

  @override
  int get hashCode => maximumObservedBytes.hashCode;

  /// Byte-exact with the reference's derived `Debug`.
  @override
  String toString() =>
      'TranscriptPolicy { maximum_observed_bytes: $maximumObservedBytes }';
}

/// Pre-selection transcript state retaining both supported hash algorithms.
///
/// This state is intentionally not cloneable. Selection consumes it so one
/// parsed ClientHello cannot accidentally leave multiple independently
/// advancing protocol histories. Dart cannot move values, so consumption is
/// emulated: [update] and [select] throw [StateError] after the first
/// [select] instead of silently forking the retained hash states.
final class PendingTls13Transcript {
  /// Construct an empty dual-hash transcript under caller policy.
  PendingTls13Transcript(TranscriptPolicy policy)
      : _policy = policy,
        _observedBytes = 0,
        _sha256 = sha256.Sha256Hasher(),
        _sha384 = sha384.Sha384Hasher(),
        _consumed = false;

  final TranscriptPolicy _policy;
  var _observedBytes = 0;
  final sha256.Sha256Hasher _sha256;
  final sha384.Sha384Hasher _sha384;
  var _consumed = false;

  /// Hash one segment of an exact caller-accepted handshake encoding.
  ///
  /// Segment boundaries do not affect the result. The cumulative work check
  /// happens before either retained hash state changes.
  void update(Uint8List bytes) {
    if (_consumed) {
      throw StateError(
        'PendingTls13Transcript was consumed by select()',
      );
    }
    final nextObserved = _checkedObservedBytes(
      _policy,
      _observedBytes,
      bytes.length,
    );

    // The policy is capped at SHA-256's much stricter FIPS length bound, so
    // both updates are guaranteed to accept after the common preflight. No
    // catch around the SHA-384 update: its length failure is unreachable
    // here (and equally unreachable in the reference), and catching it
    // would add a dead arm. The boundary stays fail-closed regardless: an
    // unexpected dependency failure still escapes as an error.
    _sha256.update(bytes);
    _sha384.update(bytes);
    _observedBytes = nextObserved;
  }

  /// Consume both pending states and retain the selected suite's exact hash.
  SelectedTls13Transcript select(SelectedCipherSuite selectedSuite) {
    if (_consumed) {
      throw StateError(
        'PendingTls13Transcript was consumed by select()',
      );
    }
    _consumed = true;
    final algorithm = selectedSuite.parameters.hkdfHash;
    final _SelectedHashState state;
    switch (algorithm) {
      case HkdfHash.sha256:
        state = _SelectedHashState.sha256(_sha256);
      case HkdfHash.sha384:
        state = _SelectedHashState.sha384(_sha384);
    }
    return SelectedTls13Transcript._(
      policy: _policy,
      observedBytes: _observedBytes,
      selectedSuite: selectedSuite,
      state: state,
    );
  }

  /// Return how many caller-supplied bytes have been accepted.
  int get observedBytes => _observedBytes;
}

/// One selected transcript snapshot with algorithm and length kept together.
final class TranscriptHash {
  const TranscriptHash._({
    required this.algorithm,
    required this.bytes,
    required this.length,
  });

  factory TranscriptHash._sha256(Uint8List digest) {
    assert(digest.length == 32);
    final bytes = Uint8List(48);
    bytes.setRange(0, 32, digest);
    return TranscriptHash._(
      algorithm: HkdfHash.sha256,
      bytes: bytes,
      length: 32,
    );
  }

  factory TranscriptHash._sha384(Uint8List digest) {
    assert(digest.length == 48);
    return TranscriptHash._(
      algorithm: HkdfHash.sha384,
      bytes: Uint8List.fromList(digest),
      length: 48,
    );
  }

  /// Return the suite-bound transcript algorithm.
  final HkdfHash algorithm;
  final Uint8List bytes;
  final int length;

  /// Borrow the exact 32-byte or 48-byte public transcript digest.
  Uint8List asBytes() => Uint8List.sublistView(bytes, 0, length);

  @override
  bool operator ==(Object other) =>
      other is TranscriptHash &&
      other.algorithm == algorithm &&
      other.length == length &&
      _bytesEqual(other.bytes, bytes);

  @override
  int get hashCode => Object.hash(algorithm, Object.hashAll(bytes), length);

  /// Byte-exact with the reference's derived `Debug`, including
  /// the full 48-byte padded array.
  @override
  String toString() =>
      'TranscriptHash { algorithm: ${_hkdfName(algorithm)}, bytes: $bytes, '
      'length: $length }';

  static String _hkdfName(HkdfHash algorithm) => switch (algorithm) {
        HkdfHash.sha256 => 'Sha256',
        HkdfHash.sha384 => 'Sha384',
      };
}

bool _bytesEqual(Uint8List a, Uint8List b) {
  // Both inputs are padded 48-byte snapshot arrays by
  // construction, so no length check is needed here.
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) {
      return false;
    }
  }
  return true;
}

/// Transcript state after one cipher suite has been policy-authorized.
final class SelectedTls13Transcript {
  SelectedTls13Transcript._({
    required TranscriptPolicy policy,
    required int observedBytes,
    required SelectedCipherSuite selectedSuite,
    required _SelectedHashState state,
  })  : _policy = policy,
        _observedBytes = observedBytes,
        _selectedSuite = selectedSuite,
        _state = state,
        _helloRetryRequestApplied = false;

  final TranscriptPolicy _policy;
  int _observedBytes;
  final SelectedCipherSuite _selectedSuite;
  _SelectedHashState _state;
  var _helloRetryRequestApplied = false;

  /// Return the validated cumulative-work policy retained by this state.
  TranscriptPolicy get policy => _policy;

  /// Hash another segment of an exact caller-accepted handshake encoding.
  void update(Uint8List bytes) {
    final nextObserved = _checkedObservedBytes(
      _policy,
      _observedBytes,
      bytes.length,
    );
    _state.update(bytes);
    _observedBytes = nextObserved;
  }

  /// Return a non-destructive snapshot of the selected transcript hash.
  TranscriptHash snapshot() => _state.snapshot();

  /// Replace ClientHello1 with RFC 8446's synthetic `message_hash` message.
  ///
  /// The caller must invoke this after selecting the suite carried by the
  /// HelloRetryRequest and before hashing that ServerHello representation.
  /// Replacement is assembled in fresh fixed-memory state, so a failure
  /// leaves the original transcript unchanged.
  void applyHelloRetryRequest() {
    if (_helloRetryRequestApplied) {
      throw const TranscriptError(
        TranscriptErrorKind.helloRetryRequestAlreadyApplied,
      );
    }

    final snapshot = this.snapshot();
    var replacement = _SelectedHashState.fresh(snapshot.algorithm);
    final digestLength = snapshot.asBytes().length;
    final header = Uint8List.fromList([254, 0, 0, digestLength]);
    // Infallible inputs (a 4-byte header plus at most 48 digest
    // bytes into fresh state): the reference propagates with
    // `?`, so Dart lets the equally unreachable failure bubble
    // rather than adding a dead catch arm.
    replacement.update(header);
    replacement.update(snapshot.asBytes());

    _state = replacement;
    _helloRetryRequestApplied = true;
  }

  /// Return the policy-authorized suite that selected this transcript.
  SelectedCipherSuite get selectedSuite => _selectedSuite;

  /// Return how many caller-supplied bytes have been accepted.
  ///
  /// The internally generated HelloRetryRequest rewrite is not wire input and
  /// does not change this cumulative external-work counter.
  int get observedBytes => _observedBytes;

  /// Return whether the one-shot HelloRetryRequest rewrite was applied.
  bool get helloRetryRequestApplied => _helloRetryRequestApplied;
}

final class _SelectedHashState {
  _SelectedHashState.sha256(this._sha256) : _sha384 = null;
  _SelectedHashState.sha384(this._sha384) : _sha256 = null;

  factory _SelectedHashState.fresh(HkdfHash algorithm) => switch (algorithm) {
        HkdfHash.sha256 => _SelectedHashState.sha256(sha256.Sha256Hasher()),
        HkdfHash.sha384 => _SelectedHashState.sha384(sha384.Sha384Hasher()),
      };

  final sha256.Sha256Hasher? _sha256;
  final sha384.Sha384Hasher? _sha384;

  void update(Uint8List bytes) {
    final sha256Hasher = _sha256;
    if (sha256Hasher != null) {
      sha256Hasher.update(bytes);
      return;
    }
    _sha384!.update(bytes);
  }

  TranscriptHash snapshot() {
    final sha256Hasher = _sha256;
    if (sha256Hasher != null) {
      return TranscriptHash._sha256(sha256Hasher.digest());
    }
    return TranscriptHash._sha384(_sha384!.digest());
  }
}

int _checkedObservedBytes(
  TranscriptPolicy policy,
  int observedBytes,
  int additionalBytes,
) {
  // Subtraction form: both operands are non-negative and the
  // policy ceiling dominates the counter by construction, so
  // no addition can overflow and the comparison is exact. This
  // is exactly the reference's checked-add-then-filter.
  if (additionalBytes > policy.maximumObservedBytes - observedBytes) {
    throw const TranscriptError(TranscriptErrorKind.transcriptLimitExceeded);
  }
  return observedBytes + additionalBytes;
}
