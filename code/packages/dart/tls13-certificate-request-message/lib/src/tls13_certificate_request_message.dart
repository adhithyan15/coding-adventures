// SPDX-License-Identifier: Apache-2.0
//
// Bounded TLS 1.3 `CertificateRequest` body decoding.
//
// A `CertificateRequest` body contains one length-prefixed
// opaque request context followed by one generic TLS
// extension block. This library validates that exact
// structural framing under caller-owned limits and retains
// both components as borrowed data for later handshake
// policy.

import 'dart:typed_data';

import 'package:coding_adventures_tls13_extension_block/tls13_extension_block.dart';

/// Largest request context representable by TLS's one-byte
/// vector length.
const int maxCertificateRequestContextLength = 0xff;

/// Caller-owned resource limits for one `CertificateRequest` body.
final class CertificateRequestLimits {
  const CertificateRequestLimits._(
    this._maxContextLength,
    this._extensionLimits,
  );

  /// Validate a context-byte ceiling and retain reviewed
  /// extension limits. Negative ceilings are unrepresentable
  /// as the reference `usize` input, so they join the invalid
  /// channel.
  factory CertificateRequestLimits(
    int maxContextLength,
    ExtensionBlockLimits extensionLimits,
  ) {
    if (maxContextLength < 0 ||
        maxContextLength > maxCertificateRequestContextLength) {
      throw const CertificateRequestError(InvalidLimits());
    }
    return CertificateRequestLimits._(maxContextLength, extensionLimits);
  }

  final int _maxContextLength;
  final ExtensionBlockLimits _extensionLimits;

  /// Return the maximum accepted request-context length.
  int get maxContextLength => _maxContextLength;

  /// Return the limits delegated to generic extension-block decoding.
  ExtensionBlockLimits get extensionLimits => _extensionLimits;

  @override
  bool operator ==(Object other) =>
      other is CertificateRequestLimits &&
      other._maxContextLength == _maxContextLength &&
      other._extensionLimits == _extensionLimits;

  @override
  int get hashCode => Object.hash(_maxContextLength, _extensionLimits);

  @override
  String toString() =>
      'CertificateRequestLimits { max_context_length: $_maxContextLength, '
      'extension_limits: $_extensionLimits }';
}

/// Stable payload-free failure categories for request-body decoding.
sealed class CertificateRequestErrorKind {
  const CertificateRequestErrorKind();

  /// The reference `{:?}` spelling, embedded in the error rendering.
  String get _debug;
}

/// A caller-owned context limit exceeded the one-byte wire width.
final class InvalidLimits extends CertificateRequestErrorKind {
  const InvalidLimits();

  @override
  String get _debug => 'InvalidLimits';

  @override
  bool operator ==(Object other) => other is InvalidLimits;

  @override
  int get hashCode => 0;
}

/// The one-byte request-context length was absent.
final class MissingContextLength extends CertificateRequestErrorKind {
  const MissingContextLength();

  @override
  String get _debug => 'MissingContextLength';

  @override
  bool operator ==(Object other) => other is MissingContextLength;

  @override
  int get hashCode => 1;
}

/// The declared request context exceeded the caller-owned byte ceiling.
final class ContextTooLong extends CertificateRequestErrorKind {
  const ContextTooLong();

  @override
  String get _debug => 'ContextTooLong';

  @override
  bool operator ==(Object other) => other is ContextTooLong;

  @override
  int get hashCode => 2;
}

/// The declared request context was not present in full.
final class TruncatedContext extends CertificateRequestErrorKind {
  const TruncatedContext();

  @override
  String get _debug => 'TruncatedContext';

  @override
  bool operator ==(Object other) => other is TruncatedContext;

  @override
  int get hashCode => 3;
}

/// The structurally required extension vector contained no entries.
final class EmptyExtensions extends CertificateRequestErrorKind {
  const EmptyExtensions();

  @override
  String get _debug => 'EmptyExtensions';

  @override
  bool operator ==(Object other) => other is EmptyExtensions;

  @override
  int get hashCode => 4;
}

/// The exact remaining bytes failed generic extension-block decoding.
final class Extensions extends CertificateRequestErrorKind {
  const Extensions(this.error);

