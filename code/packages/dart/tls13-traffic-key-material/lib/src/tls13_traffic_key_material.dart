library;

// SPDX-License-Identifier: Apache-2.0
//
// Cipher-suite-bound fixed-memory TLS 1.3 traffic key and IV derivation.
//
// RFC 8446 section 7.3 derives the record-protection key and static IV from
// one traffic secret using `HKDF-Expand-Label` with the labels `"key"` and
// `"iv"` and an empty context. This package binds those operations to one
// selected suite. It is only a key-schedule prerequisite: it does not
// negotiate a suite, derive traffic secrets, invoke an AEAD, protect records,
// process a handshake, validate certificates, perform I/O, or provide TLS or
// HTTPS.

import 'dart:typed_data';

import 'package:coding_adventures_hkdf/hkdf.dart';
import 'package:coding_adventures_tls13_cipher_suite_policy/tls13_cipher_suite_policy.dart';
import 'package:coding_adventures_tls13_hkdf_label/tls13_hkdf_label.dart';
import 'package:coding_adventures_zeroize/zeroize.dart';

/// Largest traffic-key length among the admitted cipher suites.
const int maxTrafficKeyLength = 32;

/// Largest static-IV length among the admitted cipher suites.
const int maxTrafficIvLength = 12;

/// Stable failures for traffic key and static-IV derivation.
///
/// Categories retain no traffic-secret, key, or IV bytes and
/// no caller-supplied lengths. The rendering carries the
/// reference `Display` text (Dart has a single rendering
/// channel); [debugName] carries the reference `{:?}`
/// spelling.
sealed class TrafficKeyMaterialError implements Exception {
  const TrafficKeyMaterialError();

  /// The reference `{:?}` spelling.
  String get debugName;
}

/// The traffic secret's fixed HKDF hash did not match the selected suite.
final class TrafficHashMismatch extends TrafficKeyMaterialError {
  const TrafficHashMismatch();

  @override
  bool operator ==(Object other) => other is TrafficHashMismatch;

  @override
  int get hashCode => 0;

  @override
  String get debugName => 'HashMismatch';

  @override
  String toString() =>
      'TLS 1.3 traffic secret hash does not match the selected cipher suite';
}

/// A future suite descriptor exceeded this package's reviewed fixed bounds.
final class TrafficUnsupportedParameters extends TrafficKeyMaterialError {
  const TrafficUnsupportedParameters();

  @override
  bool operator ==(Object other) => other is TrafficUnsupportedParameters;

  @override
  int get hashCode => 1;

  @override
  String get debugName => 'UnsupportedParameters';

  @override
  String toString() => 'TLS 1.3 cipher-suite parameters exceed reviewed bounds';
}

/// Repository-owned key expansion failed.
final class TrafficKeyDerivation extends TrafficKeyMaterialError {
  const TrafficKeyDerivation(this.error);

  /// The wrapped expansion failure.
  final HkdfExpandLabelError error;

  @override
  bool operator ==(Object other) =>
      other is TrafficKeyDerivation && other.error == error;

  @override
  int get hashCode => error.hashCode;

  @override
  String get debugName => 'KeyDerivation(${_expandLabelDebug(error)})';

  @override
  String toString() => 'TLS 1.3 traffic-key derivation failed: $error';
}

/// Repository-owned IV expansion failed.
final class TrafficIvDerivation extends TrafficKeyMaterialError {
  const TrafficIvDerivation(this.error);

  /// The wrapped expansion failure.
  final HkdfExpandLabelError error;

  @override
  bool operator ==(Object other) =>
      other is TrafficIvDerivation && other.error == error;

  @override
  int get hashCode => error.hashCode;

  @override
  String get debugName => 'IvDerivation(${_expandLabelDebug(error)})';

  @override
  String toString() => 'TLS 1.3 static-IV derivation failed: $error';
}

/// Non-cloneable caller-owned storage for one selected suite's key material.
///
/// Construction stores only public suite policy and zero
/// bytes. Successful [deriveTrafficKeyMaterial] calls write
/// key material into this storage and return a borrowed
/// [TrafficKeyMaterial] view; without that success evidence
/// this owner exposes no secret accessors.
///
/// Unlike the reference, wiping is explicit rather than
/// drop-glued: call [dispose] when the material is no longer
/// needed (derivation itself always wipes before validating).
final class TrafficKeyMaterialStorage {
  TrafficKeyMaterialStorage._(
    this._selectedSuite,
    this._key,
    this._iv,
  );

  /// Allocate fixed zeroed storage for one already-selected suite.
  ///
  /// The reference also rejects key/IV lengths above the
  /// fixed storage; every known suite fits (keys 16/32,
  /// IVs always 12), so that arm is dead.
  factory TrafficKeyMaterialStorage(SelectedCipherSuite selectedSuite) =>
      TrafficKeyMaterialStorage._(
        selectedSuite,
        Uint8List(maxTrafficKeyLength),
        Uint8List(maxTrafficIvLength),
      );

  final SelectedCipherSuite _selectedSuite;
  final Uint8List _key;
  final Uint8List _iv;

  /// Return the public policy-selected suite retained by this storage.
  SelectedCipherSuite get selectedSuite => _selectedSuite;

