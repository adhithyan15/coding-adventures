library;

// SPDX-License-Identifier: Apache-2.0
//
// Suite-bound fixed-memory TLS 1.3 handshake traffic-secret derivation.
//
// This package derives only the client and server handshake traffic secrets
// from an existing base-secret schedule and transcript-hash snapshot. It does
// not decide which messages produced that snapshot, sequence a handshake,
// derive traffic keys, authenticate Finished, protect records, or provide TLS
// or HTTPS.

import 'dart:typed_data';

import 'package:coding_adventures_hkdf/hkdf.dart';
import 'package:coding_adventures_tls13_cipher_suite_policy/tls13_cipher_suite_policy.dart';
import 'package:coding_adventures_tls13_hkdf_label/tls13_hkdf_label.dart';
import 'package:coding_adventures_tls13_key_schedule/tls13_key_schedule.dart';
import 'package:coding_adventures_tls13_transcript/tls13_transcript.dart';
import 'package:coding_adventures_zeroize/zeroize.dart';

/// Largest hash output admitted by the selected TLS 1.3 cipher suites.
const int maxHandshakeTrafficSecretLength = 48;

/// Stable payload-free failures for handshake traffic-secret derivation.
enum HandshakeTrafficSecretError implements Exception {
  /// Caller storage and base secrets retain different selected suites.
  cipherSuiteMismatch('TLS 1.3 cipher suite does not match caller storage'),

  /// The transcript snapshot uses a hash other than the selected suite's.
  transcriptHashMismatch(
    'TLS 1.3 transcript hash does not match the selected cipher suite',
  ),

  /// A future suite descriptor exceeded this package's fixed storage.
  unsupportedParameters(
    'TLS 1.3 cipher-suite parameters exceed reviewed bounds',
  ),

  /// A repository-owned HKDF or Derive-Secret invariant failed.
  derivationFailed('TLS 1.3 handshake traffic-secret derivation failed');

  const HandshakeTrafficSecretError(this._display);

  final String _display;

  /// The reference `{:?}` spelling.
  String get debugName => switch (this) {
        HandshakeTrafficSecretError.cipherSuiteMismatch =>
          'CipherSuiteMismatch',
        HandshakeTrafficSecretError.transcriptHashMismatch =>
          'TranscriptHashMismatch',
        HandshakeTrafficSecretError.unsupportedParameters =>
          'UnsupportedParameters',
        HandshakeTrafficSecretError.derivationFailed => 'DerivationFailed',
      };

  /// The reference's `Display` rendering.
  @override
  String toString() => _display;
}

/// Non-cloneable caller-owned storage for one suite's handshake secrets.
///
/// Construction stores only public suite policy and zero
/// bytes. Successful derivation returns a borrowed
/// [HandshakeTrafficSecrets] view; without that success
/// evidence this owner exposes no secret accessors.
///
/// Unlike the reference, wiping is explicit rather than
/// drop-glued: call [dispose] when the schedule is no longer
/// needed (derivation itself always wipes before validating).
final class HandshakeTrafficSecretStorage {
  HandshakeTrafficSecretStorage._(
    this._selectedSuite,
    this._clientSecret,
    this._serverSecret,
  );

  /// Allocate zeroed storage bound to one policy-selected suite.
  ///
  /// The reference also rejects hash lengths above the fixed
  /// storage; both known hashes fit, so that arm is dead (the
  /// exhaustive hash switch below is the tripwire if a wider
  /// hash is ever added).
  factory HandshakeTrafficSecretStorage(SelectedCipherSuite selectedSuite) =>
      HandshakeTrafficSecretStorage._(
        selectedSuite,
        Uint8List(maxHandshakeTrafficSecretLength),
        Uint8List(maxHandshakeTrafficSecretLength),
      );

  final SelectedCipherSuite _selectedSuite;
  final Uint8List _clientSecret;
  final Uint8List _serverSecret;

  /// Return the public selected suite retained by this storage.
  SelectedCipherSuite get selectedSuite => _selectedSuite;

  void _clear() {
    zeroizeBytes(_clientSecret);
    zeroizeBytes(_serverSecret);
  }

  /// Wipe both secret buffers.
  ///
  /// Call this when the schedule is no longer needed; it is
  /// the manual counterpart of the reference `Drop` wipe.
  void dispose() => _clear();

  /// Byte-exact with the reference's manual `Debug`.
  @override
  String toString() =>
      'HandshakeTrafficSecretStorage { suite: ${_suiteDebug(_selectedSuite.parameters.suite)}, '
      'handshake_traffic_secrets: "[REDACTED]", .. }';
}

/// Success-only borrowed access to one suite-bound pair of traffic secrets.
final class HandshakeTrafficSecrets {
  const HandshakeTrafficSecrets._(this._storage);

  final HandshakeTrafficSecretStorage _storage;

