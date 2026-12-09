// SPDX-License-Identifier: Apache-2.0
//
// Bounded, allocation-free TLS 1.3 `HKDF-Expand-Label` and
// `Derive-Secret` composition.
//
// RFC 8446 section 7.1 domain-separates every TLS 1.3 HKDF
// expansion by serializing a public output length, the fixed
// `"tls13 "` namespace plus a caller label, and a public
// context. This library owns that serialization and composes
// it with the fixed-memory HKDF boundary.

import 'dart:typed_data';

import 'package:coding_adventures_hkdf/hkdf.dart';

/// The namespace prepended to every caller label by RFC 8446
/// section 7.1.
final Uint8List tls13LabelPrefix = Uint8List.fromList('tls13 '.codeUnits);

/// The shortest caller label that can produce the RFC-required
/// seven-byte prefixed label.
const int minLabelLength = 1;

/// The longest caller label after reserving six of the
/// one-byte length's 255 values for [tls13LabelPrefix].
const int maxLabelLength = 0xff - 6;

/// The context is encoded behind a one-byte length.
const int maxContextLength = 0xff;

/// `uint16 length`, two one-byte vector lengths, and the
/// largest label and context payloads.
const int maxEncodedLength = 2 + 1 + 0xff + 1 + 0xff;

/// Stable, payload-free failures for TLS 1.3 HKDF label framing.
enum HkdfLabelError implements Exception {
  /// The RFC structure requires the prefixed label to contain
  /// at least seven bytes, so a caller label cannot be empty.
  emptyLabel,

  /// Prefix plus caller label would not fit behind the one-byte length.
  labelTooLong,

  /// Context would not fit behind the one-byte length.
  contextTooLong,

  /// Caller-owned output cannot hold the complete encoding.
  outputTooSmall;

  /// The reference `Display` message.
  String get message => switch (this) {
        HkdfLabelError.emptyLabel => 'TLS 1.3 HKDF label is empty',
        HkdfLabelError.labelTooLong => 'TLS 1.3 HKDF label exceeds its bound',
        HkdfLabelError.contextTooLong =>
          'TLS 1.3 HKDF context exceeds its bound',
        HkdfLabelError.outputTooSmall =>
          'TLS 1.3 HKDF label output is too small',
      };

  @override
  String toString() => message;
}

/// Stable failures for fixed-memory TLS 1.3 `HKDF-Expand-Label`.
///
/// The rendering carries the reference `Display` text (Dart
/// has a single rendering channel).
sealed class HkdfExpandLabelError implements Exception {
  const HkdfExpandLabelError();
}

/// Caller output cannot be represented by the RFC's two-byte length.
final class OutputLengthTooLarge extends HkdfExpandLabelError {
  const OutputLengthTooLarge();

  @override
  bool operator ==(Object other) => other is OutputLengthTooLarge;

  @override
  int get hashCode => 0;

  @override
  String toString() => 'TLS 1.3 HKDF output exceeds its framing bound';
}

/// Public label or context framing failed.
final class FramingError extends HkdfExpandLabelError {
  const FramingError(this.error);

  /// The wrapped framing failure.
  final HkdfLabelError error;

  @override
  bool operator ==(Object other) =>
      other is FramingError && other.error == error;

  @override
  int get hashCode => error.hashCode;

  @override
  String toString() => 'TLS 1.3 HKDF framing failed: $error';
}

/// Repository-owned fixed-memory HKDF expansion failed.
final class ExpandError extends HkdfExpandLabelError {
  const ExpandError(this.error);

  /// The wrapped HKDF failure.
  final HkdfError error;

  @override
  bool operator ==(Object other) =>
      other is ExpandError && other.error == error;

  @override
  int get hashCode => error.hashCode;

  @override
  String toString() => 'TLS 1.3 HKDF expansion failed: $error';
}

/// Stable failures for one fixed-memory TLS 1.3
/// `Derive-Secret` operation.
///
/// The rendering carries the reference `Display` text (Dart
/// has a single rendering channel).
sealed class DeriveSecretError implements Exception {
  const DeriveSecretError();
}

