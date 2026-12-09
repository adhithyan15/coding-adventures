library;

// SPDX-License-Identifier: Apache-2.0
//
// Exact, bounded TLS 1.3 `ClientHello` message-body decoding.
//
// RFC 9846 section 4.2.2 fixes the legacy version and compression fields,
// bounds the legacy session ID, and carries preference-ordered cipher suites
// plus a mandatory extension vector. This package owns only that structural
// body shape and delegates extension framing to `tls13-extension-block`.

import 'dart:typed_data';

import 'package:coding_adventures_tls13_extension_block/tls13_extension_block.dart';

/// TLS 1.3's fixed ClientHello legacy version (`TLS 1.2`).
const int clientHelloLegacyVersion = 0x0303;

/// The fixed ClientHello random length.
const int clientRandomLength = 32;

/// RFC 8446's legacy-session-ID ceiling.
const int maxLegacySessionIdLength = 32;

/// RFC 8446's largest possible count of two-byte cipher-suite identifiers.
const int maxCipherSuiteCount = 32767;

/// RFC 9846's corrected minimum ClientHello extension-vector payload length.
const int minClientHelloExtensionPayloadLength = 7;

/// Caller-selected resource limits for one ClientHello body.
final class ClientHelloLimits {
  const ClientHelloLimits._(this._maxCipherSuiteCount, this._extensionLimits);

  /// Validate the suite-count ceiling and retain validated extension limits.
  ///
  /// A zero or out-of-protocol ceiling joins the invalid
  /// channel (negative ceilings are unrepresentable as the
  /// reference `usize` and join it too).
  factory ClientHelloLimits(
    int maxCipherSuiteCount,
    ExtensionBlockLimits extensionLimits,
  ) {
    if (maxCipherSuiteCount <= 0 ||
        maxCipherSuiteCount > maxCipherSuiteCountUpperBound) {
      throw ClientHelloError.invalidCipherSuiteLimit;
    }
    return ClientHelloLimits._(maxCipherSuiteCount, extensionLimits);
  }

  final int _maxCipherSuiteCount;
  final ExtensionBlockLimits _extensionLimits;

  /// Return the maximum accepted cipher-suite count.
  int get maxCipherSuiteCount => _maxCipherSuiteCount;

  /// Return the extension-block limits applied by the decoder.
  ExtensionBlockLimits get extensionLimits => _extensionLimits;

  @override
  bool operator ==(Object other) =>
      other is ClientHelloLimits &&
      other._maxCipherSuiteCount == _maxCipherSuiteCount &&
      other._extensionLimits == _extensionLimits;

  @override
  int get hashCode => Object.hash(_maxCipherSuiteCount, _extensionLimits);

  /// Byte-exact with the reference's derived `Debug`, nesting
  /// the dependency lane's own `Debug` mirror.
  @override
  String toString() =>
      'ClientHelloLimits { max_cipher_suite_count: $_maxCipherSuiteCount, '
      'extension_limits: $_extensionLimits }';
}

/// Alias keeping the factory bound readable next to the parameter.
const int maxCipherSuiteCountUpperBound = maxCipherSuiteCount;

enum _ClientHelloErrorKind {
  invalidCipherSuiteLimit,
  missingFixedFields,
  invalidLegacyVersion,
  legacySessionIdTooLong,
  truncatedLegacySessionId,
  missingCipherSuiteLength,
  emptyCipherSuiteList,
  oddCipherSuiteLength,
  tooManyCipherSuites,
  truncatedCipherSuites,
  missingCompressionMethodsLength,
  truncatedCompressionMethods,
  invalidCompressionMethods,
  extensionVectorTooShort,
  extensions,
}

/// Stable, payload-free ClientHello framing and resource failures.
///
/// The single reference error type, units and the extension
/// wrapper alike. Dart carries the `Display` text (single
/// rendering channel); the `{:?}` spelling is exposed as
/// [debugName].
final class ClientHelloError implements Exception {
  const ClientHelloError._(this._kind, [this._cause]);

  /// The caller supplied a zero or out-of-protocol cipher-suite limit.
  static const invalidCipherSuiteLimit =
      ClientHelloError._(_ClientHelloErrorKind.invalidCipherSuiteLimit);

  /// The body omitted part of the fixed legacy version, random, or
  /// session length.
  static const missingFixedFields =
      ClientHelloError._(_ClientHelloErrorKind.missingFixedFields);

  /// The legacy version was not the TLS 1.3-required `0x0303` value.
  static const invalidLegacyVersion =
      ClientHelloError._(_ClientHelloErrorKind.invalidLegacyVersion);

