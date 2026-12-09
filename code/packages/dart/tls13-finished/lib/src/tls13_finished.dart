// SPDX-License-Identifier: Apache-2.0
//
// Cipher-suite-bound fixed-memory TLS 1.3 Finished verify-data.
//
// RFC 8446 section 4.4.4 derives a `finished_key` from one
// already-derived BaseKey and authenticates the current
// handshake transcript hash with HMAC. This library binds
// that operation to one policy-authorized cipher suite so a
// detached hash choice or length cannot reinterpret the
// selected protocol.

import 'dart:typed_data';

import 'package:coding_adventures_hkdf/hkdf.dart';
import 'package:coding_adventures_hmac/hmac.dart';
import 'package:coding_adventures_tls13_cipher_suite_policy/tls13_cipher_suite_policy.dart';
import 'package:coding_adventures_tls13_hkdf_label/tls13_hkdf_label.dart';
import 'package:coding_adventures_zeroize/zeroize.dart';

/// Largest hash output admitted by the current cipher-suite policy.
const int maxFinishedLength = 48;

final Uint8List _finishedLabel = Uint8List.fromList('finished'.codeUnits);
final Uint8List _emptyContext = Uint8List(0);

/// Sender role whose BaseKey and Finished transition this
/// operation represents.
enum FinishedRole {
  /// The client-side Finished operation.
  client,

  /// The server-side Finished operation.
  server;

  /// The reference `{:?}` spelling, for the composed renderings.
  String get _debug => switch (this) {
    FinishedRole.client => 'Client',
    FinishedRole.server => 'Server',
  };
}

// The dependency `{:?}` spellings, transcribed exhaustively.
String _suiteDebug(CipherSuite suite) => switch (suite) {
  CipherSuite.tlsAes128GcmSha256 => 'TlsAes128GcmSha256',
  CipherSuite.tlsAes256GcmSha384 => 'TlsAes256GcmSha384',
  CipherSuite.tlsChacha20Poly1305Sha256 => 'TlsChacha20Poly1305Sha256',
};

String _hashDebug(HkdfHash hash) => switch (hash) {
  HkdfHash.sha256 => 'Sha256',
  HkdfHash.sha384 => 'Sha384',
};

/// Stable, payload-free Finished derivation and verification failures.
///
/// The rendering carries the reference `Display` text (Dart
/// has a single rendering channel).
sealed class FinishedError implements Exception {
  const FinishedError();
}

/// The BaseKey hash did not match the policy-selected cipher suite.
final class HashMismatch extends FinishedError {
  const HashMismatch();

  @override
  bool operator ==(Object other) => other is HashMismatch;

  @override
  int get hashCode => 0;

  @override
  String toString() =>
      'TLS 1.3 Finished BaseKey hash does not match the selected suite';
}

/// The caller-supplied transcript hash was not exactly Hash.length bytes.
final class FinishedTranscriptHashLengthMismatch extends FinishedError {
  const FinishedTranscriptHashLengthMismatch();

  @override
  bool operator ==(Object other) =>
      other is FinishedTranscriptHashLengthMismatch;

  @override
  int get hashCode => 1;

  @override
  String toString() => 'TLS 1.3 Finished transcript-hash length mismatch';
}

/// Caller-owned generation output was not exactly Hash.length bytes.
final class FinishedOutputLengthMismatch extends FinishedError {
  const FinishedOutputLengthMismatch();

  @override
  bool operator ==(Object other) => other is FinishedOutputLengthMismatch;

  @override
  int get hashCode => 2;

  @override
  String toString() => 'TLS 1.3 Finished output length mismatch';
}

/// Peer verify-data was not exactly Hash.length bytes.
final class PeerVerifyDataLengthMismatch extends FinishedError {
  const PeerVerifyDataLengthMismatch();

  @override
  bool operator ==(Object other) => other is PeerVerifyDataLengthMismatch;

  @override
  int get hashCode => 3;

  @override
  String toString() => 'TLS 1.3 peer Finished length mismatch';
}

/// Finished-key derivation through fixed-memory HKDF failed.
final class KeyDerivationError extends FinishedError {
  const KeyDerivationError(this.error);

  /// The wrapped expansion failure (never rendered).
  final HkdfExpandLabelError error;

  @override
  bool operator ==(Object other) =>
      other is KeyDerivationError && other.error == error;

  @override
  int get hashCode => error.hashCode;

  @override
  String toString() => 'TLS 1.3 Finished key derivation failed: $error';
}