/// The supplied transcript hash is not exactly Hash.length bytes.
final class TranscriptHashLengthMismatch extends DeriveSecretError {
  const TranscriptHashLengthMismatch({
    required this.expected,
    required this.actual,
  });

  /// The selected hash length.
  final int expected;

  /// The observed length.
  final int actual;

  @override
  bool operator ==(Object other) =>
      other is TranscriptHashLengthMismatch &&
      other.expected == expected &&
      other.actual == actual;

  @override
  int get hashCode => Object.hash(expected, actual);

  @override
  String toString() => 'TLS 1.3 transcript hash length $actual does not match '
      'selected hash length $expected';
}

/// Caller-owned secret output is not exactly Hash.length bytes.
final class OutputLengthMismatch extends DeriveSecretError {
  const OutputLengthMismatch({required this.expected, required this.actual});

  /// The selected hash length.
  final int expected;

  /// The observed length.
  final int actual;

  @override
  bool operator ==(Object other) =>
      other is OutputLengthMismatch &&
      other.expected == expected &&
      other.actual == actual;

  @override
  int get hashCode => Object.hash(expected, actual);

  @override
  String toString() => 'TLS 1.3 derived secret length $actual does not match '
      'selected hash length $expected';
}

/// The underlying fixed-memory `HKDF-Expand-Label` operation failed.
final class DeriveExpandError extends DeriveSecretError {
  const DeriveExpandError(this.error);

  /// The wrapped expansion failure.
  final HkdfExpandLabelError error;

  @override
  bool operator ==(Object other) =>
      other is DeriveExpandError && other.error == error;

  @override
  int get hashCode => error.hashCode;

  @override
  String toString() => 'TLS 1.3 secret derivation failed: $error';
}

/// Validated public inputs for one RFC 8446 `HkdfLabel` encoding.
///
/// Private fields make the length bounds an invariant rather
/// than a convention. The borrowed label and context are
/// public protocol metadata, never secret key material.
///
/// There is deliberately no rendering mirror: the reference
/// `Debug` spells out both borrowed slices, which run to 249
/// and 255 bytes at the bounds and are pinned nowhere.
final class HkdfLabel {
  const HkdfLabel._(this._outputLength, this._label, this._context);

  /// Validate the complete set of public framing inputs. Output
  /// lengths outside `0..65535` are unrepresentable as the
  /// reference `u16`.
  factory HkdfLabel(int outputLength, Uint8List label, Uint8List context) {
    if (outputLength < 0 || outputLength > 0xffff) {
      throw ArgumentError.value(
        outputLength,
        'outputLength',
        'must fit in 16 bits',
      );
    }
    if (label.length < minLabelLength) {
      throw HkdfLabelError.emptyLabel;
    }
    if (label.length > maxLabelLength) {
      throw HkdfLabelError.labelTooLong;
    }
    if (context.length > maxContextLength) {
      throw HkdfLabelError.contextTooLong;
    }
    return HkdfLabel._(outputLength, label, context);
  }

  final int _outputLength;
  final Uint8List _label;
  final Uint8List _context;

  /// Return the public output length encoded in the first two bytes.
  int get outputLength => _outputLength;

  /// Return the caller label without the fixed TLS namespace prefix.
  Uint8List get label => _label;

  /// Return the public context bytes.
  Uint8List get context => _context;

  /// Return the exact caller-owned storage required by [encode].
  int get encodedLength =>
      2 + 1 + tls13LabelPrefix.length + _label.length + 1 + _context.length;

  /// Encode the RFC 8446 structure into caller-owned storage.
  ///
  /// Capacity is checked before the first write. On failure the
  /// complete output slice is unchanged. On success only the
  /// returned prefix is modified; any excess caller capacity is
  /// left untouched.
  Uint8List encode(Uint8List output) {
    final encodedLength = this.encodedLength;
    if (output.length < encodedLength) {
      throw HkdfLabelError.outputTooSmall;
    }
    _encodeInto(output);
    return Uint8List.view(
      output.buffer,
      output.offsetInBytes,
      encodedLength,
    );
  }

