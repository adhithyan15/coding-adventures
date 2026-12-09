// SPDX-License-Identifier: Apache-2.0
//
// Intel HEX packaging for 4004 binaries: 16-byte data
// records with two's-complement checksums plus the EOF
// record, decoded back into gap-filled binaries.

import 'dart:collection';
import 'dart:typed_data';

const int _bytesPerRecord = 16;
const int _recordTypeData = 0x00;
const int _recordTypeEof = 0x01;

/// The exact Unicode `White_Space` set the reference
/// `str::trim` strips: U+0009-U+000D, U+0020, U+0085, U+00A0,
/// U+1680, U+2000-U+200A, U+2028, U+2029, U+202F, U+205F,
/// U+3000. Dart's own trim set differs, so the set is spelled
/// out and the differential checks it against real Rust trim
/// behavior.
const Set<int> _rustWhitespace = {
  0x09, 0x0a, 0x0b, 0x0c, 0x0d, //
  0x20, //
  0x85, //
  0xa0, //
  0x1680, //
  0x2000, 0x2001, 0x2002, 0x2003, 0x2004, 0x2005, //
  0x2006, 0x2007, 0x2008, 0x2009, 0x200a, //
  0x2028, 0x2029, //
  0x202f, //
  0x205f, //
  0x3000, //
};

/// One Intel HEX failure. The reference reports untyped
/// strings, so the message text itself is the contract.
final class Intel4004HexError implements Exception {
  const Intel4004HexError(this.message);

  /// The exact reference message.
  final String message;

  @override
  bool operator ==(Object other) =>
      other is Intel4004HexError && other.message == message;

  @override
  int get hashCode => message.hashCode;

  @override
  String toString() => message;
}

/// One decoded Intel HEX image: lowest segment address plus
/// the gap-filled binary.
final class DecodedHex {
  const DecodedHex({required this.origin, required this.binary});

  /// The lowest segment address.
  final int origin;

  /// The gap-filled binary.
  final Uint8List binary;

  @override
  bool operator ==(Object other) =>
      other is DecodedHex &&
      other.origin == origin &&
      _bytesEqual(other.binary, binary);

  @override
  int get hashCode => Object.hash(origin, Object.hashAll(binary));