  /// The declared legacy session ID exceeded 32 bytes.
  static const legacySessionIdTooLong =
      ClientHelloError._(_ClientHelloErrorKind.legacySessionIdTooLong);

  /// The body ended inside the declared legacy session ID.
  static const truncatedLegacySessionId =
      ClientHelloError._(_ClientHelloErrorKind.truncatedLegacySessionId);

  /// The two-byte cipher-suite vector length was absent or incomplete.
  static const missingCipherSuiteLength =
      ClientHelloError._(_ClientHelloErrorKind.missingCipherSuiteLength);

  /// The cipher-suite vector contained no identifiers.
  static const emptyCipherSuiteList =
      ClientHelloError._(_ClientHelloErrorKind.emptyCipherSuiteList);

  /// The cipher-suite vector length was not an even number of bytes.
  static const oddCipherSuiteLength =
      ClientHelloError._(_ClientHelloErrorKind.oddCipherSuiteLength);

  /// The declared cipher-suite count exceeded the caller limit.
  static const tooManyCipherSuites =
      ClientHelloError._(_ClientHelloErrorKind.tooManyCipherSuites);

  /// The body ended inside the declared cipher-suite vector.
  static const truncatedCipherSuites =
      ClientHelloError._(_ClientHelloErrorKind.truncatedCipherSuites);

  /// The one-byte compression-method vector length was absent.
  static const missingCompressionMethodsLength =
      ClientHelloError._(_ClientHelloErrorKind.missingCompressionMethodsLength);

  /// The body ended inside the declared compression-method vector.
  static const truncatedCompressionMethods =
      ClientHelloError._(_ClientHelloErrorKind.truncatedCompressionMethods);

  /// The vector was not exactly the single null compression method.
  static const invalidCompressionMethods =
      ClientHelloError._(_ClientHelloErrorKind.invalidCompressionMethods);

  /// The decoded extension payload was shorter than the ClientHello minimum.
  static const extensionVectorTooShort =
      ClientHelloError._(_ClientHelloErrorKind.extensionVectorTooShort);

  /// Generic extension-vector framing or resource validation failed.
  factory ClientHelloError.extensions(ExtensionBlockError cause) =>
      ClientHelloError._(_ClientHelloErrorKind.extensions, cause);

  final _ClientHelloErrorKind _kind;
  final ExtensionBlockError? _cause;

  /// The reference `{:?}` spelling, re-spelling the dependency
  /// variant through an exhaustive fail-closed switch.
  String get debugName => switch (_kind) {
        _ClientHelloErrorKind.invalidCipherSuiteLimit =>
          'InvalidCipherSuiteLimit',
        _ClientHelloErrorKind.missingFixedFields => 'MissingFixedFields',
        _ClientHelloErrorKind.invalidLegacyVersion => 'InvalidLegacyVersion',
        _ClientHelloErrorKind.legacySessionIdTooLong =>
          'LegacySessionIdTooLong',
        _ClientHelloErrorKind.truncatedLegacySessionId =>
          'TruncatedLegacySessionId',
        _ClientHelloErrorKind.missingCipherSuiteLength =>
          'MissingCipherSuiteLength',
        _ClientHelloErrorKind.emptyCipherSuiteList => 'EmptyCipherSuiteList',
        _ClientHelloErrorKind.oddCipherSuiteLength => 'OddCipherSuiteLength',
        _ClientHelloErrorKind.tooManyCipherSuites => 'TooManyCipherSuites',
        _ClientHelloErrorKind.truncatedCipherSuites => 'TruncatedCipherSuites',
        _ClientHelloErrorKind.missingCompressionMethodsLength =>
          'MissingCompressionMethodsLength',
        _ClientHelloErrorKind.truncatedCompressionMethods =>
          'TruncatedCompressionMethods',
        _ClientHelloErrorKind.invalidCompressionMethods =>
          'InvalidCompressionMethods',
        _ClientHelloErrorKind.extensionVectorTooShort =>
          'ExtensionVectorTooShort',
        _ClientHelloErrorKind.extensions => 'Extensions(${switch (_cause!) {
            ExtensionBlockError.invalidLimits => 'InvalidLimits',
            ExtensionBlockError.missingBlockLength => 'MissingBlockLength',
            ExtensionBlockError.blockLengthMismatch => 'BlockLengthMismatch',
            ExtensionBlockError.blockTooLong => 'BlockTooLong',
            ExtensionBlockError.truncatedExtensionHeader =>
              'TruncatedExtensionHeader',
            ExtensionBlockError.truncatedExtensionData =>
              'TruncatedExtensionData',
            ExtensionBlockError.tooManyExtensions => 'TooManyExtensions',
            ExtensionBlockError.duplicateExtension => 'DuplicateExtension',
          }})',
      };

  /// The reference's `Display` rendering.
  @override
  String toString() => switch (_kind) {
        _ClientHelloErrorKind.invalidCipherSuiteLimit =>
          'invalid ClientHello cipher-suite limit',
        _ClientHelloErrorKind.missingFixedFields =>
          'missing ClientHello fixed fields',
        _ClientHelloErrorKind.invalidLegacyVersion =>
          'invalid ClientHello legacy version',
        _ClientHelloErrorKind.legacySessionIdTooLong =>
          'ClientHello legacy session ID is too long',
        _ClientHelloErrorKind.truncatedLegacySessionId =>
          'truncated ClientHello legacy session ID',
        _ClientHelloErrorKind.missingCipherSuiteLength =>
          'missing ClientHello cipher-suite length',
        _ClientHelloErrorKind.emptyCipherSuiteList =>
          'empty ClientHello cipher-suite list',
        _ClientHelloErrorKind.oddCipherSuiteLength =>
          'odd ClientHello cipher-suite length',
        _ClientHelloErrorKind.tooManyCipherSuites =>
          'ClientHello cipher-suite list exceeds caller limit',
        _ClientHelloErrorKind.truncatedCipherSuites =>
          'truncated ClientHello cipher-suite list',
        _ClientHelloErrorKind.missingCompressionMethodsLength =>
          'missing ClientHello compression-method length',
        _ClientHelloErrorKind.truncatedCompressionMethods =>
          'truncated ClientHello compression methods',
        _ClientHelloErrorKind.invalidCompressionMethods =>
          'invalid ClientHello compression methods',
        _ClientHelloErrorKind.extensionVectorTooShort =>
          'ClientHello extension vector is too short',
        _ClientHelloErrorKind.extensions =>
          'invalid ClientHello extension vector',
      };

  @override
  bool operator ==(Object other) =>
      other is ClientHelloError &&
      other._kind == _kind &&
      other._cause == _cause;

  @override
  int get hashCode => Object.hash(_kind, _cause);
}

