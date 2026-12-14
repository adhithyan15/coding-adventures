/// Base64 encoding and decoding, per RFC 4648.
///
/// A Dart port of the `base64` Rust crate. Three bytes and four base64
/// characters hold the same 24 bits, so the encoder walks the input three
/// bytes at a time, glues them into one 24-bit number, and cuts that into
/// four 6-bit pieces; the tail (1 or 2 leftover bytes) emits only the
/// symbols it has bits for, plus `=` padding on padded alphabets.
///
/// Porting notes:
///
/// - Rust's `Result` becomes throwing: [decode] throws [DecodeError].
/// - `Alphabet` tables are built once per instance: Dart has no `const fn`
///   loops, so the four variants are top-level finals (not consts), each
///   paying one 256-byte table build on first use.
/// - `&[u8]` becomes [Uint8List] (snapshots on the way out) and `&mut
///   String` becomes [StringBuffer] ([encodeInto] appends to a
///   caller-owned buffer, mirroring the reference's JSON-writer form).
/// - Decode works over the input's UTF-8 bytes (via `dart:convert`, which
///   is pure Dart), so offsets and reported bytes match the reference
///   exactly, including for non-ASCII input. Lone surrogates, which Rust
///   `&str` cannot hold, encode as U+FFFD and fail closed with a typed
///   [InvalidByte]; the port never throws an untyped error for them.
/// - `const fn` length helpers become plain top-level functions
///   ([encodedLen], [decodedLenEstimate]): same formulas, no compile-time
///   evaluation.
/// - `Display` mirrors are byte-exact ([DecodeError.toString]); [String]
///   values keep the reference `Debug` struct spellings via `debugName`.
library;

import 'dart:convert';
import 'dart:typed_data';

/// One base64 variant: which 64 symbols, and whether output is padded.
///
/// The decode table is built alongside the encode table rather than
/// searched at decode time. The constructor is not `const` (Dart forbids
/// computed tables in `const` constructors), so the four variants below
/// are top-level finals: each pays one 256-byte table build on first use.
final class Alphabet {
  Alphabet._(this._symbols, this.padded) : values = _buildValues(_symbols);

  /// The 64 symbols as ASCII code units.
  final String _symbols;

  /// Whether this variant writes `=` padding.
  final bool padded;

  /// Whether this variant writes `=` padding.
  bool get isPadded => padded;

  /// `values[b]` is the 6-bit value of byte `b`, or 255 ([invalidValue]).
  final Uint8List values;

  static Uint8List _buildValues(String symbols) {
    final values = Uint8List(256);
    values.fillRange(0, 256, invalidValue);
    for (var index = 0; index < 64; index++) {
      values[symbols.codeUnitAt(index)] = index;
    }
    return values;
  }

  /// The symbol for a 6-bit value.
  String symbol(int value) => String.fromCharCode(_symbols.codeUnitAt(value));
}

/// Marks a byte that is not in this alphabet. 255 cannot collide with a
/// real value, since those are 0..=63.
const invalidValue = 255;

const _standardSymbols =
    'ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/';
const _urlSafeSymbols =
    'ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_';

/// RFC 4648 §4 — the classic alphabet, padded.
final standard = Alphabet._(_standardSymbols, true);

/// RFC 4648 §4 alphabet with §3.2 padding omitted.
final standardNoPad = Alphabet._(_standardSymbols, false);

/// RFC 4648 §5 — `-` and `_` in place of `+` and `/`, padded.
final urlSafe = Alphabet._(_urlSafeSymbols, true);

/// RFC 4648 §5 alphabet with padding omitted; the usual choice for URLs.
final urlSafeNoPad = Alphabet._(_urlSafeSymbols, false);

/// Why an input could not be decoded, and where. Also the exception type
/// thrown by [decode].
sealed class DecodeError implements Exception {
  const DecodeError();

  /// The reference `Debug` spelling.
  String get debugName;
}

/// A byte that is not in this alphabet, at this offset.
final class InvalidByte extends DecodeError {
  const InvalidByte({required this.offset, required this.byte});

  /// Byte offset of the offending symbol.
  final int offset;

  /// The offending byte.
  final int byte;

  @override
  String toString() =>
      'byte 0x${byte.toRadixString(16).padLeft(2, '0')} at offset $offset is not in this base64 alphabet';

  @override
  String get debugName => 'InvalidByte { offset: $offset, byte: $byte }';

  @override
  bool operator ==(Object other) =>
      other is InvalidByte && other.offset == offset && other.byte == byte;

  @override
  int get hashCode => Object.hash(offset, byte);
}

