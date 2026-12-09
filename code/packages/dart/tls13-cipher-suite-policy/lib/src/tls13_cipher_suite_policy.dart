// SPDX-License-Identifier: Apache-2.0
//
// Data-driven TLS 1.3 cipher-suite and per-key record policy.
//
// A cipher suite names one AEAD and one hash used by HKDF, and
// fixes the AEAD key, IV, and authentication-tag lengths. This
// library deliberately stops at policy: it does not negotiate
// a suite, derive traffic secrets, store key material,
// construct nonce state, or invoke cryptography.

/// A conservative integer ceiling below RFC 8446 section 5.5's
/// `2^24.5` full-size-record AES-GCM limit.
final BigInt aesGcmMaxRecordsPerKey = BigInt.from(1 << 24);

/// The number of cipher suites recognized by this package.
const int supportedCipherSuiteCount = 3;

/// The ChaCha20-Poly1305 per-key record maximum (`u64::MAX`,
/// sequence-bound).
final BigInt _chachaMaxRecordsPerKey = BigInt.parse('18446744073709551615');

/// Repository-targeted TLS 1.3 AEAD algorithm identifiers.
///
/// These values are routing metadata. Possessing one does not
/// prove that an implementation exists or is suitable for
/// production use.
enum AeadAlgorithm {
  /// AES-GCM with a 128-bit key.
  aes128Gcm,

  /// AES-GCM with a 256-bit key.
  aes256Gcm,

  /// ChaCha20 with Poly1305 authentication.
  chacha20Poly1305;

  /// The reference `{:?}` spelling, for the composed renderings.
  String get _debug => switch (this) {
        AeadAlgorithm.aes128Gcm => 'Aes128Gcm',
        AeadAlgorithm.aes256Gcm => 'Aes256Gcm',
        AeadAlgorithm.chacha20Poly1305 => 'Chacha20Poly1305',
      };
}

/// Hash algorithms used by the TLS 1.3 HKDF key schedule.
enum HkdfHash {
  /// SHA-256 with a 32-byte output.
  sha256,

  /// SHA-384 with a 48-byte output.
  sha384;

  /// Return the digest output length used as TLS 1.3 `Hash.length`.
  int get outputLength => switch (this) {
        HkdfHash.sha256 => 32,
        HkdfHash.sha384 => 48,
      };

  /// The reference `{:?}` spelling, for the composed renderings.
  String get _debug => switch (this) {
        HkdfHash.sha256 => 'Sha256',
        HkdfHash.sha384 => 'Sha384',
      };
}

/// The supported RFC 8446 TLS 1.3 cipher suites.
///
/// AES-CCM suites remain intentionally absent until separate
/// repository-owned primitives and usage limits are reviewed.
enum CipherSuite {
  /// `TLS_AES_128_GCM_SHA256` (`0x1301`).
  tlsAes128GcmSha256,

  /// `TLS_AES_256_GCM_SHA384` (`0x1302`).
  tlsAes256GcmSha384,

  /// `TLS_CHACHA20_POLY1305_SHA256` (`0x1303`).
  tlsChacha20Poly1305Sha256;

  /// Decode one exact supported TLS 1.3 cipher-suite wire
  /// identifier. Identifiers outside `0..65535` are
  /// unrepresentable as the reference `u16`, so they join the
  /// unknown channel: they are not supported suites either.
  static CipherSuite fromWireId(int wireId) => switch (wireId) {
        0x1301 => CipherSuite.tlsAes128GcmSha256,
        0x1302 => CipherSuite.tlsAes256GcmSha384,
        0x1303 => CipherSuite.tlsChacha20Poly1305Sha256,
        _ => throw PolicyError.unknownCipherSuite,
      };

  /// Return this suite's two-byte TLS wire identifier.
  int get wireId => switch (this) {
        CipherSuite.tlsAes128GcmSha256 => 0x1301,
        CipherSuite.tlsAes256GcmSha384 => 0x1302,
        CipherSuite.tlsChacha20Poly1305Sha256 => 0x1303,
      };

  /// Return the immutable standard parameters bound to this suite.
  CipherSuiteParameters get parameters => switch (this) {
        CipherSuite.tlsAes128GcmSha256 => CipherSuiteParameters._(
            this,
            AeadAlgorithm.aes128Gcm,
            HkdfHash.sha256,
            16,
            aesGcmMaxRecordsPerKey,
          ),
        CipherSuite.tlsAes256GcmSha384 => CipherSuiteParameters._(
            this,
            AeadAlgorithm.aes256Gcm,
            HkdfHash.sha384,
            32,
            aesGcmMaxRecordsPerKey,
          ),
        CipherSuite.tlsChacha20Poly1305Sha256 => CipherSuiteParameters._(
            this,
            AeadAlgorithm.chacha20Poly1305,
            HkdfHash.sha256,
            32,
            _chachaMaxRecordsPerKey,
          ),
      };