/// One exact borrowed, structurally decoded TLS 1.3 ClientHello body.
///
/// Later offer and extension policy can remain attached to
/// this exact parse. Borrowed bytes are views into the
/// decoded input: callers must not mutate them.
final class ClientHelloMessage {
  const ClientHelloMessage._(
    this._body,
    this._random,
    this._legacySessionId,
    this._cipherSuiteBytes,
    this._extensions,
  );

  final Uint8List _body;
  final Uint8List _random;
  final Uint8List _legacySessionId;
  final Uint8List _cipherSuiteBytes;
  final ExtensionBlock _extensions;

  /// Borrow the exact complete handshake body supplied to the decoder.
  Uint8List get body => _body;

  /// Borrow the exact 32-byte ClientHello random.
  Uint8List get random => _random;

  /// Borrow the exact zero-through-32-byte legacy session ID.
  Uint8List get legacySessionId => _legacySessionId;

  /// Return the number of offered cipher suites.
  int get cipherSuiteCount => _cipherSuiteBytes.length ~/ 2;

  /// Return one cipher-suite identifier by preference index,
  /// or null when the index is out of range.
  int? cipherSuite(int index) {
    final start = index * 2;
    final end = start + 2;
    if (start < 0 || end > _cipherSuiteBytes.length) {
      return null;
    }
    return (_cipherSuiteBytes[start] << 8) | _cipherSuiteBytes[start + 1];
  }

  /// Iterate over offered cipher suites in wire preference order.
  CipherSuiteIter get cipherSuites => CipherSuiteIter._(_cipherSuiteBytes, 0);

  /// Borrow the exact structurally decoded extension block.
  ExtensionBlock get extensions => _extensions;

  /// Byte-exact with the reference's manual `Debug`.
  @override
  String toString() =>
      'ClientHelloMessage { body: "[OPAQUE]", random: "[OPAQUE]", '
      'legacy_session_id_length: ${_legacySessionId.length}, '
      'cipher_suite_count: $cipherSuiteCount, '
      'extension_count: ${_extensions.length}, '
      'extension_payload_length: ${_extensions.payloadLength}, .. }';
}

/// Exact-size iterator over borrowed two-byte cipher-suite identifiers.
///
/// The iterable is the iterator itself, exactly as in the
/// reference: iterating consumes, and a fresh traversal
/// starts from [ClientHelloMessage.cipherSuites]. Exhaustion
/// is fused: [moveNext] stays false once spent.
final class CipherSuiteIter extends Iterable<int> implements Iterator<int> {
  CipherSuiteIter._(this._bytes, this._offset);

