// SPDX-License-Identifier: Apache-2.0
//
// Bounded RFC 5280 DirectoryString values: the five
// alternatives with validated Unicode scalar iteration for
// four of them. TeletexString stays opaque because this layer
// owns no T.61 mapping.

import 'dart:convert';
import 'dart:typed_data';

import 'package:coding_adventures_der_asn1/der_asn1.dart';
import 'package:coding_adventures_der_tlv/der_tlv.dart' show TagClass;

const int _utf8StringTag = 12;
const int _printableStringTag = 19;
const int _teletexStringTag = 20;
const int _universalStringTag = 28;
const int _bmpStringTag = 30;

/// The wire encoding selected by one RFC 5280 DirectoryString value.
enum X509DirectoryStringEncoding {
  utf8,
  printable,
  teletex,
  universal,
  bmp,
}

/// Stable decoding failure categories. No category retains source bytes.
sealed class X509DirectoryStringErrorKind {
  const X509DirectoryStringErrorKind();

  /// The Rust `{:?}` spelling, for the byte-exact
  /// [X509DirectoryStringError] rendering.
  String get _debug;
}

final class DirectoryUnexpectedTag extends X509DirectoryStringErrorKind {
  const DirectoryUnexpectedTag();

  @override
  String get _debug => 'UnexpectedTag';

  @override
  bool operator ==(Object other) => other is DirectoryUnexpectedTag;

  @override
  int get hashCode => 0;
}

final class DirectoryEmptyValue extends X509DirectoryStringErrorKind {
  const DirectoryEmptyValue();

  @override
  String get _debug => 'EmptyValue';

  @override
  bool operator ==(Object other) => other is DirectoryEmptyValue;

  @override
  int get hashCode => 1;
}

final class DirectoryInvalidUtf8 extends X509DirectoryStringErrorKind {
  const DirectoryInvalidUtf8();

  @override
  String get _debug => 'InvalidUtf8';

  @override
  bool operator ==(Object other) => other is DirectoryInvalidUtf8;

  @override
  int get hashCode => 2;
}

final class DirectoryInvalidPrintableCharacter
    extends X509DirectoryStringErrorKind {
  const DirectoryInvalidPrintableCharacter();

  @override
  String get _debug => 'InvalidPrintableCharacter';

  @override
  bool operator ==(Object other) => other is DirectoryInvalidPrintableCharacter;

  @override
  int get hashCode => 3;
}

final class DirectoryInvalidUniversalLength
    extends X509DirectoryStringErrorKind {
  const DirectoryInvalidUniversalLength();

  @override
  String get _debug => 'InvalidUniversalLength';

  @override
  bool operator ==(Object other) => other is DirectoryInvalidUniversalLength;

  @override
  int get hashCode => 4;
}

final class DirectoryInvalidUniversalScalar
    extends X509DirectoryStringErrorKind {
  const DirectoryInvalidUniversalScalar();

  @override
  String get _debug => 'InvalidUniversalScalar';

  @override
  bool operator ==(Object other) => other is DirectoryInvalidUniversalScalar;

  @override
  int get hashCode => 5;
}

final class DirectoryInvalidBmpLength extends X509DirectoryStringErrorKind {
  const DirectoryInvalidBmpLength();

  @override
  String get _debug => 'InvalidBmpLength';

  @override
  bool operator ==(Object other) => other is DirectoryInvalidBmpLength;

  @override
  int get hashCode => 6;
}

final class DirectoryInvalidBmpScalar extends X509DirectoryStringErrorKind {
  const DirectoryInvalidBmpScalar();

  @override
  String get _debug => 'InvalidBmpScalar';

  @override
  bool operator ==(Object other) => other is DirectoryInvalidBmpScalar;

  @override
  int get hashCode => 7;
}

/// A redacted failure at a byte offset local to the encoded element.
final class X509DirectoryStringError implements Exception {
  const X509DirectoryStringError(this.kind, this.offset);

  final X509DirectoryStringErrorKind kind;
  final int offset;

  @override
  bool operator ==(Object other) =>
      other is X509DirectoryStringError &&
      other.kind == kind &&
      other.offset == offset;

  @override
  int get hashCode => Object.hash(kind, offset);

  /// The reference's `Display` rendering (Dart has a single
  /// rendering channel, so `Display` wins over `Debug` as the
  /// user-facing one; both carry exactly the kind and offset).
  @override
  String toString() =>
      'X.509 DirectoryString error ${kind._debug} at byte $offset';
}

/// Failures from exact Unicode-scalar comparison.
final class X509DirectoryStringComparisonError implements Exception {
  const X509DirectoryStringComparisonError();

  @override
  bool operator ==(Object other) => other is X509DirectoryStringComparisonError;

  @override
  int get hashCode => 0;

  @override
  String toString() => 'TeletexString has no configured character mapping';
}

/// One borrowed, validated RFC 5280 DirectoryString alternative.
///
/// The representation is deliberately private: callers cannot
/// bypass [decodeX509DirectoryString] and forge malformed
/// fixed-width contents.
final class X509DirectoryString {
  const X509DirectoryString._({
    required this.encoding,
    required this.contents,
    String? text,
  }) : _text = text;