/// A length that no encoder can produce. Length % 4 == 1 is impossible:
/// one leftover symbol carries 6 bits, and no byte count needs exactly 6.
final class InvalidLength extends DecodeError {
  const InvalidLength({required this.length});

  /// The full input length in bytes.
  final int length;

  @override
  String toString() =>
      'length $length is not a valid base64 length (length % 4 == 1)';

  @override
  String get debugName => 'InvalidLength { length: $length }';

  @override
  bool operator ==(Object other) =>
      other is InvalidLength && other.length == length;

  @override
  int get hashCode => length.hashCode;
}

/// Padding where the alphabet declares none, or the wrong amount of it.
final class InvalidPadding extends DecodeError {
  const InvalidPadding({required this.offset});

  /// Byte offset where the body ends.
  final int offset;

  @override
  String toString() => 'invalid padding at offset $offset';

  @override
  String get debugName => 'InvalidPadding { offset: $offset }';

  @override
  bool operator ==(Object other) =>
      other is InvalidPadding && other.offset == offset;

  @override
  int get hashCode => offset.hashCode;
}

/// The final symbol carries bits that the decoded output discards, and
/// they are not zero.
///
/// `"ZG=="` is the example: `d` needs 8 bits, the two symbols carry 12,
/// and the spare 4 must be zero. When they are not, the string did not
/// come from encoding those bytes — and accepting it would let two
/// different strings decode to the same value, so anything computed over
/// the decoded bytes stops being a function of the input.
final class NonCanonical extends DecodeError {
  const NonCanonical({required this.offset});

  /// Byte offset of the symbol with nonzero discarded bits.
  final int offset;

  @override
  String toString() =>
      'the symbol at offset $offset sets bits that decoding discards';

  @override
  String get debugName => 'NonCanonical { offset: $offset }';

  @override
  bool operator ==(Object other) =>
      other is NonCanonical && other.offset == offset;

  @override
  int get hashCode => offset.hashCode;
}

/// Exactly how many characters [encode] will produce.
int encodedLen(int inputLen, Alphabet alphabet) {
  final wholeGroups = inputLen ~/ 3;
  final remainder = inputLen % 3;
  if (remainder == 0) {
    return wholeGroups * 4;
  } else if (alphabet.padded) {
    return (wholeGroups + 1) * 4;
  } else {
    // 1 leftover byte -> 2 symbols, 2 leftover bytes -> 3.
    return wholeGroups * 4 + remainder + 1;
  }
}

/// An upper bound on the bytes [decode] will produce.
int decodedLenEstimate(int inputLen) => inputLen ~/ 4 * 3 + 3;

/// Encode [input], returning a new [String].
String encode(Uint8List input, Alphabet alphabet) {
  final out = StringBuffer();
  encodeInto(input, alphabet, out);
  return out.toString();
}

/// Encode [input], appending to a buffer the caller already owns.
///
/// This is the form the JSON writer uses. Returning a fresh [String] per
/// media asset would allocate and copy every payload a second time, which
/// is the class of amplification this crate was added to remove.
void encodeInto(Uint8List input, Alphabet alphabet, StringBuffer out) {
  final groupCount = input.length ~/ 3;
  for (var group = 0; group < groupCount; group++) {
    // Three bytes glued into one 24-bit number, then cut into four 6-bit
    // pieces, high bits first.
    final chunk = (input[group * 3] << 16) |
        (input[group * 3 + 1] << 8) |
        input[group * 3 + 2];
    out.write(alphabet.symbol((chunk >> 18) & 0x3F));
    out.write(alphabet.symbol((chunk >> 12) & 0x3F));
    out.write(alphabet.symbol((chunk >> 6) & 0x3F));
    out.write(alphabet.symbol(chunk & 0x3F));
  }

  // The tail: 1 or 2 bytes, which do not fill four symbols. Each leftover
  // byte contributes 8 bits, and each symbol consumes 6, so the last symbol
  // is padded with zero bits on the right.
  final tailStart = groupCount * 3;
  switch (input.length - tailStart) {
    case 0:
      break;
    case 1:
      final chunk = input[tailStart] << 16;
      out.write(alphabet.symbol((chunk >> 18) & 0x3F));
      out.write(alphabet.symbol((chunk >> 12) & 0x3F));
      if (alphabet.padded) {
        out.write('==');
      }
    // Only 1 and 2 are reachable: the tail holds fewer than 3.
    default:
      final chunk = (input[tailStart] << 16) | (input[tailStart + 1] << 8);
      out.write(alphabet.symbol((chunk >> 18) & 0x3F));
      out.write(alphabet.symbol((chunk >> 12) & 0x3F));
      out.write(alphabet.symbol((chunk >> 6) & 0x3F));
      if (alphabet.padded) {
        out.write('=');
      }
  }
}

