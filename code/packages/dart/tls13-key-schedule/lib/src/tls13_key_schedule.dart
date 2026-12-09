library;

// SPDX-License-Identifier: Apache-2.0
//
// Suite-bound fixed-memory TLS 1.3 base-secret schedule.
//
// This package composes only the no-PSK RFC 8446 section 7.1 transitions
// for a full ephemeral key exchange. It does not perform key exchange,
// derive traffic secrets, process a handshake, protect records, validate
// certificates, perform I/O, or provide TLS or HTTPS.
//
// Two reference guarantees rest on Rust-only features and are adapted here:
// storage wiping runs explicitly ([BaseSecretStorage.dispose] plus the
// wipe-before-validate in [deriveEphemeralBaseSecrets]) instead of on
// `Drop`, and dependency calls carry no failure mapping because every
// input they receive is length-verified before the call.

import 'dart:typed_data';

import 'package:coding_adventures_hkdf/hkdf.dart';
import 'package:coding_adventures_tls13_cipher_suite_policy/tls13_cipher_suite_policy.dart';
import 'package:coding_adventures_tls13_hkdf_label/tls13_hkdf_label.dart';
import 'package:coding_adventures_zeroize/zeroize.dart';

/// Largest hash output admitted by the selected TLS 1.3 cipher suites.
const int maxSecretLength = 48;

/// Closed upper bound for the borrowed ephemeral shared secret.
///
/// This admits the standard TLS 1.3 finite-field and
/// elliptic-curve shared secret sizes through FFDHE8192 while
/// preventing a detached caller from turning one schedule
/// operation into unbounded HMAC work. Exact group and
/// encoding policy remains caller-owned.
const int maxSharedSecretLength = 1024;

/// Stable payload-free failures for the bounded base-secret schedule.
enum KeyScheduleError implements Exception {
  /// The shared secret must contain at least one byte.
  emptySharedSecret('TLS 1.3 shared secret is empty'),

  /// The shared secret exceeded the reviewed work bound.
  sharedSecretTooLong('TLS 1.3 shared secret exceeds the reviewed bound'),

  /// A future suite descriptor exceeded this package's fixed storage.
  unsupportedParameters(
    'TLS 1.3 cipher-suite parameters exceed reviewed bounds',
  ),

  /// A repository-owned HKDF or Derive-Secret invariant failed.
  derivationFailed('TLS 1.3 base-secret derivation failed');

  const KeyScheduleError(this._display);

  final String _display;

  /// The reference `{:?}` spelling.
  String get debugName => switch (this) {
        KeyScheduleError.emptySharedSecret => 'EmptySharedSecret',
        KeyScheduleError.sharedSecretTooLong => 'SharedSecretTooLong',
        KeyScheduleError.unsupportedParameters => 'UnsupportedParameters',
        KeyScheduleError.derivationFailed => 'DerivationFailed',
      };

  /// The reference's `Display` rendering.
  @override
  String toString() => _display;
}

/// Non-cloneable caller-owned storage for one suite's base secrets.
///
/// Construction stores only public suite policy and zero
/// bytes. Successful derivation returns a borrowed
/// [BaseSecrets] view; without that success evidence this
/// owner exposes no secret accessors.
///
/// Unlike the reference, wiping is explicit rather than
/// drop-glued: call [dispose] when the schedule is no longer
/// needed (derivation itself always wipes before validating).
final class BaseSecretStorage {
  BaseSecretStorage._(
    this._selectedSuite,
    this._earlySecret,
    this._handshakeSecret,
    this._masterSecret,
  );

  /// Allocate zeroed storage bound to one policy-selected suite.
  ///
  /// The reference also rejects hash lengths above the fixed
  /// storage; both known hashes fit, so that arm is dead (the
  /// exhaustive hash switch below is the tripwire if a wider
  /// hash is ever added).
  factory BaseSecretStorage(SelectedCipherSuite selectedSuite) =>
      BaseSecretStorage._(
        selectedSuite,
        Uint8List(maxSecretLength),
        Uint8List(maxSecretLength),
        Uint8List(maxSecretLength),
      );

  final SelectedCipherSuite _selectedSuite;
  final Uint8List _earlySecret;
  final Uint8List _handshakeSecret;
  final Uint8List _masterSecret;

  /// Return the public selected suite retained by this storage.
  SelectedCipherSuite get selectedSuite => _selectedSuite;

  void _clear() {
    zeroizeBytes(_earlySecret);
    zeroizeBytes(_handshakeSecret);
    zeroizeBytes(_masterSecret);
  }

  /// Wipe all three secret buffers.
  ///
  /// Call this when the schedule is no longer needed; it is
  /// the manual counterpart of the reference `Drop` wipe.
  void dispose() => _clear();

  /// Byte-exact with the reference's manual `Debug`.
  @override
  String toString() =>
      'BaseSecretStorage { suite: ${_suiteDebug(_selectedSuite.parameters.suite)}, '
      'base_secrets: "[REDACTED]", .. }';
}

/// Success-only borrowed access to one suite-bound base-secret schedule.
final class BaseSecrets {
  const BaseSecrets._(this._storage);

  final BaseSecretStorage _storage;

  /// Return the policy-selected suite retained by this schedule.
  SelectedCipherSuite get selectedSuite => _storage.selectedSuite;

  int get _hashLength => _fixedHash(
        _storage.selectedSuite.parameters.hkdfHash,
      ).hashLen;

  /// Borrow the exact Hash-length Early Secret.
  Uint8List get earlySecret =>
      Uint8List.sublistView(_storage._earlySecret, 0, _hashLength);