  /// The wrapped extension-block failure (never rendered).
  final ExtensionBlockError error;

  @override
  String get _debug => 'Extensions(${_blockDebug(error)})';

  @override
  bool operator ==(Object other) => other is Extensions && other.error == error;

  @override
  int get hashCode => error.hashCode;
}

// The dependency `{:?}` spellings, transcribed exhaustively.
String _blockDebug(ExtensionBlockError error) => switch (error) {
      ExtensionBlockError.invalidLimits => 'InvalidLimits',
      ExtensionBlockError.missingBlockLength => 'MissingBlockLength',
      ExtensionBlockError.blockLengthMismatch => 'BlockLengthMismatch',
      ExtensionBlockError.blockTooLong => 'BlockTooLong',
      ExtensionBlockError.truncatedExtensionHeader =>
        'TruncatedExtensionHeader',
      ExtensionBlockError.truncatedExtensionData => 'TruncatedExtensionData',
      ExtensionBlockError.tooManyExtensions => 'TooManyExtensions',
      ExtensionBlockError.duplicateExtension => 'DuplicateExtension',
    };

/// One payload-free `CertificateRequest` decoding failure.
///
/// The rendering carries the reference `Display` text (Dart
/// has a single rendering channel).
final class CertificateRequestError implements Exception {
  const CertificateRequestError(this.kind);

  /// The stable failure category without peer-supplied values.
  final CertificateRequestErrorKind kind;

  @override
  bool operator ==(Object other) =>
      other is CertificateRequestError && other.kind == kind;

  @override
  int get hashCode => kind.hashCode;

  @override
  String toString() => 'TLS 1.3 CertificateRequest error ${kind._debug}';
}

/// One structurally decoded TLS 1.3 `CertificateRequest` body.
///
/// Borrows alias the decoded input (the reference `&[u8]`
/// borrows); callers must not mutate borrowed bytes. There is
/// deliberately no value equality: the reference struct
/// carries none.
final class CertificateRequest {
  const CertificateRequest._(
      this._encodedBody, this._context, this._extensions);

  final Uint8List _encodedBody;
  final Uint8List _context;
  final ExtensionBlock _extensions;

  /// Borrow the complete exact body supplied to the decoder.
  Uint8List get encodedBody => _encodedBody;

  /// Borrow the complete opaque certificate-request context.
  Uint8List get context => _context;

  /// Borrow the ordered, duplicate-free generic extension block.
  ExtensionBlock get extensions => _extensions;

  @override
  String toString() =>
      'CertificateRequest { body_length: ${_encodedBody.length}, '
      'context_length: ${_context.length}, context: "[OPAQUE]", '
      'extensions: $_extensions }';
}

/// Decode one exact TLS 1.3 `CertificateRequest` body.
///
/// The first byte declares the opaque request-context length.
/// The decoder checks that value against the caller ceiling
/// before borrowing the context, then delegates every
/// remaining byte to [decodeExtensionBlock]. Context semantics
/// and extension-specific rules remain the caller's
/// responsibility.
CertificateRequest decodeCertificateRequest(
  Uint8List input,
  CertificateRequestLimits limits,
) {
  if (input.isEmpty) {
    throw const CertificateRequestError(MissingContextLength());
  }
  final contextLength = input[0];
  if (contextLength > limits.maxContextLength) {
    throw const CertificateRequestError(ContextTooLong());
  }

  final contextEnd = 1 + contextLength;
  if (input.length < contextEnd) {
    throw const CertificateRequestError(TruncatedContext());
  }

  final context = Uint8List.view(
    input.buffer,
    input.offsetInBytes + 1,
    contextLength,
  );
  final ExtensionBlock extensions;
  try {
    extensions = decodeExtensionBlock(
      Uint8List.view(
        input.buffer,
        input.offsetInBytes + contextEnd,
        input.length - contextEnd,
      ),
      limits.extensionLimits,
    );
  } on ExtensionBlockError catch (error) {
    throw CertificateRequestError(Extensions(error));
  }
  if (extensions.isEmpty) {
    throw const CertificateRequestError(EmptyExtensions());
  }

  return CertificateRequest._(input, context, extensions);
}
