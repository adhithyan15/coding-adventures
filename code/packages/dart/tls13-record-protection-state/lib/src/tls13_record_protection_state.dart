library;

// SPDX-License-Identifier: Apache-2.0
//
// Cipher-suite-bound TLS 1.3 traffic key and record nonce state.
//
// One [RecordProtectionState] consumes one success-only
// [TrafficKeyMaterial] view and creates the matching monotonic record nonce
// sequence directly from the same selected cipher suite. The state represents
// one traffic key in one direction; it has no reset or key-update operation.
// Every successful [RecordProtectionState.reserveNext] consumes the sequence
// before returning a borrowed reservation, so a later AEAD failure cannot
// make that nonce available again.
//
// This package does not invoke an AEAD, protect a record, derive a traffic
// secret, process a handshake, validate certificates, perform I/O, or provide
// TLS or HTTPS.

import 'dart:typed_data';

import 'package:coding_adventures_tls13_cipher_suite_policy/tls13_cipher_suite_policy.dart';
import 'package:coding_adventures_tls13_record_nonce/tls13_record_nonce.dart';
import 'package:coding_adventures_tls13_traffic_key_material/tls13_traffic_key_material.dart';

/// Largest record ceiling this port can sequence.
///
/// The reference counts in `u64` while Dart integers stop at
/// 2^63 - 1; ceilings above this bound fail closed with
/// [RecordProtectionStateError.unsupportedSuiteParameters].
/// Every behavior at or below the bound matches exactly.
const int maxSequencedRecords = 9223372036854775807;

/// Stable, payload-free failures for record-protection state composition.
enum RecordProtectionStateError implements Exception {
  /// The selected suite's retained policy exceeded the nonce-state bounds.
  unsupportedSuiteParameters(
    'TLS 1.3 suite parameters exceed record-protection bounds',
  ),

  /// The caller-authorized per-key record ceiling has been reached.
  sequenceExhausted('TLS 1.3 record sequence exhausted'),

  /// Bound components disagreed despite originating from one material view.
  invariantViolation('TLS 1.3 record-protection invariant failed');

  const RecordProtectionStateError(this._display);

  final String _display;

  /// The reference `{:?}` spelling.
  String get debugName => switch (this) {
        RecordProtectionStateError.unsupportedSuiteParameters =>
          'UnsupportedSuiteParameters',
        RecordProtectionStateError.sequenceExhausted => 'SequenceExhausted',
        RecordProtectionStateError.invariantViolation => 'InvariantViolation',
      };

  /// The reference's `Display` rendering.
  @override
  String toString() => _display;
}

/// Non-cloneable record-protection state for one traffic key and direction.
///
/// The state owns the success-only key-material view, but the
/// secret bytes stay in the caller-owned
/// [TrafficKeyMaterialStorage] borrowed by that view. Do not
/// re-derive into or dispose that storage while the state (or
/// any reservation) lives; Dart cannot statically forbid it
/// the way the reference borrow does.
final class RecordProtectionState {
  RecordProtectionState._(this._material, this._sequence, this._nonce);

  /// Bind one validated traffic-key view to fresh sequence-zero nonce state.
  ///
  /// IV length and record ceiling are taken only from
  /// `material`'s retained selected suite. There is
  /// deliberately no caller-supplied nonce policy.
  ///
  /// Throws [RecordProtectionStateError.unsupportedSuiteParameters]
  /// when the retained ceiling exceeds [maxSequencedRecords];
  /// the nonce dependency counts in Dart integers and cannot
  /// sequence beyond it.
  factory RecordProtectionState(TrafficKeyMaterial material) {
    if (material.recordLimit > BigInt.from(maxSequencedRecords)) {
      throw RecordProtectionStateError.unsupportedSuiteParameters;
    }
    // The surviving ceiling is a positive int (selected suites
    // authorize 1..=maximum) and the IV length is the suite
    // constant 12, so the policy construction below is
    // infallible: a dependency throw would propagate raw and
    // loud.
    final policy = NoncePolicy(
      material.parameters.ivLength,
      material.recordLimit.toInt(),
    );
    return RecordProtectionState._(
      material,
      RecordNonceSequence(policy),
      Uint8List(maxTrafficIvLength),
    );
  }

  final TrafficKeyMaterial _material;
  final RecordNonceSequence _sequence;
  final Uint8List _nonce;