  /// Borrow the exact Hash-length Handshake Secret.
  Uint8List get handshakeSecret =>
      Uint8List.sublistView(_storage._handshakeSecret, 0, _hashLength);

  /// Borrow the exact Hash-length Master Secret.
  Uint8List get masterSecret =>
      Uint8List.sublistView(_storage._masterSecret, 0, _hashLength);

  /// Byte-exact with the reference's manual `Debug`.
  @override
  String toString() =>
      'BaseSecrets { suite: ${_suiteDebug(_storage.selectedSuite.parameters.suite)}, '
      'hash: ${_hashDebug(_storage.selectedSuite.parameters.hkdfHash)}, '
      'secret_length: $_hashLength, .. }';
}

/// Derive the no-PSK TLS 1.3 Early, Handshake, and Master Secrets.
///
/// The selected suite supplies the sole SHA-256 or SHA-384
/// policy. The caller supplies a non-empty borrowed shared
/// secret produced by a separately reviewed ephemeral
/// key-exchange boundary.
///
/// Existing storage is cleared before validation. All three
/// outputs are staged in wipe-on-drop owners and copied into
/// caller storage only after the complete schedule succeeds,
/// then a borrowed success view is returned.
BaseSecrets deriveEphemeralBaseSecrets(
  Uint8List sharedSecret,
  BaseSecretStorage storage,
) {
  storage._clear();
  if (sharedSecret.isEmpty) {
    throw KeyScheduleError.emptySharedSecret;
  }
  if (sharedSecret.length > maxSharedSecretLength) {
    throw KeyScheduleError.sharedSecretTooLong;
  }

  final hash = _fixedHash(storage.selectedSuite.parameters.hkdfHash);
  // Both known hashes fit the fixed storage (see the factory
  // note); the reference's redundant length arm is dead here.
  final hashLength = hash.hashLen;
  final zeros = Uint8List(maxSecretLength);
  final emptyHash = _emptyHash(hash);

  // Every dependency input below is length-verified (empty
  // salt defaults, exact hash-length slices, fixed label), so
  // the reference's infallible failure mappings are dead and
  // omitted: a dependency throw would propagate raw and loud.
  final early = hkdfExtractFixed(
    Uint8List(0),
    Uint8List.sublistView(zeros, 0, hashLength),
    hash,
  );
  final derived = Uint8List(maxSecretLength);
  deriveSecretFromTranscriptHashFixed(
    early,
    _derivedLabel,
    emptyHash,
    Uint8List.sublistView(derived, 0, hashLength),
  );

  final handshake = hkdfExtractFixed(
    Uint8List.sublistView(derived, 0, hashLength),
    sharedSecret,
    hash,
  );
  zeroizeBytes(derived);
  deriveSecretFromTranscriptHashFixed(
    handshake,
    _derivedLabel,
    emptyHash,
    Uint8List.sublistView(derived, 0, hashLength),
  );

  final master = hkdfExtractFixed(
    Uint8List.sublistView(derived, 0, hashLength),
    Uint8List.sublistView(zeros, 0, hashLength),
    hash,
  );

  storage._earlySecret.setRange(0, hashLength, early.asBytes());
  storage._handshakeSecret.setRange(0, hashLength, handshake.asBytes());
  storage._masterSecret.setRange(0, hashLength, master.asBytes());
  early.dispose();
  handshake.dispose();
  master.dispose();
  zeroizeBytes(derived);
  zeroizeBytes(zeros);

  return BaseSecrets._(storage);
}

final Uint8List _derivedLabel = Uint8List.fromList('derived'.codeUnits);

FixedHkdfHash _fixedHash(HkdfHash hash) => switch (hash) {
      HkdfHash.sha256 => FixedHkdfHash.sha256,
      HkdfHash.sha384 => FixedHkdfHash.sha384,
    };

// Extracted mechanically from the reference consts and
// verified byte-for-byte against CPython hashlib (see the
// edge tests).
final Uint8List _sha256EmptyHash = Uint8List.fromList([
  0xe3,
  0xb0,
  0xc4,
  0x42,
  0x98,
  0xfc,
  0x1c,
  0x14,
  0x9a,
  0xfb,
  0xf4,
  0xc8,
  0x99,
  0x6f,
  0xb9,
  0x24,
  0x27,
  0xae,
  0x41,
  0xe4,
  0x64,
  0x9b,
  0x93,
  0x4c,
  0xa4,
  0x95,
  0x99,
  0x1b,
  0x78,
  0x52,
  0xb8,
  0x55,
]);

final Uint8List _sha384EmptyHash = Uint8List.fromList([
  0x38,
  0xb0,
  0x60,
  0xa7,
  0x51,
  0xac,
  0x96,
  0x38,
  0x4c,
  0xd9,
  0x32,
  0x7e,
  0xb1,
  0xb1,
  0xe3,
  0x6a,
  0x21,
  0xfd,
  0xb7,
  0x11,
  0x14,
  0xbe,
  0x07,
  0x43,
  0x4c,
  0x0c,
  0xc7,
  0xbf,
  0x63,
  0xf6,
  0xe1,
  0xda,
  0x27,
  0x4e,
  0xde,
  0xbf,
  0xe7,
  0x6f,
  0x65,
  0xfb,
  0xd5,
  0x1a,
  0xd2,
  0xf1,
  0x48,
  0x98,
  0xb9,
  0x5b,
]);

Uint8List _emptyHash(FixedHkdfHash hash) => switch (hash) {
      FixedHkdfHash.sha256 => _sha256EmptyHash,
      FixedHkdfHash.sha384 => _sha384EmptyHash,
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