  final Uint8List _bytes;
  int _offset;
  int _current = 0;

  /// Return the number of suites not yet yielded.
  int get length => (_bytes.length - _offset) ~/ 2;

  /// Alias spelling the reference `remaining_suite_count` field.
  int get remainingSuiteCount => length;

  @override
  int get current => _current;

  @override
  bool moveNext() {
    if (_offset + 2 > _bytes.length) {
      return false;
    }
    _current = (_bytes[_offset] << 8) | _bytes[_offset + 1];
    _offset += 2;
    return true;
  }

  @override
  CipherSuiteIter get iterator => this;

  /// Byte-exact with the reference's manual `Debug`.
  @override
  String toString() => 'CipherSuiteIter { remaining_suite_count: $length, '
      'remaining: "[OPAQUE]", .. }';
}

/// Decode one exact RFC 8446 section 4.1.2 TLS 1.3 ClientHello body.
ClientHelloMessage decodeClientHello(
  Uint8List body,
  ClientHelloLimits limits,
) {
  const fixedPrefixLength = 2 + clientRandomLength + 1;
  if (body.length < fixedPrefixLength) {
    throw ClientHelloError.missingFixedFields;
  }
  if (((body[0] << 8) | body[1]) != clientHelloLegacyVersion) {
    throw ClientHelloError.invalidLegacyVersion;
  }

  // Infallible: the length check above proves bytes 2..34 exist,
  // so the reference's `try_from` error arm is dead here.
  final random = Uint8List.view(body.buffer, body.offsetInBytes + 2, 32);
  final sessionIdLength = body[34];
  if (sessionIdLength > maxLegacySessionIdLength) {
    throw ClientHelloError.legacySessionIdTooLong;
  }

  // `35 + sessionIdLength <= 67`: the reference's
  // `checked_add` overflow arm is dead; only truncation is live.
  const sessionStart = fixedPrefixLength;
  final sessionEnd = sessionStart + sessionIdLength;
  if (body.length < sessionEnd) {
    throw ClientHelloError.truncatedLegacySessionId;
  }
  final legacySessionId = Uint8List.view(
    body.buffer,
    body.offsetInBytes + sessionStart,
    sessionIdLength,
  );

  final suiteLengthEnd = sessionEnd + 2;
  if (body.length < suiteLengthEnd) {
    throw ClientHelloError.missingCipherSuiteLength;
  }
  final suiteLength = (body[sessionEnd] << 8) | body[sessionEnd + 1];
  if (suiteLength == 0) {
    throw ClientHelloError.emptyCipherSuiteList;
  }
  if (suiteLength & 1 != 0) {
    throw ClientHelloError.oddCipherSuiteLength;
  }
  if (suiteLength ~/ 2 > limits.maxCipherSuiteCount) {
    throw ClientHelloError.tooManyCipherSuites;
  }
  // `suiteLengthEnd + suiteLength <= 65604`: the overflow arm
  // is dead; only truncation is live.
  final suitesEnd = suiteLengthEnd + suiteLength;
  if (body.length < suitesEnd) {
    throw ClientHelloError.truncatedCipherSuites;
  }
  final cipherSuiteBytes = Uint8List.view(
    body.buffer,
    body.offsetInBytes + suiteLengthEnd,
    suiteLength,
  );

  if (suitesEnd >= body.length) {
    throw ClientHelloError.missingCompressionMethodsLength;
  }
  final compressionLength = body[suitesEnd];
  final compressionStart = suitesEnd + 1;
  // `compressionStart + compressionLength <= 65860`: the
  // overflow arm is dead; only truncation is live.
  final compressionEnd = compressionStart + compressionLength;
  if (body.length < compressionEnd) {
    throw ClientHelloError.truncatedCompressionMethods;
  }
  if (compressionLength != 1 || body[compressionStart] != 0) {
    throw ClientHelloError.invalidCompressionMethods;
  }

  final ExtensionBlock extensions;
  try {
    extensions = decodeExtensionBlock(
      Uint8List.view(
        body.buffer,
        body.offsetInBytes + compressionEnd,
        body.length - compressionEnd,
      ),
      limits.extensionLimits,
    );
  } on ExtensionBlockError catch (cause) {
    throw ClientHelloError.extensions(cause);
  }
  if (extensions.payloadLength < minClientHelloExtensionPayloadLength) {
    throw ClientHelloError.extensionVectorTooShort;
  }

  return ClientHelloMessage._(
    body,
    random,
    legacySessionId,
    cipherSuiteBytes,
    extensions,
  );
}