/// Verify-data computation through HMAC failed.
final class MacError extends FinishedError {
  const MacError(this.error);

  /// The wrapped HMAC failure (never rendered).
  final HmacError error;

  @override
  bool operator ==(Object other) => other is MacError && other.error == error;

  @override
  int get hashCode => error.hashCode;

  @override
  String toString() => 'TLS 1.3 Finished HMAC failed: $error';
}

/// Peer verify-data did not authenticate the supplied transcript hash.
final class VerifyDataMismatch extends FinishedError {
  const VerifyDataMismatch();

  @override
  bool operator ==(Object other) => other is VerifyDataMismatch;

  @override
  int get hashCode => 6;

  @override
  String toString() => 'TLS 1.3 peer Finished verification failed';
}

/// Caller-owned storage for one selected suite's derived Finished key.
///
/// Construction stores only public suite policy and zero
/// bytes. A successful [deriveFinishedKey] call returns a
/// borrowed [FinishedKey] view. The storage has no key
/// accessor, so zero or stale bytes cannot be used without
/// fresh success evidence. Call [dispose] to wipe the key.
final class FinishedKeyStorage {
  FinishedKeyStorage(this._selectedSuite, this._role)
    : _key = ZeroizingBytes(Uint8List(maxFinishedLength));

  final SelectedCipherSuite _selectedSuite;
  final FinishedRole _role;
  final ZeroizingBytes _key;

  /// Return the public suite policy retained by this storage.
  SelectedCipherSuite get selectedSuite => _selectedSuite;

  /// Return the client/server role bound to this storage.
  FinishedRole get role => _role;

  /// Whether [dispose] has already run.
  bool get isDisposed => _key.isDisposed;

  /// Wipe the stored key. Idempotent.
  void dispose() => _key.dispose();

  void _clear() => _key.bytes.fillRange(0, _key.bytes.length, 0);

  @override
  String toString() =>
      'FinishedKeyStorage { suite: ${_suiteDebug(_selectedSuite.parameters.suite)}, '
      'role: ${_role._debug}, key: "[REDACTED]", .. }';
}

/// Success-only borrowed access to one derived Finished key.
///
/// This view is non-cloneable and exposes no key bytes.
/// Callers must drop live views before deriving again into
/// the same storage: the reference borrow checker forbids
/// the coexistence statically, while Dart aliases the
/// storage (a re-derivation is visible through old views).
final class FinishedKey {
  const FinishedKey._(this._storage);

  final FinishedKeyStorage _storage;

  /// Return the policy-selected suite bound to this key.
  SelectedCipherSuite get selectedSuite => _storage._selectedSuite;

  /// Return the client/server sender role bound to this key.
  FinishedRole get role => _storage._role;

  /// Generate verify-data into exact caller-owned storage.
  ///
  /// Public lengths are checked before HMAC begins. On any
  /// error, `output` remains unchanged. The temporary HMAC
  /// result is wiped after its exact prefix is copied into
  /// caller storage.
  void writeVerifyData(Uint8List transcriptHash, Uint8List output) {
    _checkTranscriptHash(transcriptHash);
    if (output.length != _hashLength) {
      throw const FinishedOutputLengthMismatch();
    }

    final expected = ZeroizingBytes(Uint8List(maxFinishedLength));
    try {
      _computeVerifyData(transcriptHash, expected.bytes);
      output.setRange(0, _hashLength, expected.bytes);
    } finally {
      expected.dispose();
    }
  }

  /// Verify peer Finished data with a full scan.
  ///
  /// Both public inputs must be exactly Hash.length bytes. A
  /// success returns non-cloneable evidence retaining the
  /// selected suite, exact public transcript hash, and exact
  /// peer verify-data that succeeded.
  VerifiedFinished verifyPeer(
    Uint8List transcriptHash,
    Uint8List peerVerifyData,
  ) {
    _checkTranscriptHash(transcriptHash);
    if (peerVerifyData.length != _hashLength) {
      throw const PeerVerifyDataLengthMismatch();
    }

    final expected = ZeroizingBytes(Uint8List(maxFinishedLength));
    try {
      _computeVerifyData(transcriptHash, expected.bytes);
      if (!verifyHmac(
        Uint8List.sublistView(expected.bytes, 0, _hashLength),
        peerVerifyData,
      )) {
        throw const VerifyDataMismatch();
      }
    } finally {
      expected.dispose();
    }

    return VerifiedFinished._(
      _storage._selectedSuite,
      _storage._role,
      Uint8List.fromList(transcriptHash),
      Uint8List.fromList(peerVerifyData),
    );
  }