  void _clear() {
    zeroizeBytes(_key);
    zeroizeBytes(_iv);
  }

  /// Wipe the key and IV buffers.
  ///
  /// Call this when the material is no longer needed; it is
  /// the manual counterpart of the reference `Drop` wipe.
  void dispose() => _clear();

  /// Byte-exact with the reference's manual `Debug`.
  @override
  String toString() =>
      'TrafficKeyMaterialStorage { suite: ${_suiteDebug(_selectedSuite.parameters.suite)}, '
      'key_material: "[REDACTED]", .. }';
}

/// Success-only borrowed access to one derived traffic key and static IV.
///
/// Secret bytes remain in the caller-owned
/// [TrafficKeyMaterialStorage] and never cross the return by
/// value.
final class TrafficKeyMaterial {
  const TrafficKeyMaterial._(this._storage);

  final TrafficKeyMaterialStorage _storage;

  /// Return the policy-selected suite retained by this key material.
  SelectedCipherSuite get selectedSuite => _storage.selectedSuite;

  /// Return the immutable standard parameters retained by the selected suite.
  CipherSuiteParameters get parameters => selectedSuite.parameters;

  /// Return the AEAD routing identifier retained by the selected suite.
  AeadAlgorithm get aead => parameters.aead;

  /// Borrow the exact suite-selected traffic-key bytes.
  Uint8List get key =>
      Uint8List.sublistView(_storage._key, 0, parameters.keyLength);

  /// Borrow the exact suite-selected static-IV bytes.
  Uint8List get iv =>
      Uint8List.sublistView(_storage._iv, 0, parameters.ivLength);

  /// Return the caller-authorized maximum record count for this key.
  BigInt get recordLimit => selectedSuite.recordLimit;

  /// Byte-exact with the reference's manual `Debug`.
  @override
  String toString() =>
      'TrafficKeyMaterial { suite: ${_suiteDebug(parameters.suite)}, '
      'aead: ${_aeadDebug(parameters.aead)}, '
      'hash: ${_hashDebug(parameters.hkdfHash)}, '
      'key_length: ${parameters.keyLength}, '
      'iv_length: ${parameters.ivLength}, '
      'record_limit: $recordLimit, .. }';
}

/// Derive one selected suite's record-protection key and static IV.
///
/// The selected suite supplies the sole hash, key length, IV
/// length, labels, and empty-context policy. `trafficSecret`
/// must already be a valid TLS 1.3 traffic secret imported
/// into [HkdfPrk]; this function does not establish its
/// entropy, provenance, or place in a complete key schedule.
///
/// Existing bytes in `storage` are wiped before validation.
/// The key and IV are then derived into separate staging
/// owners; success first copies the exact prefixes into
/// caller-owned storage and returns a borrowed view.
TrafficKeyMaterial deriveTrafficKeyMaterial(
  HkdfPrk trafficSecret,
  TrafficKeyMaterialStorage storage,
) {
  storage._clear();
  final parameters = storage.selectedSuite.parameters;
  final expectedHash = _fixedHash(parameters.hkdfHash);
  if (trafficSecret.algorithm != expectedHash) {
    throw const TrafficHashMismatch();
  }

  final keyStaging = Uint8List(maxTrafficKeyLength);
  final ivStaging = Uint8List(maxTrafficIvLength);

  // Every dependency input below is length-verified (valid
  // PRK, short labels, empty context, exact key/IV-length
  // outputs within the framing and expansion bounds), so the
  // reference's infallible failure mappings are dead and
  // omitted: a dependency throw would propagate raw and loud.
  hkdfExpandLabelFixed(
    trafficSecret,
    _trafficKeyLabel,
    _emptyContext,
    Uint8List.sublistView(keyStaging, 0, parameters.keyLength),
  );
  hkdfExpandLabelFixed(
    trafficSecret,
    _trafficIvLabel,
    _emptyContext,
    Uint8List.sublistView(ivStaging, 0, parameters.ivLength),
  );

  storage._key.setRange(
    0,
    parameters.keyLength,
    Uint8List.sublistView(keyStaging, 0, parameters.keyLength),
  );
  storage._iv.setRange(
    0,
    parameters.ivLength,
    Uint8List.sublistView(ivStaging, 0, parameters.ivLength),
  );
  zeroizeBytes(keyStaging);
  zeroizeBytes(ivStaging);

  return TrafficKeyMaterial._(storage);
}

final Uint8List _trafficKeyLabel = Uint8List.fromList('key'.codeUnits);
final Uint8List _trafficIvLabel = Uint8List.fromList('iv'.codeUnits);
final Uint8List _emptyContext = Uint8List(0);

FixedHkdfHash _fixedHash(HkdfHash hash) => switch (hash) {
      HkdfHash.sha256 => FixedHkdfHash.sha256,
      HkdfHash.sha384 => FixedHkdfHash.sha384,
    };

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

String _hashDebug(HkdfHash hash) => switch (hash) {
      HkdfHash.sha256 => 'Sha256',
      HkdfHash.sha384 => 'Sha384',
    };

/// Reference `{:?}` re-spelling for the dependency expansion error.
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