  // The capacity-free core shared with [hkdfExpandLabelFixed],
  // whose maximum-size buffer cannot fail the check above.
  void _encodeInto(Uint8List output) {
    final prefixedLabelLength = tls13LabelPrefix.length + _label.length;
    var cursor = 0;

    output[cursor] = (_outputLength >> 8) & 0xff;
    output[cursor + 1] = _outputLength & 0xff;
    cursor += 2;

    output[cursor] = prefixedLabelLength;
    cursor += 1;
    output.setRange(
      cursor,
      cursor + tls13LabelPrefix.length,
      tls13LabelPrefix,
    );
    cursor += tls13LabelPrefix.length;
    output.setRange(cursor, cursor + _label.length, _label);
    cursor += _label.length;

    output[cursor] = _context.length;
    cursor += 1;
    output.setRange(cursor, cursor + _context.length, _context);
  }

  @override
  bool operator ==(Object other) =>
      other is HkdfLabel &&
      other._outputLength == _outputLength &&
      _bytesEqual(other._label, _label) &&
      _bytesEqual(other._context, _context);

  @override
  int get hashCode => Object.hash(
        _outputLength,
        Object.hashAll(_label),
        Object.hashAll(_context),
      );
}

bool _bytesEqual(Uint8List a, Uint8List b) {
  if (a.length != b.length) {
    return false;
  }
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) {
      return false;
    }
  }
  return true;
}

/// Derive caller-owned output with TLS 1.3 `HKDF-Expand-Label`.
///
/// The public RFC 8446 `HkdfLabel` information is encoded into
/// one fixed-size buffer, then passed to [hkdfExpandFixed].
/// The algorithm is carried by `prk`, so framing cannot choose
/// a hash that disagrees with Extract.
///
/// Public length, label, and context failures occur before
/// `output` changes. The fixed-memory HKDF boundary preserves
/// that property for its public failures and wipes caller
/// output if an unexpected PRF failure occurs. Successful
/// output remains caller-owned.
void hkdfExpandLabelFixed(
  HkdfPrk prk,
  Uint8List label,
  Uint8List context,
  Uint8List output,
) {
  if (output.length > 0xffff) {
    throw const OutputLengthTooLarge();
  }
  final HkdfLabel framed;
  try {
    framed = HkdfLabel(output.length, label, context);
  } on HkdfLabelError catch (error) {
    throw FramingError(error);
  }
  final infoStorage = Uint8List(maxEncodedLength);
  framed._encodeInto(infoStorage);
  final info = Uint8List.view(
    infoStorage.buffer,
    infoStorage.offsetInBytes,
    framed.encodedLength,
  );

  try {
    hkdfExpandFixed(prk, info, output);
  } on HkdfError catch (error) {
    throw ExpandError(error);
  }
}

/// Derive one Hash.length TLS 1.3 secret from an
/// already-computed transcript hash.
///
/// ```text
/// Derive-Secret(Secret, Label, Messages) =
///     HKDF-Expand-Label(Secret, Label, Transcript-Hash(Messages), Hash.length)
/// ```
///
/// This boundary deliberately accepts `transcriptHash`, not
/// `Messages`. It does not own transcript sequencing or
/// hashing. The algorithm carried by the wipe-on-drop `prk`
/// determines the sole accepted transcript-hash and output
/// lengths: 32 bytes for SHA-256 or 48 bytes for SHA-384.
/// Those public lengths are checked before caller output
/// changes, then the operation delegates to
/// [hkdfExpandLabelFixed].
void deriveSecretFromTranscriptHashFixed(
  HkdfPrk prk,
  Uint8List label,
  Uint8List transcriptHash,
  Uint8List output,
) {
  final expected = prk.algorithm.hashLen;
  if (transcriptHash.length != expected) {
    throw TranscriptHashLengthMismatch(
      expected: expected,
      actual: transcriptHash.length,
    );
  }
  if (output.length != expected) {
    throw OutputLengthMismatch(
      expected: expected,
      actual: output.length,
    );
  }

  try {
    hkdfExpandLabelFixed(prk, label, transcriptHash, output);
  } on HkdfExpandLabelError catch (error) {
    throw DeriveExpandError(error);
  }
}