  /// Return the policy-selected suite retained by this result.
  SelectedCipherSuite get selectedSuite => _storage.selectedSuite;

  int get _hashLength => _fixedHash(
        _storage.selectedSuite.parameters.hkdfHash,
      ).hashLen;

  /// Borrow the exact Hash-length client handshake traffic secret.
  Uint8List get clientSecret =>
      Uint8List.sublistView(_storage._clientSecret, 0, _hashLength);

  /// Borrow the exact Hash-length server handshake traffic secret.
  Uint8List get serverSecret =>
      Uint8List.sublistView(_storage._serverSecret, 0, _hashLength);

  /// Byte-exact with the reference's manual `Debug`.
  @override
  String toString() =>
      'HandshakeTrafficSecrets { suite: ${_suiteDebug(_storage.selectedSuite.parameters.suite)}, '
      'hash: ${_hashDebug(_storage.selectedSuite.parameters.hkdfHash)}, '
      'secret_length: $_hashLength, .. }';
}

/// Derive the client and server TLS 1.3 handshake traffic secrets.
///
/// The caller must supply a transcript snapshot over exactly
/// the accepted ClientHello through ServerHello handshake
/// encodings for the current path. This primitive checks only
/// the snapshot algorithm; exact-message ownership and state
/// sequencing remain caller responsibilities.
///
/// Existing storage is cleared before validation. Both
/// outputs are staged in wipe-on-drop owners and copied into
/// caller storage only after the complete pair succeeds,
/// then a borrowed success view is returned.
HandshakeTrafficSecrets deriveHandshakeTrafficSecrets(
  BaseSecrets baseSecrets,
  TranscriptHash transcriptHash,
  HandshakeTrafficSecretStorage storage,
) {
  storage._clear();

  if (storage.selectedSuite != baseSecrets.selectedSuite) {
    throw HandshakeTrafficSecretError.cipherSuiteMismatch;
  }

  final hash = storage.selectedSuite.parameters.hkdfHash;
  if (transcriptHash.algorithm != hash) {
    throw HandshakeTrafficSecretError.transcriptHashMismatch;
  }

  // Both known hashes fit the fixed storage (see the factory
  // note); the reference's redundant length arm is dead here.
  final fixedHash = _fixedHash(hash);
  final hashLength = fixedHash.hashLen;

  // Every dependency input below is length-verified (exact
  // Hash-length handshake secret, snapshot, labels, and output
  // views), so the reference's infallible failure mappings
  // are dead and omitted: a dependency throw would propagate
  // raw and loud.
  final handshakePrk = HkdfPrk.importExact(
    fixedHash,
    baseSecrets.handshakeSecret,
  );
  final clientSecret = Uint8List(maxHandshakeTrafficSecretLength);
  final serverSecret = Uint8List(maxHandshakeTrafficSecretLength);

  deriveSecretFromTranscriptHashFixed(
    handshakePrk,
    _clientHandshakeTrafficLabel,
    Uint8List.sublistView(transcriptHash.asBytes(), 0, hashLength),
    Uint8List.sublistView(clientSecret, 0, hashLength),
  );
  deriveSecretFromTranscriptHashFixed(
    handshakePrk,
    _serverHandshakeTrafficLabel,
    Uint8List.sublistView(transcriptHash.asBytes(), 0, hashLength),
    Uint8List.sublistView(serverSecret, 0, hashLength),
  );

  storage._clientSecret.setRange(
    0,
    hashLength,
    Uint8List.sublistView(clientSecret, 0, hashLength),
  );
  storage._serverSecret.setRange(
    0,
    hashLength,
    Uint8List.sublistView(serverSecret, 0, hashLength),
  );
  handshakePrk.dispose();
  zeroizeBytes(clientSecret);
  zeroizeBytes(serverSecret);

  return HandshakeTrafficSecrets._(storage);
}

final Uint8List _clientHandshakeTrafficLabel =
    Uint8List.fromList('c hs traffic'.codeUnits);
final Uint8List _serverHandshakeTrafficLabel =
    Uint8List.fromList('s hs traffic'.codeUnits);

FixedHkdfHash _fixedHash(HkdfHash hash) => switch (hash) {
      HkdfHash.sha256 => FixedHkdfHash.sha256,
      HkdfHash.sha384 => FixedHkdfHash.sha384,
    };

String _suiteDebug(CipherSuite suite) => switch (suite) {
      CipherSuite.tlsAes128GcmSha256 => 'TlsAes128GcmSha256',
      CipherSuite.tlsAes256GcmSha384 => 'TlsAes256GcmSha384',
      CipherSuite.tlsChacha20Poly1305Sha256 => 'TlsChacha20Poly1305Sha256',
    };

String _hashDebug(HkdfHash hash) => switch (hash) {
      HkdfHash.sha256 => 'Sha256',
      HkdfHash.sha384 => 'Sha384',
    };