  int get _policyIndex => switch (this) {
        CipherSuite.tlsAes128GcmSha256 => 0,
        CipherSuite.tlsAes256GcmSha384 => 1,
        CipherSuite.tlsChacha20Poly1305Sha256 => 2,
      };

  /// The reference `{:?}` spelling, for the composed renderings.
  String get _debug => switch (this) {
        CipherSuite.tlsAes128GcmSha256 => 'TlsAes128GcmSha256',
        CipherSuite.tlsAes256GcmSha384 => 'TlsAes256GcmSha384',
        CipherSuite.tlsChacha20Poly1305Sha256 => 'TlsChacha20Poly1305Sha256',
      };
}

/// Immutable RFC-bound parameters for one supported suite.
///
/// The constructor is private so callers cannot associate a
/// standard wire identifier with different algorithm or length
/// metadata.
final class CipherSuiteParameters {
  const CipherSuiteParameters._(
    this._suite,
    this._aead,
    this._hkdfHash,
    this._keyLength,
    this._maximumRecordsPerKey,
  );

  final CipherSuite _suite;
  final AeadAlgorithm _aead;
  final HkdfHash _hkdfHash;
  final int _keyLength;
  final BigInt _maximumRecordsPerKey;

  /// Return the suite to which every remaining field is bound.
  CipherSuite get suite => _suite;

  /// Return the AEAD routing identifier.
  AeadAlgorithm get aead => _aead;

  /// Return the HKDF hash routing identifier.
  HkdfHash get hkdfHash => _hkdfHash;

  /// Return the exact traffic-key length in bytes.
  int get keyLength => _keyLength;

  /// Return the exact static-IV and per-record nonce length in
  /// bytes. Every currently supported RFC 8446 AEAD has a
  /// 96-bit nonce and a 128-bit authentication tag.
  int get ivLength => 12;

  /// Return the exact authentication-tag length in bytes.
  int get tagLength => 16;

  /// Return the maximum record count accepted for one traffic key.
  BigInt get maximumRecordsPerKey => _maximumRecordsPerKey;

  // The suite determines every other field (descriptors are only
  // built by `CipherSuite.parameters`), so comparing the suite
  // compares the whole value.
  @override
  bool operator ==(Object other) =>
      other is CipherSuiteParameters && other._suite == _suite;

  @override
  int get hashCode => Object.hash(
        _suite,
        _aead,
        _hkdfHash,
        _keyLength,
        _maximumRecordsPerKey,
      );

  @override
  String toString() =>
      'CipherSuiteParameters { suite: ${_suite._debug}, aead: ${_aead._debug}, '
      'hkdf_hash: ${_hkdfHash._debug}, key_length: $_keyLength, iv_length: 12, '
      'tag_length: 16, maximum_records_per_key: $_maximumRecordsPerKey }';
}

/// Stable, redacted cipher-suite policy failures.
///
/// Errors retain neither wire identifiers nor caller-selected
/// record limits. The rendering carries the reference
/// `Display` text (Dart has a single rendering channel).
enum PolicyError implements Exception {
  /// The wire identifier is not one of the three supported suites.
  unknownCipherSuite,

  /// The caller attempted to construct a policy with no suites.
  emptyPolicy,

  /// The caller repeated a suite in one allowlist.
  duplicateCipherSuite,

  /// A zero-record ceiling was requested.
  invalidRecordLimit,

  /// A record ceiling exceeded the standard suite maximum.
  recordLimitExceeded,

  /// A known suite was not present in the caller's allowlist.
  disallowedCipherSuite;

  /// The reference `Display` message.
  String get message => switch (this) {
        PolicyError.unknownCipherSuite => 'unknown TLS 1.3 cipher suite',
        PolicyError.emptyPolicy => 'empty TLS 1.3 cipher-suite policy',
        PolicyError.duplicateCipherSuite => 'duplicate TLS 1.3 cipher suite',
        PolicyError.invalidRecordLimit => 'invalid TLS 1.3 record limit',
        PolicyError.recordLimitExceeded =>
          'TLS 1.3 record limit exceeds suite maximum',
        PolicyError.disallowedCipherSuite =>
          'TLS 1.3 cipher suite is not allowed',
      };

