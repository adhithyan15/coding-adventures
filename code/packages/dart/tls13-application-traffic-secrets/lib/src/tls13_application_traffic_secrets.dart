library;

// SPDX-License-Identifier: Apache-2.0
//
// Suite-bound fixed-memory TLS 1.3 application traffic-secret derivation.
//
// This package derives only the client and server application traffic secrets
// from an existing base-secret schedule and transcript-hash snapshot. It does
// not decide whether that snapshot ends at the authenticated server Finished,
// sequence a handshake, derive traffic keys, protect records, or provide TLS
// or HTTPS.

import 'dart:typed_data';

import 'package:coding_adventures_hkdf/hkdf.dart';
import 'package:coding_adventures_tls13_cipher_suite_policy/tls13_cipher_suite_policy.dart';
import 'package:coding_adventures_tls13_hkdf_label/tls13_hkdf_label.dart';
import 'package:coding_adventures_tls13_key_schedule/tls13_key_schedule.dart';
import 'package:coding_adventures_tls13_transcript/tls13_transcript.dart';
import 'package:coding_adventures_zeroize/zeroize.dart';

/// Largest hash output admitted by the selected TLS 1.3 cipher suites.
const int maxApplicationTrafficSecretLength = 48;

/// Stable payload-free failures for application traffic-secret derivation.
enum ApplicationTrafficSecretError implements Exception {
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
  derivationFailed('TLS 1.3 application traffic-secret derivation failed');

  const ApplicationTrafficSecretError(this._display);

  final String _display;

  /// The reference `{:?}` spelling.
  String get debugName => switch (this) {
        ApplicationTrafficSecretError.cipherSuiteMismatch =>
          'CipherSuiteMismatch',
        ApplicationTrafficSecretError.transcriptHashMismatch =>
          'TranscriptHashMismatch',
        ApplicationTrafficSecretError.unsupportedParameters =>
          'UnsupportedParameters',
        ApplicationTrafficSecretError.derivationFailed => 'DerivationFailed',
      };

  /// The reference's `Display` rendering.
  @override
  String toString() => _display;
}

/// Non-cloneable caller-owned storage for one suite's application secrets.
///
/// Construction stores only public suite policy and zero
/// bytes. Successful derivation returns a borrowed
/// [ApplicationTrafficSecrets] view; without that success
/// evidence this owner exposes no secret accessors.
///
/// Unlike the reference, wiping is explicit rather than
/// drop-glued: call [dispose] when the schedule is no longer
/// needed (derivation itself always wipes before validating).
final class ApplicationTrafficSecretStorage {
  ApplicationTrafficSecretStorage._(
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
  factory ApplicationTrafficSecretStorage(SelectedCipherSuite selectedSuite) =>
      ApplicationTrafficSecretStorage._(
        selectedSuite,
        Uint8List(maxApplicationTrafficSecretLength),
        Uint8List(maxApplicationTrafficSecretLength),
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
      'ApplicationTrafficSecretStorage { suite: ${_suiteDebug(_selectedSuite.parameters.suite)}, '
      'application_traffic_secrets: "[REDACTED]", .. }';
}

/// Success-only borrowed access to one suite-bound pair of traffic secrets.
final class ApplicationTrafficSecrets {
  const ApplicationTrafficSecrets._(this._storage);

  final ApplicationTrafficSecretStorage _storage;

  /// Return the policy-selected suite retained by this result.
  SelectedCipherSuite get selectedSuite => _storage.selectedSuite;

  int get _hashLength => _fixedHash(
        _storage.selectedSuite.parameters.hkdfHash,
      ).hashLen;

  /// Borrow the exact Hash-length client application traffic secret.
  Uint8List get clientSecret =>
      Uint8List.sublistView(_storage._clientSecret, 0, _hashLength);

  /// Borrow the exact Hash-length server application traffic secret.
  Uint8List get serverSecret =>
      Uint8List.sublistView(_storage._serverSecret, 0, _hashLength);

  /// Byte-exact with the reference's manual `Debug`.
  @override
  String toString() =>
      'ApplicationTrafficSecrets { suite: ${_suiteDebug(_storage.selectedSuite.parameters.suite)}, '
      'hash: ${_hashDebug(_storage.selectedSuite.parameters.hkdfHash)}, '
      'secret_length: $_hashLength, .. }';
}

/// Derive the client and server TLS 1.3 application traffic secrets.
///
/// The caller must supply a transcript snapshot over exactly
/// the accepted ClientHello through the authenticated server
/// Finished encoding for the current path. This primitive
/// checks only the snapshot algorithm; exact-message
/// ownership and state sequencing remain caller
/// responsibilities.
///
/// Existing storage is cleared before validation. Both
/// outputs are staged in wipe-on-drop owners and copied into
/// caller storage only after the complete pair succeeds,
/// then a borrowed success view is returned.
ApplicationTrafficSecrets deriveApplicationTrafficSecrets(
  BaseSecrets baseSecrets,
  TranscriptHash transcriptHash,
  ApplicationTrafficSecretStorage storage,
) {
  storage._clear();

  if (storage.selectedSuite != baseSecrets.selectedSuite) {
    throw ApplicationTrafficSecretError.cipherSuiteMismatch;
  }

  final hash = storage.selectedSuite.parameters.hkdfHash;
  if (transcriptHash.algorithm != hash) {
    throw ApplicationTrafficSecretError.transcriptHashMismatch;
  }

  // Both known hashes fit the fixed storage (see the factory
  // note); the reference's redundant length arm is dead here.
  final fixedHash = _fixedHash(hash);
  final hashLength = fixedHash.hashLen;

  // Every dependency input below is length-verified (exact
  // Hash-length master secret, snapshot, labels, and output
  // views), so the reference's infallible failure mappings
  // are dead and omitted: a dependency throw would propagate
  // raw and loud.
  final masterPrk = HkdfPrk.importExact(
    fixedHash,
    baseSecrets.masterSecret,
  );
  final clientSecret = Uint8List(maxApplicationTrafficSecretLength);
  final serverSecret = Uint8List(maxApplicationTrafficSecretLength);

  deriveSecretFromTranscriptHashFixed(
    masterPrk,
    _clientApplicationTrafficLabel,
    Uint8List.sublistView(transcriptHash.asBytes(), 0, hashLength),
    Uint8List.sublistView(clientSecret, 0, hashLength),
  );
  deriveSecretFromTranscriptHashFixed(
    masterPrk,
    _serverApplicationTrafficLabel,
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
  masterPrk.dispose();
  zeroizeBytes(clientSecret);
  zeroizeBytes(serverSecret);

  return ApplicationTrafficSecrets._(storage);
}

final Uint8List _clientApplicationTrafficLabel =
    Uint8List.fromList('c ap traffic'.codeUnits);
final Uint8List _serverApplicationTrafficLabel =
    Uint8List.fromList('s ap traffic'.codeUnits);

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
