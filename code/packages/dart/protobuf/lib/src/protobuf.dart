/// Zero-dependency Protocol Buffers wire-format codec, ported
/// from the `protobuf` Rust crate: [Writer] appends fields
/// (varint, length-delimited, fixed32, fixed64) and [Reader]
/// decodes them back, yielding unknown field numbers too so
/// callers stay forward-compatible. Encoding cannot fail;
/// decoding throws [ProtobufError].
library;

import 'dart:convert';

/// Protobuf wire types (the low 3 bits of a field tag).
///
/// Only the four the current spec defines; the deprecated group
/// types (3, 4) read back as errors. No public API takes or
/// returns a wire type (matching the reference, whose conversion
/// is private); the values exist for parity and debugging.
enum WireType {
  /// LEB128 varint.
  varint(0, 'Varint'),

  /// 8 little-endian bytes.
  fixed64(1, 'Fixed64'),

  /// Varint length then that many bytes.
  lengthDelimited(2, 'LengthDelimited'),

  /// 4 little-endian bytes.
  fixed32(5, 'Fixed32');

  const WireType(this.bits, this.debugName);

  /// The 3-bit tag value.
  final int bits;

  /// The reference `Debug` spelling.
  final String debugName;

  @override
  String toString() => debugName;
}

/// Decodes 3 tag bits, or null for the unimplemented wire types
/// (3, 4, 6, 7), which the caller reports with their value.
WireType? _wireTypeFromBits(int bits) {
  switch (bits) {
    case 0:
      return WireType.varint;
    case 1:
      return WireType.fixed64;
    case 2:
      return WireType.lengthDelimited;
    case 5:
      return WireType.fixed32;
    default:
      return null;
  }
}

/// A decode error. Encoding cannot fail, so there is no encode
/// error. Named `ProtobufError` (not `Error` as in the reference)
/// because Dart's core library already owns `Error`.
/// `toString` is the `Display` mirror; [debugName] is the `Debug`
/// mirror.
sealed class ProtobufError implements Exception {
  const ProtobufError();

  /// The reference `Debug` spelling.
  String get debugName;
}

/// A varint ran past the end of the buffer, or exceeded 10 bytes
/// (the maximum for a 64-bit value).
final class TruncatedVarint extends ProtobufError {
  const TruncatedVarint();

  @override
  String toString() => 'truncated or over-long varint';

  @override
  String get debugName => 'TruncatedVarint';

  @override
  bool operator ==(Object other) => other is TruncatedVarint;

  @override
  int get hashCode => 0x3c4a7d51;
}

/// A length-delimited or fixed field claimed more bytes than remain.
final class UnexpectedEof extends ProtobufError {
  const UnexpectedEof();

  @override
  String toString() => 'unexpected end of protobuf buffer';

  @override
  String get debugName => 'UnexpectedEof';

  @override
  bool operator ==(Object other) => other is UnexpectedEof;

  @override
  int get hashCode => 0x51e8b23d;
}

/// The tag carried a wire type this codec does not implement.
final class UnknownWireType extends ProtobufError {
  const UnknownWireType(this.wire);

  /// The offending 3-bit value (3, 4, 6, or 7).
  final int wire;

  @override
  String toString() => 'unknown protobuf wire type $wire';

  @override
  String get debugName => 'UnknownWireType($wire)';

  @override
  bool operator ==(Object other) =>
      other is UnknownWireType && other.wire == wire;

  @override
  int get hashCode => Object.hash(0x77aa11cc, wire);
}

/// A field number of zero, which protobuf forbids.
final class ZeroFieldNumber extends ProtobufError {
  const ZeroFieldNumber();

  @override
  String toString() => 'protobuf field number 0 is illegal';

  @override
  String get debugName => 'ZeroFieldNumber';

  @override
  bool operator ==(Object other) => other is ZeroFieldNumber;

  @override
  int get hashCode => 0x0ef1e1d0;
}

final _u64Max = BigInt.parse('18446744073709551615');
const _u32Max = 0xFFFFFFFF;

/// Fails closed on out-of-range widths. Every public writer
/// validates all of its inputs through these before emitting a
/// single byte, so a rejected call leaves the writer unchanged.
void _checkField(int field) {
  if (field < 0 || field > _u32Max) {
    throw RangeError('field number $field out of u32 range');
  }
}

void _checkU64(BigInt value, String what) {
  if (value.sign < 0 || value > _u64Max) {
    throw RangeError('$what $value out of u64 range');
  }
}

void _checkU32(int value, String what) {
  if (value < 0 || value > _u32Max) {
    throw RangeError('$what $value out of u32 range');
  }
}

void _checkBytes(List<int> value) {
  for (var i = 0; i < value.length; i++) {
    final byte = value[i];
    if (byte < 0 || byte > 0xFF) {
      throw RangeError('byte $byte at index $i out of u8 range');
    }
  }
}