  @override
  String toString() => 'DecodedHex { origin: $origin, binary: $binary }';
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

/// Encode one binary as Intel HEX data records at [origin],
/// terminated by the EOF record.
///
/// Negative origins are unrepresentable as the reference
/// `usize`. Origins whose final record address would wrap a
/// 64-bit int are rejected too: the reference arithmetic
/// cannot wrap for these magnitudes on 64-bit targets, so
/// wrapping here would silently diverge.
String encodeHex(Uint8List binary, int origin) {
  if (binary.isEmpty) {
    throw const Intel4004HexError('binary must be non-empty');
  }
  if (origin < 0) {
    throw ArgumentError.value(origin, 'origin', 'must be non-negative');
  }
  // The final record starts at the last 16-byte boundary at or
  // below the final byte; no earlier address can wrap if this
  // one does not.
  final lastStart = binary.length - 1 - ((binary.length - 1) % _bytesPerRecord);
  if (origin > _maxInt64 - lastStart) {
    throw ArgumentError.value(
      origin,
      'origin',
      'record addresses would wrap',
    );
  }
  final lines = StringBuffer();
  for (var offset = 0; offset < binary.length; offset += _bytesPerRecord) {
    final end = offset + _bytesPerRecord > binary.length
        ? binary.length
        : offset + _bytesPerRecord;
    lines.write(
      _dataRecord(origin + offset, binary.sublist(offset, end)),
    );
  }
  lines.write(':00000001FF\n');
  return lines.toString();
}

const int _maxInt64 = 9223372036854775807;

/// Decode Intel HEX text into one gap-filled image.
///
/// Blank lines are skipped, `\r\n` is accepted, decoding
/// stops after the EOF record, trailing bytes past a
/// record's checksum are ignored, and later segments win
/// overlapping addresses — all exactly as the reference.
DecodedHex decodeHex(String text) {
  final segments = SplayTreeMap<int, Uint8List>();
  final lines = text.replaceAll('\r\n', '\n').split('\n');
  for (var index = 0; index < lines.length; index++) {
    final line = _rustTrim(lines[index]);
    if (line.isEmpty) {
      continue;
    }
    final number = index + 1;
    if (!line.startsWith(':')) {
      throw Intel4004HexError("line $number: expected ':'");
    }
    final record = _hexDecode(line.substring(1));
    if (record == null) {
      throw Intel4004HexError("line $number: invalid hex");
    }
    if (record.length < 5) {
      throw Intel4004HexError("line $number: record too short");
    }
    final count = record[0];
    final address = (record[1] << 8) | record[2];
    final recordType = record[3];
    final expected = 4 + count + 1;
    if (record.length < expected) {
      throw Intel4004HexError("line $number: truncated record");
    }
    if (_checksum(record.sublist(0, 4 + count)) != record[4 + count]) {
      throw Intel4004HexError("line $number: checksum mismatch");
    }
    if (recordType == _recordTypeEof) {
      break;
    }
    if (recordType != _recordTypeData) {
      throw Intel4004HexError("line $number: unsupported record type");
    }
    segments[address] = record.sublist(4, 4 + count);
  }

  if (segments.isEmpty) {
    return DecodedHex(origin: 0, binary: Uint8List(0));
  }

  // Non-emptiness is established above, so firstKey/lastKey
  // and the maxima below are always defined.
  final origin = segments.firstKey()!;
  var end = origin;
  for (final entry in segments.entries) {
    final candidate = entry.key + entry.value.length;
    if (candidate > end) {
      end = candidate;
    }
  }
  final binary = Uint8List(end - origin);
  for (final entry in segments.entries) {
    binary.setRange(
      entry.key - origin,
      entry.key - origin + entry.value.length,
      entry.value,
    );
  }
  return DecodedHex(origin: origin, binary: binary);
}

String _dataRecord(int address, Uint8List chunk) {
  final fields = [
    chunk.length,
    (address >> 8) & 0xff,
    address & 0xff,
    _recordTypeData,
    ...chunk,
  ];
  final data = chunk.map((b) => _hexByte(b)).join();
  // `{:04X}` pads but never truncates; the checksum covers
  // only the low 16 address bits.
  return ':${_hexByte(chunk.length)}'
      '${address.toRadixString(16).toUpperCase().padLeft(4, '0')}'
      '00$data${_hexByte(_checksum(fields))}\n';
}

String _hexByte(int byte) =>
    byte.toRadixString(16).toUpperCase().padLeft(2, '0');

int _checksum(List<int> fields) {
  var total = 0;
  for (final value in fields) {
    total += value;
  }
  return ((0x100 - (total % 0x100)) % 0x100);
}

/// Decode even-length ASCII hex, or null on any deviation
/// (mirroring `hex::decode` failure modes collapsed to one).
Uint8List? _hexDecode(String text) {
  if (text.length.isOdd) {
    return null;
  }
  final out = Uint8List(text.length ~/ 2);
  for (var i = 0; i < text.length; i += 2) {
    final hi = _nibble(text.codeUnitAt(i));
    final lo = _nibble(text.codeUnitAt(i + 1));
    if (hi < 0 || lo < 0) {
      return null;
    }
    out[i ~/ 2] = (hi << 4) | lo;
  }
  return out;
}

int _nibble(int code) {
  if (code >= 0x30 && code <= 0x39) {
    return code - 0x30;
  }
  if (code >= 0x61 && code <= 0x66) {
    return code - 0x61 + 10;
  }
  if (code >= 0x41 && code <= 0x46) {
    return code - 0x41 + 10;
  }
  return -1;
}

String _rustTrim(String line) {
  // Lone surrogates decode as U+FFFD here; that shares the
  // surrogate's classification in every predicate below (not
  // whitespace, colon, or hex), so no verdict can flip.
  final runes = line.runes.toList();
  var start = 0;
  while (start < runes.length && _rustWhitespace.contains(runes[start])) {
    start++;
  }
  var end = runes.length;
  while (end > start && _rustWhitespace.contains(runes[end - 1])) {
    end--;
  }
  return String.fromCharCodes(runes.sublist(start, end));
}