/// Decode [input], rejecting anything an encoder could not have produced.
///
/// Strict by choice — see [DecodeError] and the spec. A decoder that
/// repairs its input produces bytes nobody encoded.
Uint8List decode(String input, Alphabet alphabet) {
  // Malformed sequences become U+FFFD (fail-closed InvalidByte below),
  // like any caller-supplied string.
  final bytes = const Utf8Codec(allowMalformed: true).encode(input);

  // Padding is stripped first so the body below is uniform, and the amount
  // is checked against the alphabet rather than tolerated.
  var bodyLen = bytes.length;
  var padCount = 0;
  while (bodyLen > 0 && bytes[bodyLen - 1] == 0x3D) {
    bodyLen -= 1;
    padCount += 1;
    if (padCount > 2) {
      throw InvalidPadding(offset: bodyLen);
    }
  }
  if (padCount > 0) {
    if (!alphabet.padded) {
      throw InvalidPadding(offset: bodyLen);
    }
    // A padded encoding is always a whole number of 4-symbol groups.
    if ((bodyLen + padCount) % 4 != 0) {
      throw InvalidPadding(offset: bodyLen);
    }
    // And the padding must be exactly what the body's length calls for:
    // 2 leftover symbols need 2 pads, 3 need 1.
    //
    // PROOF (both arms below are unreachable): padCount is 1 or 2 here
    // (3+ threw above) and bodyLen + padCount is a multiple of 4 (just
    // checked), so bodyLen % 4 is 3 when padCount is 1 and 2 when
    // padCount is 2 — the `_` arm never matches, and `expected` always
    // equals padCount. Kept to mirror the reference rung-for-rung.
    final expected = switch (bodyLen % 4) {
      2 => 2,
      3 => 1,
      // coverage:ignore-line
      _ => throw InvalidPadding(offset: bodyLen),
    };
    if (padCount != expected) {
      // coverage:ignore-line
      throw InvalidPadding(offset: bodyLen);
    }
  } else if (alphabet.padded && bodyLen % 4 != 0) {
    // A padded alphabet with no padding and a ragged length is a truncated
    // encoding, not a valid unpadded one.
    throw InvalidPadding(offset: bodyLen);
  }

  if (bodyLen % 4 == 1) {
    throw InvalidLength(length: bytes.length);
  }

  final out = BytesBuilder(copy: false);

  var index = 0;
  // Whole groups of four symbols become three bytes.
  while (index + 4 <= bodyLen) {
    final a = _symbolValue(alphabet, bytes, index);
    final b = _symbolValue(alphabet, bytes, index + 1);
    final c = _symbolValue(alphabet, bytes, index + 2);
    final d = _symbolValue(alphabet, bytes, index + 3);
    final group = (a << 18) | (b << 12) | (c << 6) | d;
    out.addByte((group >> 16) & 0xFF);
    out.addByte((group >> 8) & 0xFF);
    out.addByte(group & 0xFF);
    index += 4;
  }

  // The tail: 2 or 3 symbols (1 was rejected above, 0 means we are done).
  switch (bodyLen - index) {
    case 0:
      break;
    case 2:
      final a = _symbolValue(alphabet, bytes, index);
      final b = _symbolValue(alphabet, bytes, index + 1);
      // 12 bits carried, 8 used. The low 4 of `b` are discarded and so
      // must be zero, or this string did not encode this byte.
      if (b & 0x0F != 0) {
        throw NonCanonical(offset: index + 1);
      }
      out.addByte(((a << 2) | (b >> 4)) & 0xFF);
    default:
      final a = _symbolValue(alphabet, bytes, index);
      final b = _symbolValue(alphabet, bytes, index + 1);
      final c = _symbolValue(alphabet, bytes, index + 2);
      // 18 bits carried, 16 used; the low 2 of `c` are discarded.
      if (c & 0x03 != 0) {
        throw NonCanonical(offset: index + 2);
      }
      out.addByte(((a << 2) | (b >> 4)) & 0xFF);
      out.addByte((((b & 0x0F) << 4) | (c >> 2)) & 0xFF);
  }

  return out.toBytes();
}

/// The 6-bit value of one symbol, or an error naming where it went wrong.
int _symbolValue(Alphabet alphabet, List<int> body, int offset) {
  final byte = body[offset];
  final value = alphabet.values[byte];
  if (value == invalidValue) {
    throw InvalidByte(offset: offset, byte: byte);
  }
  return value;
}