/// Builds a protobuf message by appending fields, in call order.
///
/// The output is exactly the concatenation of the fields written:
/// no framing of its own. Nest messages by building the inner
/// message into its own writer, then writing its bytes with
/// [message]. All widths fail closed ([RangeError]) because the
/// reference's types cannot express out-of-range values.
class Writer {
  /// A new, empty message writer.
  Writer();

  final _buf = <int>[];

  /// Consumes the buffered bytes as a snapshot: later writes do
  /// not affect the returned list (the reference moves its buffer
  /// out, which reads the same).
  List<int> intoBytes() => List.of(_buf);

  /// Appends a raw LEB128 varint (no tag).
  void writeVarint(BigInt value) {
    _checkU64(value, 'varint value');
    var rest = value;
    // Emit 7 bits per byte, continuation flag on all but the last.
    while (true) {
      final byte = (rest & BigInt.from(0x7F)).toInt();
      rest >>= 7;
      if (rest == BigInt.zero) {
        _buf.add(byte);
        return;
      }
      _buf.add(byte | 0x80);
    }
  }

  /// Writes `tag = (field << 3) | wire`. Callers validate first;
  /// a bad field here would fail inside [writeVarint] instead.
  void _writeTag(int field, WireType wire) {
    writeVarint((BigInt.from(field) << 3) | BigInt.from(wire.bits));
  }

  /// A varint-typed field (`int32/64`, `uint32/64`, `bool`, `enum`).
  Writer varint(int field, BigInt value) {
    _checkField(field);
    _checkU64(value, 'varint value');
    _writeTag(field, WireType.varint);
    writeVarint(value);
    return this;
  }

  /// A length-delimited field carrying arbitrary `bytes`.
  Writer bytes(int field, List<int> value) {
    _checkField(field);
    _checkBytes(value);
    _writeTag(field, WireType.lengthDelimited);
    writeVarint(BigInt.from(value.length));
    _buf.addAll(value);
    return this;
  }

  /// A length-delimited `string` field (UTF-8 bytes). Lone
  /// surrogates have no UTF-8 spelling (the reference's `&str`
  /// cannot hold them), so they fail closed instead of silently
  /// substituting the replacement character.
  Writer string(int field, String value) {
    for (final rune in value.runes) {
      if (rune >= 0xD800 && rune <= 0xDFFF) {
        throw ArgumentError.value(
          value,
          'value',
          'lone surrogate has no UTF-8 spelling',
        );
      }
    }
    return bytes(field, utf8.encode(value));
  }

  /// A length-delimited field carrying an embedded message (already
  /// encoded).
  Writer message(int field, List<int> encoded) => bytes(field, encoded);

  /// A `fixed32` / `sfixed32` / `float` field (4 little-endian bytes).
  Writer fixed32(int field, int value) {
    _checkField(field);
    _checkU32(value, 'fixed32 value');
    _writeTag(field, WireType.fixed32);
    for (var i = 0; i < 4; i++) {
      _buf.add((value >> (8 * i)) & 0xFF);
    }
    return this;
  }

  /// A `fixed64` / `sfixed64` / `double` field (8 little-endian bytes).
  Writer fixed64(int field, BigInt value) {
    _checkField(field);
    _checkU64(value, 'fixed64 value');
    _writeTag(field, WireType.fixed64);
    for (var i = 0; i < 8; i++) {
      _buf.add(((value >> (8 * i)) & BigInt.from(0xFF)).toInt());
    }
    return this;
  }

  @override
  String toString() => 'Writer { buf: [${_buf.join(', ')}] }';
}

/// One decoded field: its number and its value.
class Field {
  /// A decoded field. Numbers are validated on read (never zero);
  /// constructed values are trusted as the reference trusts its
  /// own structs.
  Field(this.number, this.value);

  /// The 1-based field number from the tag.
  final int number;

  /// The value, already read according to the wire type.
  final Value value;

  /// The reference `Debug` spelling.
  String get debugName =>
      'Field { number: $number, value: ${value.debugName} }';

  @override
  String toString() => debugName;

  @override
  bool operator ==(Object other) =>
      other is Field && other.number == number && other.value == value;

  @override
  int get hashCode => Object.hash(number, value);
}

/// A field value, tagged by wire type.
sealed class Value {
  const Value();

  /// The reference `Debug` spelling.
  String get debugName;

  /// The varint payload, or null when this field was not a varint.
  BigInt? asVarint() => null;

  /// The length-delimited payload (a copy), or null for other wire
  /// types.
  List<int>? asBytes() => null;
}

/// A varint — interpret as the integer/bool/enum the schema expects.
final class VarintValue extends Value {
  const VarintValue(this.value);

  /// The decoded unsigned value.
  final BigInt value;

  @override
  String get debugName => 'Varint($value)';

  @override
  String toString() => debugName;

  @override
  BigInt? asVarint() => value;

  @override
  bool operator ==(Object other) =>
      other is VarintValue && other.value == value;

  @override
  int get hashCode => Object.hash(runtimeType, value);
}

/// 8 raw little-endian bytes as an unsigned value.
final class Fixed64Value extends Value {
  const Fixed64Value(this.value);