  int get _hashLength =>
      _storage._selectedSuite.parameters.hkdfHash.outputLength;

  void _checkTranscriptHash(Uint8List transcriptHash) {
    if (transcriptHash.length != _hashLength) {
      throw const FinishedTranscriptHashLengthMismatch();
    }
  }

  // The HMAC inputs are fixed valid shapes (a 32/48-byte key
  // slice and an exactly-Hash.length message), so no HMAC
  // failure is reachable; the `Mac` variant still exists for
  // the composed error contract.
  void _computeVerifyData(Uint8List transcriptHash, Uint8List output) {
    final key = Uint8List.sublistView(_storage._key.bytes, 0, _hashLength);
    final Uint8List tag;
    switch (_storage._selectedSuite.parameters.hkdfHash) {
      case HkdfHash.sha256:
        tag = hmacSha256(key, transcriptHash);
      case HkdfHash.sha384:
        tag = hmacSha384(key, transcriptHash);
    }
    final guarded = ZeroizingBytes(tag);
    try {
      output.setRange(0, _hashLength, guarded.bytes);
    } finally {
      guarded.dispose();
    }
  }

  @override
  String toString() {
    final suite = _storage._selectedSuite.parameters.suite;
    final hash = _storage._selectedSuite.parameters.hkdfHash;
    return 'FinishedKey { suite: ${_suiteDebug(suite)}, '
        'role: ${_storage._role._debug}, '
        'hash: ${_hashDebug(hash)}, '
        'key: "[REDACTED]", .. }';
  }
}

/// Derive `HKDF-Expand-Label(BaseKey, "finished", "", Hash.length)`.
///
/// Existing storage is wiped before validation. The BaseKey
/// algorithm must match the selected suite retained by
/// `storage`. Success returns only a borrowed view, so secret
/// key bytes never cross the return by value.
///
/// The fixed label, empty context, and gated output length
/// make the expansion infallible, so no `KeyDerivation`
/// translation is reachable; the variant still exists for the
/// composed error contract.
FinishedKey deriveFinishedKey(HkdfPrk baseKey, FinishedKeyStorage storage) {
  storage._clear();
  final expectedHash = _fixedHash(storage._selectedSuite.parameters.hkdfHash);
  if (baseKey.algorithm != expectedHash) {
    throw const HashMismatch();
  }

  final hashLength = expectedHash.hashLen;
  hkdfExpandLabelFixed(
    baseKey,
    _finishedLabel,
    _emptyContext,
    Uint8List.sublistView(storage._key.bytes, 0, hashLength),
  );

  return FinishedKey._(storage);
}

/// Evidence that peer verify-data authenticated one exact
/// transcript hash.
///
/// This value is intentionally non-cloneable so later
/// handshake-state code can consume one verification result
/// for one state transition. There is deliberately no value
/// equality: the reference struct carries none.
final class VerifiedFinished {
  const VerifiedFinished._(
    this._selectedSuite,
    this._role,
    this._transcriptHash,
    this._peerVerifyData,
  );

  final SelectedCipherSuite _selectedSuite;
  final FinishedRole _role;
  final Uint8List _transcriptHash;
  final Uint8List _peerVerifyData;

  /// Return the policy-selected suite used by the verified operation.
  SelectedCipherSuite get selectedSuite => _selectedSuite;

  /// Return the client/server sender role authenticated by this evidence.
  FinishedRole get role => _role;

  /// Borrow the exact public transcript hash that was verified.
  Uint8List get transcriptHash => _transcriptHash;

  /// Borrow the exact public peer verify-data that authenticated
  /// successfully.
  Uint8List get peerVerifyData => _peerVerifyData;

  @override
  String toString() {
    final hashLength = _selectedSuite.parameters.hkdfHash.outputLength;
    return 'VerifiedFinished { suite: ${_suiteDebug(_selectedSuite.parameters.suite)}, '
        'role: ${_role._debug}, transcript_hash_length: $hashLength, '
        'peer_verify_data_length: $hashLength, .. }';
  }
}

FixedHkdfHash _fixedHash(HkdfHash hash) => switch (hash) {
  HkdfHash.sha256 => FixedHkdfHash.sha256,
  HkdfHash.sha384 => FixedHkdfHash.sha384,
};
