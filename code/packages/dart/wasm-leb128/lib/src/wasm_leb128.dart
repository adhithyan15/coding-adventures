import 'dart:typed_data';

class Leb128Exception implements Exception {
  const Leb128Exception(this.message, [this.offset = 0]);

  final String message;
  final int offset;

  @override
  String toString() => 'LEB128 error at offset $offset: $message';

  @override
  bool operator ==(Object other) =>
      other is Leb128Exception &&
      other.message == message &&
      other.offset == offset;

  @override
  int get hashCode => Object.hash(message, offset);
}

class DecodedInteger {
  const DecodedInteger(this.value, this.bytesRead);

  final int value;
  final int bytesRead;
}

DecodedInteger decodeUnsigned(List<int> data, {int offset = 0, int maxBytes = 10}) {
  var result = 0;
  var shift = 0;
  var index = offset;

  while (index < data.length) {
    final byte = data[index];
    result |= (byte & 0x7f) << shift;
    index += 1;

    if ((byte & 0x80) == 0) {
      return DecodedInteger(result, index - offset);
    }

    shift += 7;
    if (index - offset >= maxBytes) {
      throw Leb128Exception('Unsigned LEB128 exceeds $maxBytes bytes.');
    }
  }

  throw Leb128Exception('Unterminated unsigned LEB128 sequence.');
}

DecodedInteger decodeSigned(List<int> data, {int offset = 0, int maxBytes = 10, int bitWidth = 64}) {
  var result = 0;
  var shift = 0;
  var index = offset;
  var byte = 0;

  while (index < data.length) {
    byte = data[index];
    result |= (byte & 0x7f) << shift;
    shift += 7;
    index += 1;

    if ((byte & 0x80) == 0) {
      if (shift < bitWidth && (byte & 0x40) != 0) {
        result |= (-1) << shift;
      }
      return DecodedInteger(result, index - offset);
    }

    if (index - offset >= maxBytes) {
      throw Leb128Exception('Signed LEB128 exceeds $maxBytes bytes.');
    }
  }

  throw Leb128Exception('Unterminated signed LEB128 sequence.');
}

/// Decode an unsigned LEB128 integer bounded to [bitWidth] significant
/// bits. Non-minimal (but in-budget) encodings are accepted; overlong
/// ones fail with "integer representation too long" and values that do
/// not fit fail with "integer too large".
///
/// Platform note: Dart `int` is 64-bit *signed*, so a 64-bit width can
/// only represent `0..2^63-1` — a well-formed encoding of a larger
/// `u64` value is rejected as "too large" rather than silently wrapped
/// to a negative number. No WASM consumer needs larger values (memory64
/// itself caps limits at 2^48).
DecodedInteger decodeUnsignedBounded(List<int> data,
    {int offset = 0, int bitWidth = 32}) {
  final (value, consumed, _) = _decodeBitsCore(data, offset, bitWidth, false);
  if (value < 0) {
    // Only reachable at 64-bit width: the encoding is well-formed for
    // a u64 but values above i64.max have no Dart int spelling.
    throw Leb128Exception(
        'integer too large: does not fit in $bitWidth bits '
        '(value exceeds the signed 64-bit range)',
        offset);
  }
  return DecodedInteger(value, consumed);
}

/// Decode a signed LEB128 integer bounded to [bitWidth] significant
/// bits, fully sign-extended to 64 bits. Padding bits above [bitWidth]
/// must repeat the sign bit ("integer too large" otherwise); more than
/// `ceil(bitWidth/7)` bytes is "integer representation too long".
DecodedInteger decodeSignedBounded(List<int> data,
    {int offset = 0, int bitWidth = 32}) {
  final (value, consumed, signInfo) =
      _decodeBitsCore(data, offset, bitWidth, true);
  var extended = value;
  if (signInfo != null && signInfo < 64) {
    extended |= (-1) << signInfo;
  }
  return DecodedInteger(extended, consumed);
}

/// Shared decoding core: reads 7-bit groups into an accumulator,
/// enforcing the `ceil(bitWidth/7)`-byte cap along the way, then — on
/// the terminal byte — validates that bits beyond [bitWidth] are
/// correctly zero-filled (unsigned) or sign-extended (signed).
/// Returns `(value, bytesConsumed, signInfo)`; `signInfo` is the bit
/// position to extend from, or `null` when no extension is needed.
(int, int, int?) _decodeBitsCore(
    List<int> data, int offset, int bitWidth, bool signed) {
  if (bitWidth > 64) {
    throw Leb128Exception(
        'max_bits $bitWidth exceeds the 64-bit accumulator: '
        'a LEB128 width must be at most 64',
        offset);
  }
  if (offset >= data.length) {
    throw Leb128Exception(
        'offset $offset is out of bounds for data of length ${data.length}',
        offset);
  }
  final maxBytes = (bitWidth + 6) ~/ 7;
  var value = 0;
  var shift = 0;
  var consumed = 0;
  for (var i = offset; i < data.length; i++) {
    final byte = data[i];
    consumed += 1;
    final dataBits = byte & 0x7f;
    final continues = (byte & 0x80) != 0;
    if (continues) {
      // A continuation flag on the last byte the width permits means
      // the encoding wants more bytes than the width allows.
      if (consumed >= maxBytes) {
        throw Leb128Exception(
            'integer representation too long: LEB128 sequence uses more '
            'than $maxBytes bytes for a $bitWidth-bit value',
            offset);
      }
      value |= dataBits << shift;
      shift += 7;
      continue;
    }
    final rest = bitWidth - shift;
    final validBits = rest <= 0 ? 0 : (rest >= 7 ? 7 : rest);
    if (validBits == 7) {
      value |= dataBits << shift;
      final signInfo =
          signed && (byte & 0x40) != 0 ? shift + 7 : null;
      return (value, consumed, signInfo);
    }
    final extra = dataBits >> validBits;
    final signBitSet = signed &&
        validBits > 0 &&
        ((dataBits >> (validBits - 1)) & 1) != 0;
    final expectedExtra = signBitSet ? 0x7f >> validBits : 0;
    if (extra != expectedExtra) {
      throw Leb128Exception(
          'integer too large: does not fit in $bitWidth bits (padding '
          'bits at offset ${offset + consumed - 1} don\'t '
          '${signed ? 'sign' : 'zero'} extend correctly)',
          offset);
    }
    final mask = validBits == 0 ? 0 : (1 << validBits) - 1;
    value |= (dataBits & mask) << shift;
    return (value, consumed, signBitSet ? bitWidth : null);
  }
  throw Leb128Exception(
      'unexpected end of data: LEB128 sequence is unterminated', offset);
}

Uint8List encodeUnsigned(int value) {
  if (value < 0) {
    throw Leb128Exception('Unsigned LEB128 cannot encode negative values.');
  }

  final bytes = <int>[];
  var remaining = value;
  do {
    var byte = remaining & 0x7f;
    remaining >>= 7;
    if (remaining != 0) {
      byte |= 0x80;
    }
    bytes.add(byte);
  } while (remaining != 0);

  return Uint8List.fromList(bytes);
}

Uint8List encodeSigned(int value) {
  final bytes = <int>[];
  var remaining = value;
  var more = true;

  while (more) {
    var byte = remaining & 0x7f;
    remaining >>= 7;

    final signBitSet = (byte & 0x40) != 0;
    more = !((remaining == 0 && !signBitSet) || (remaining == -1 && signBitSet));
    if (more) {
      byte |= 0x80;
    }
    bytes.add(byte);
  }

  return Uint8List.fromList(bytes);
}