  /// The decoded unsigned value.
  final BigInt value;

  @override
  String get debugName => 'Fixed64($value)';

  @override
  String toString() => debugName;

  @override
  bool operator ==(Object other) =>
      other is Fixed64Value && other.value == value;

  @override
  int get hashCode => Object.hash(runtimeType, value);
}

/// A length-delimited payload — `string`, `bytes`, or a nested
/// message. The reference borrows the input slice; the port takes
/// a snapshot, so later reads never disturb a retained value.
final class BytesValue extends Value {
  /// A bytes value. The payload is copied, matching the snapshot
  /// reads take.
  BytesValue(List<int> value) : value = List.of(value);

  /// The payload bytes.
  final List<int> value;

  @override
  String get debugName => 'Bytes([${value.join(', ')}])';

  @override
  String toString() => debugName;

  @override
  List<int>? asBytes() => List.of(value);

  @override
  bool operator ==(Object other) =>
      other is BytesValue && _bytesEqual(other.value, value);

  @override
  int get hashCode => Object.hash(runtimeType, Object.hashAll(value));
}

/// 4 raw little-endian bytes as an unsigned value.
final class Fixed32Value extends Value {
  const Fixed32Value(this.value);

  /// The decoded unsigned value.
  final int value;

  @override
  String get debugName => 'Fixed32($value)';

  @override
  String toString() => debugName;

  @override
  bool operator ==(Object other) =>
      other is Fixed32Value && other.value == value;

  @override
  int get hashCode => Object.hash(runtimeType, value);
}

bool _bytesEqual(List<int> a, List<int> b) {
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

/// A cursor over a protobuf message. Iterate fields with
/// [nextField]; unknown field numbers are yielded too, so the
/// caller can ignore them (this is how protobuf stays
/// forward-compatible). The input is snapshotted and validated
/// up front: later caller mutations never disturb a live reader.
class Reader {
  /// A reader over an encoded message.
  Reader(List<int> data) : _data = List.of(data) {
    for (var i = 0; i < _data.length; i++) {
      final byte = _data[i];
      if (byte < 0 || byte > 0xFF) {
        throw RangeError('byte $byte at index $i out of u8 range');
      }
    }
  }

  final List<int> _data;
  var _pos = 0;

  /// Whether every field has been consumed.
  bool get isEmpty => _pos >= _data.length;

  BigInt _readVarint() {
    var result = BigInt.zero;
    // A u64 needs at most ceil(64/7) = 10 varint bytes; more means
    // overflow. The mask below replicates the reference's u64
    // wrapping: OR-accumulation masked once at the end equals
    // masking after every step, and drops the top bits of a
    // 10th byte exactly as the shift does there.
    for (var shift = 0; shift < 64; shift += 7) {
      if (_pos >= _data.length) {
        throw const TruncatedVarint();
      }
      final byte = _data[_pos];
      _pos++;
      result |= BigInt.from(byte & 0x7F) << shift;
      if (byte & 0x80 == 0) {
        return result & _u64Max;
      }
    }
    throw const TruncatedVarint();
  }

  List<int> _readSlice(BigInt length) {
    // The reference checks checked-add overflow and overrun as two
    // arms of one error; BigInt cannot overflow, so both collapse
    // here: any end past the buffer (or past u64) is the same
    // UnexpectedEof the reference reports.
    final end = BigInt.from(_pos) + length;
    if (end > BigInt.from(_data.length)) {
      throw const UnexpectedEof();
    }
    final slice = _data.sublist(_pos, end.toInt());
    _pos = end.toInt();
    return slice;
  }

  /// Reads the next field, or null at end of message. Checks run
  /// in the reference's order: tag bytes, then field-number zero,
  /// then wire type, then the payload.
  Field? nextField() {
    if (isEmpty) {
      return null;
    }
    final tag = _readVarint();
    final number = ((tag >> 3) & BigInt.from(_u32Max)).toInt();
    if (number == 0) {
      throw const ZeroFieldNumber();
    }
    final wireBits = (tag & BigInt.from(7)).toInt();
    final wire = _wireTypeFromBits(wireBits);
    if (wire == null) {
      throw UnknownWireType(wireBits);
    }
    switch (wire) {
      case WireType.varint:
        return Field(number, VarintValue(_readVarint()));
      case WireType.fixed64:
        final bytes = _readSlice(BigInt.from(8));
        var value = BigInt.zero;
        for (var i = 0; i < 8; i++) {
          value |= BigInt.from(bytes[i]) << (8 * i);
        }
        return Field(number, Fixed64Value(value));
      case WireType.lengthDelimited:
        final length = _readVarint();
        return Field(number, BytesValue(_readSlice(length)));
      case WireType.fixed32:
        final bytes = _readSlice(BigInt.from(4));
        var value = 0;
        for (var i = 0; i < 4; i++) {
          value |= bytes[i] << (8 * i);
        }
        return Field(number, Fixed32Value(value));
    }
  }

  @override
  String toString() => 'Reader { data: [${_data.join(', ')}], pos: $_pos }';
}