  final X509DirectoryStringEncoding encoding;

  /// The exact content octets, excluding the DER tag and length.
  final Uint8List contents;

  /// The decoded string for the UTF-8 and Printable alternatives.
  final String? _text;

  /// Iterate validated Unicode scalar values when this encoding
  /// has an unambiguous mapping owned by this package.
  ///
  /// TeletexString returns `null`; callers must not infer a T.61
  /// mapping from its opaque bytes.
  Iterable<int>? unicodeScalars() => switch (encoding) {
        X509DirectoryStringEncoding.utf8 => _text!.runes,
        X509DirectoryStringEncoding.printable => contents,
        X509DirectoryStringEncoding.teletex => null,
        X509DirectoryStringEncoding.universal => _fixedScalars(contents, 4),
        X509DirectoryStringEncoding.bmp => _fixedScalars(contents, 2),
      };

  @override
  bool operator ==(Object other) =>
      other is X509DirectoryString &&
      other.encoding == encoding &&
      _bytesEqual(other.contents, contents);

  @override
  int get hashCode => Object.hash(encoding, Object.hashAll(contents));

  // No toString: the reference's derived value-`Debug` renders
  // strings with Rust's `{:?}` escaping, whose graphic-vs-escape
  // boundary needs Rust's Unicode tables. It is unpinned by the
  // reference suite, so behavior is verified through the
  // accessors instead; only the error rendering is mirrored,
  // byte-exactly.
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

Iterable<int> _fixedScalars(Uint8List contents, int width) sync* {
  for (var start = 0; start < contents.length; start += width) {
    var scalar = 0;
    for (var i = 0; i < width; i++) {
      scalar = scalar * 256 + contents[start + i];
    }
    yield scalar;
  }
}

/// Compare two decoded DirectoryString values by exact Unicode
/// scalar sequence, independent of their supported wire encodings.
///
/// This function refuses TeletexString. It performs no
/// StringPrep, case folding, normalization, whitespace handling,
/// or attribute-schema policy, and therefore is not complete
/// RFC 5280 distinguished-name equality.
bool compareX509DirectoryStringsByScalar(
  X509DirectoryString left,
  X509DirectoryString right,
) {
  final leftScalars = left.unicodeScalars();
  if (leftScalars == null) {
    throw const X509DirectoryStringComparisonError();
  }
  final rightScalars = right.unicodeScalars();
  if (rightScalars == null) {
    throw const X509DirectoryStringComparisonError();
  }
  final leftIterator = leftScalars.iterator;
  final rightIterator = rightScalars.iterator;
  while (true) {
    final leftHas = leftIterator.moveNext();
    final rightHas = rightIterator.moveNext();
    if (leftHas != rightHas) {
      return false;
    }
    if (!leftHas) {
      return true;
    }
    if (leftIterator.current != rightIterator.current) {
      return false;
    }
  }
}

/// Decode one already framed RFC 5280 DirectoryString value.
X509DirectoryString decodeX509DirectoryString(Asn1Element element) {
  final tag = element.tag;
  if (tag.tagClass != TagClass.universal || tag.constructed) {
    throw const X509DirectoryStringError(DirectoryUnexpectedTag(), 0);
  }

  final contents = element.value;
  final valueOffset = element.header.length;
  if (contents.isEmpty) {
    throw X509DirectoryStringError(const DirectoryEmptyValue(), valueOffset);
  }

  return switch (tag.number) {
    _utf8StringTag => _decodeUtf8(contents, valueOffset),
    _printableStringTag => _decodePrintable(contents, valueOffset),
    _teletexStringTag => X509DirectoryString._(
        encoding: X509DirectoryStringEncoding.teletex,
        contents: contents,
      ),
    _universalStringTag => _decodeUniversal(contents, valueOffset),
    _bmpStringTag => _decodeBmp(contents, valueOffset),
    _ => throw const X509DirectoryStringError(DirectoryUnexpectedTag(), 0),
  };
}

X509DirectoryString _decodeUtf8(Uint8List contents, int valueOffset) {
  final badIndex = _invalidUtf8Index(contents);
  if (badIndex != null) {
    throw X509DirectoryStringError(
        const DirectoryInvalidUtf8(), valueOffset + badIndex);
  }
  return X509DirectoryString._(
    encoding: X509DirectoryStringEncoding.utf8,
    contents: contents,
    text: _decodeValidatedUtf8(contents),
  );
}

/// The start index of the first invalid UTF-8 sequence, or null
/// when valid. This mirrors `str::from_utf8`'s `valid_up_to`,
/// which always reports the invalid sequence's start (probed
/// against the Rust standard library, including overlong,
/// surrogate, truncated, and stray-continuation shapes).
int? _invalidUtf8Index(Uint8List contents) {
  var i = 0;
  while (i < contents.length) {
    final byte = contents[i];
    if (byte <= 0x7f) {
      i++;
      continue;
    }
    if (byte <= 0xc1) {
      return i;
    }
    final int need;
    final int low;
    final int high;
    if (byte <= 0xdf) {
      need = 1;
      low = 0x80;
      high = 0xbf;
    } else if (byte == 0xe0) {
      need = 2;
      low = 0xa0;
      high = 0xbf;
    } else if (byte <= 0xec) {
      need = 2;
      low = 0x80;
      high = 0xbf;
    } else if (byte == 0xed) {
      need = 2;
      low = 0x80;
      high = 0x9f;
    } else if (byte <= 0xef) {
      need = 2;
      low = 0x80;
      high = 0xbf;
    } else if (byte == 0xf0) {
      need = 3;
      low = 0x90;
      high = 0xbf;
    } else if (byte <= 0xf3) {
      need = 3;
      low = 0x80;
      high = 0xbf;
    } else if (byte == 0xf4) {
      need = 3;
      low = 0x80;
      high = 0x8f;
    } else {
      return i;
    }
    if (i + need >= contents.length) {
      return i;
    }
    final second = contents[i + 1];
    if (second < low || second > high) {
      return i;
    }
    for (var k = 2; k <= need; k++) {
      final continuation = contents[i + k];
      if (continuation < 0x80 || continuation > 0xbf) {
        return i;
      }
    }
    i += 1 + need;
  }
  return null;
}

/// Decode validated UTF-8, preserving a leading BOM as U+FEFF.
///
/// `utf8.decode` strips one leading BOM (verified); Rust keeps
/// it as a scalar, so it is re-attached here.
String _decodeValidatedUtf8(Uint8List contents) {
  if (contents.length >= 3 &&
      contents[0] == 0xef &&
      contents[1] == 0xbb &&
      contents[2] == 0xbf) {
    return '\uFEFF${utf8.decode(Uint8List.sublistView(contents, 3))}';
  }
  return utf8.decode(contents);
}

X509DirectoryString _decodePrintable(Uint8List contents, int valueOffset) {
  for (var i = 0; i < contents.length; i++) {
    if (!_isPrintableStringCharacter(contents[i])) {
      throw X509DirectoryStringError(
          const DirectoryInvalidPrintableCharacter(), valueOffset + i);
    }
  }
  // Every permitted PrintableString octet is ASCII, so the
  // reference's second `from_utf8` is infallible and needs no
  // Dart counterpart.
  return X509DirectoryString._(
    encoding: X509DirectoryStringEncoding.printable,
    contents: contents,
    text: String.fromCharCodes(contents),
  );
}

bool _isPrintableStringCharacter(int byte) =>
    _isAsciiAlphanumeric(byte) ||
    byte == 0x20 ||
    byte == 0x27 ||
    byte == 0x28 ||
    byte == 0x29 ||
    byte == 0x2b ||
    byte == 0x2c ||
    byte == 0x2d ||
    byte == 0x2e ||
    byte == 0x2f ||
    byte == 0x3a ||
    byte == 0x3d ||
    byte == 0x3f;

bool _isAsciiAlphanumeric(int byte) =>
    (byte >= 0x30 && byte <= 0x39) ||
    (byte >= 0x41 && byte <= 0x5a) ||
    (byte >= 0x61 && byte <= 0x7a);

X509DirectoryString _decodeUniversal(Uint8List contents, int valueOffset) {
  if (contents.length % 4 != 0) {
    throw X509DirectoryStringError(
        const DirectoryInvalidUniversalLength(), valueOffset + contents.length);
  }
  for (var index = 0; index < contents.length ~/ 4; index++) {
    final scalar = (contents[index * 4] << 24) |
        (contents[index * 4 + 1] << 16) |
        (contents[index * 4 + 2] << 8) |
        contents[index * 4 + 3];
    if (!_isUnicodeScalar(scalar)) {
      throw X509DirectoryStringError(
          const DirectoryInvalidUniversalScalar(), valueOffset + index * 4);
    }
  }
  return X509DirectoryString._(
    encoding: X509DirectoryStringEncoding.universal,
    contents: contents,
  );
}

X509DirectoryString _decodeBmp(Uint8List contents, int valueOffset) {
  if (contents.length % 2 != 0) {
    throw X509DirectoryStringError(
        const DirectoryInvalidBmpLength(), valueOffset + contents.length);
  }
  for (var index = 0; index < contents.length ~/ 2; index++) {
    final scalar = (contents[index * 2] << 8) | contents[index * 2 + 1];
    if (!_isUnicodeScalar(scalar)) {
      throw X509DirectoryStringError(
          const DirectoryInvalidBmpScalar(), valueOffset + index * 2);
    }
  }
  return X509DirectoryString._(
    encoding: X509DirectoryStringEncoding.bmp,
    contents: contents,
  );
}

/// Whether the value is a Unicode scalar value: `char::from_u32`
/// accepts everything except surrogates and values above U+10FFFF.
bool _isUnicodeScalar(int scalar) =>
    scalar < 0xd800 || (scalar >= 0xe000 && scalar <= 0x10ffff);