  @override
  String toString() => message;
}

/// One validated caller authorization entry.
final class CipherSuitePolicyEntry {
  const CipherSuitePolicyEntry._(this._suite, this._recordLimit);

  /// Bind an allowed suite to an explicit nonzero per-key record
  /// ceiling. Negative ceilings are unrepresentable as the
  /// reference `u64`, so they join the zero channel.
  factory CipherSuitePolicyEntry(
    CipherSuite suite,
    BigInt recordLimit,
  ) {
    if (recordLimit <= BigInt.zero) {
      throw PolicyError.invalidRecordLimit;
    }
    if (recordLimit > suite.parameters.maximumRecordsPerKey) {
      throw PolicyError.recordLimitExceeded;
    }
    return CipherSuitePolicyEntry._(suite, recordLimit);
  }

  final CipherSuite _suite;
  final BigInt _recordLimit;

  /// Return the authorized suite.
  CipherSuite get suite => _suite;

  /// Return the caller-selected record ceiling.
  BigInt get recordLimit => _recordLimit;

  @override
  bool operator ==(Object other) =>
      other is CipherSuitePolicyEntry &&
      other._suite == _suite &&
      other._recordLimit == _recordLimit;

  @override
  int get hashCode => Object.hash(_suite, _recordLimit);

  @override
  String toString() => 'CipherSuitePolicyEntry { suite: ${_suite._debug}, '
      'record_limit: $_recordLimit }';
}

/// Allocation-free allowlist and per-suite record policy.
final class CipherSuitePolicy {
  const CipherSuitePolicy._(this._recordLimits);

  /// Validate a non-empty, duplicate-free suite allowlist.
  factory CipherSuitePolicy(List<CipherSuitePolicyEntry> entries) {
    if (entries.isEmpty) {
      throw PolicyError.emptyPolicy;
    }
    // Zero means disallowed because validated record limits are
    // always nonzero.
    final recordLimits = List.filled(supportedCipherSuiteCount, BigInt.zero);
    for (final entry in entries) {
      final index = entry._suite._policyIndex;
      if (recordLimits[index] != BigInt.zero) {
        throw PolicyError.duplicateCipherSuite;
      }
      recordLimits[index] = entry._recordLimit;
    }
    return CipherSuitePolicy._(recordLimits);
  }

  final List<BigInt> _recordLimits;

  /// Select one exact wire identifier already authorized by this
  /// policy.
  SelectedCipherSuite select(int wireId) {
    final suite = CipherSuite.fromWireId(wireId);
    final recordLimit = _recordLimits[suite._policyIndex];
    if (recordLimit == BigInt.zero) {
      throw PolicyError.disallowedCipherSuite;
    }
    return SelectedCipherSuite._(suite.parameters, recordLimit);
  }

  /// Return whether one typed suite is in this policy.
  bool allows(CipherSuite suite) =>
      _recordLimits[suite._policyIndex] != BigInt.zero;

  @override
  bool operator ==(Object other) =>
      other is CipherSuitePolicy &&
      other._recordLimits[0] == _recordLimits[0] &&
      other._recordLimits[1] == _recordLimits[1] &&
      other._recordLimits[2] == _recordLimits[2];

  @override
  int get hashCode => Object.hash(
        _recordLimits[0],
        _recordLimits[1],
        _recordLimits[2],
      );

  @override
  String toString() =>
      'CipherSuitePolicy { record_limits: [${_recordLimits[0]}, '
      '${_recordLimits[1]}, ${_recordLimits[2]}] }';
}

/// One policy-authorized suite with all routing and length
/// parameters bound.
final class SelectedCipherSuite {
  const SelectedCipherSuite._(this._parameters, this._recordLimit);

  final CipherSuiteParameters _parameters;
  final BigInt _recordLimit;

  /// Return the immutable standard descriptor.
  CipherSuiteParameters get parameters => _parameters;

  /// Return the caller-selected per-key record ceiling.
  BigInt get recordLimit => _recordLimit;

  @override
  bool operator ==(Object other) =>
      other is SelectedCipherSuite &&
      other._parameters == _parameters &&
      other._recordLimit == _recordLimit;

  @override
  int get hashCode => Object.hash(_parameters, _recordLimit);

  @override
  String toString() => 'SelectedCipherSuite { parameters: $_parameters, '
      'record_limit: $_recordLimit }';
}