  /// Return the exact policy-selected suite retained by this state.
  SelectedCipherSuite get selectedSuite => _material.selectedSuite;

  /// Return the number of record sequence values already consumed.
  int get recordsUsed => _sequence.recordsUsed;

  /// Return the caller-authorized number of reservations still available.
  int get remainingRecords => _sequence.remainingRecords;

  /// Consume the next sequence and return its inseparable key/nonce view.
  ///
  /// The nonce is derived into state-owned fixed storage and
  /// snapshotted into the reservation. On success, the
  /// sequence has already advanced. On failure, neither
  /// sequence state nor the retained nonce buffer changes.
  RecordProtectionReservation reserveNext() {
    final ivLength = _material.parameters.ivLength;
    try {
      final reserved = _sequence.reserveNextNonce(
        _material.iv,
        Uint8List.sublistView(_nonce, 0, ivLength),
      );
      return RecordProtectionReservation._(
        this,
        reserved.sequenceNumber,
        _nonce.sublist(0, ivLength),
      );
    } on SequenceExhausted {
      throw RecordProtectionStateError.sequenceExhausted;
    }
    // The remaining dependency failures are unreachable: the
    // static IV and output views are exact by construction, so
    // any mismatch would propagate raw and loud rather than
    // mapping to InvariantViolation.
  }

  /// Byte-exact with the reference's manual `Debug`.
  @override
  String toString() =>
      'RecordProtectionState { suite: ${_suiteDebug(_material.parameters.suite)}, '
      'aead: ${_aeadDebug(_material.aead)}, '
      'records_used: $recordsUsed, '
      'record_limit: ${_material.recordLimit}, '
      'key_material: "[REDACTED]", .. }';
}

/// One consumed sequence bound to its exact traffic key, nonce, and AEAD data.
///
/// This value is intentionally not clonable. The key remains a
/// view into the original caller-owned key-material storage;
/// the nonce is a snapshot: the reference forbids a second
/// reservation while one lives, which Dart cannot express, so
/// each reservation keeps its own bytes instead of aliasing
/// the state's scratch buffer.
final class RecordProtectionReservation {
  const RecordProtectionReservation._(
    this._state,
    this._sequenceNumber,
    this._nonce,
  );

  final RecordProtectionState _state;
  final int _sequenceNumber;
  final Uint8List _nonce;

  /// Return the selected suite shared by every value in this reservation.
  SelectedCipherSuite get selectedSuite => _state.selectedSuite;

  /// Return the AEAD routing identifier fixed by the selected suite.
  AeadAlgorithm get aead => _state._material.aead;

  /// Borrow the exact suite-selected traffic key.
  Uint8List get key => _state._material.key;

  /// Borrow the nonce derived for this consumed sequence.
  Uint8List get nonce => Uint8List.sublistView(_nonce, 0, _nonce.length);

  /// Return the selected suite's exact authentication-tag length.
  int get tagLength => _state._material.parameters.tagLength;

  /// Return the record sequence number already consumed for this nonce.
  int get sequenceNumber => _sequenceNumber;

  /// Byte-exact with the reference's manual `Debug`.
  @override
  String toString() =>
      'RecordProtectionReservation { suite: ${_suiteDebug(_state._material.parameters.suite)}, '
      'aead: ${_aeadDebug(aead)}, '
      'sequence_number: $sequenceNumber, '
      'key_length: ${key.length}, '
      'nonce_length: ${nonce.length}, '
      'tag_length: $tagLength, '
      'key_material: "[REDACTED]", .. }';
}

String _suiteDebug(CipherSuite suite) => switch (suite) {
      CipherSuite.tlsAes128GcmSha256 => 'TlsAes128GcmSha256',
      CipherSuite.tlsAes256GcmSha384 => 'TlsAes256GcmSha384',
      CipherSuite.tlsChacha20Poly1305Sha256 => 'TlsChacha20Poly1305Sha256',
    };

String _aeadDebug(AeadAlgorithm aead) => switch (aead) {
      AeadAlgorithm.aes128Gcm => 'Aes128Gcm',
      AeadAlgorithm.aes256Gcm => 'Aes256Gcm',
      AeadAlgorithm.chacha20Poly1305 => 'Chacha20Poly1305',
    };
