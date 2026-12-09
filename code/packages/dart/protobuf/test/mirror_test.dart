/// Mirror tests for `coding_adventures_protobuf`: the eight
/// reference tests transcribed case-for-case (the private-helper
/// varint test becomes a behavioral mirror through the public
/// field API), plus value/Debug mirrors for every public type.
library;

import 'package:coding_adventures_protobuf/protobuf.dart';
import 'package:test/test.dart';

BigInt _b(int v) => BigInt.from(v);
final _u64max = BigInt.parse('18446744073709551615');

/// Writes [build] with a fresh writer and returns the bytes.
List<int> _encode(void Function(Writer) build) {
  final writer = Writer();
  build(writer);
  return writer.intoBytes();
}

void main() {
  group('mirrors', () {
    test('varint roundtrip boundaries', () {
      // The reference calls its private read_varint directly; the
      // port mirrors the same boundaries through public fields.
      for (final v in [
        _b(0),
        _b(1),
        _b(127),
        _b(128),
        _b(300),
        _b(16383),
        _b(16384),
        _b(0xFFFFFFFF),
        _u64max,
      ]) {
        final bytes = _encode((w) => w.varint(1, v));
        final reader = Reader(bytes);
        expect(
          reader.nextField(),
          Field(1, VarintValue(v)),
          reason: 'varint $v round-trip',
        );
        expect(reader.isEmpty, isTrue);
      }
    });

    test('varint 300 matches spec bytes', () {
      expect(_encode((w) => w.writeVarint(_b(300))), [0xAC, 0x02]);
    });

    test('field roundtrip all wire types', () {
      final encoded = _encode(
        (w) => w
            .varint(1, _b(150))
            .string(2, 'testing')
            .bytes(3, [0xDE, 0xAD, 0xBE, 0xEF])
            .fixed32(4, 0x12345678)
            .fixed64(5, BigInt.parse('102030405060708', radix: 16)),
      );
      final reader = Reader(encoded);
      expect(reader.nextField(), Field(1, VarintValue(_b(150))));
      expect(reader.nextField(), Field(2, BytesValue('testing'.codeUnits)));
      expect(
        reader.nextField(),
        Field(3, BytesValue([0xDE, 0xAD, 0xBE, 0xEF])),
      );
      expect(reader.nextField(), Field(4, Fixed32Value(0x12345678)));
      expect(
        reader.nextField(),
        Field(5, Fixed64Value(BigInt.parse('72623859790382856'))),
      );
      expect(reader.nextField(), isNull);
    });

    test('field 1 varint 150 matches spec bytes', () {
      expect(_encode((w) => w.varint(1, _b(150))), [0x08, 0x96, 0x01]);
    });

    test('reader skips unknown fields', () {
      final encoded = _encode(
        (w) => w.varint(1, _b(11)).varint(7, _b(999)).string(2, 'keep'),
      );
      final reader = Reader(encoded);
      final kept = <int>[];
      while (true) {
        final field = reader.nextField();
        if (field == null) {
          break;
        }
        if (field.number == 1 || field.number == 2) {
          kept.add(field.number);
        }
      }
      expect(kept, [1, 2]);
    });

    test('nested message roundtrip', () {
      final inner = _encode((w) => w.string(1, 'inner'));
      final encoded = _encode((w) => w.message(1, inner).varint(2, _b(5)));
      final reader = Reader(encoded);
      final field = reader.nextField()!;
      expect(field.number, 1);
      final innerReader = Reader(field.value.asBytes()!);
      expect(innerReader.nextField()!.value, BytesValue('inner'.codeUnits));
    });

    test('truncated varint errors', () {
      final reader = Reader([0x80]);
      expect(reader.nextField, throwsA(const TruncatedVarint()));
    });

    test('overlong length errors', () {
      final reader = Reader([0x0A, 0x64]);
      expect(reader.nextField, throwsA(const UnexpectedEof()));
    });

    test('error display texts are exact', () {
      expect(
        const TruncatedVarint().toString(),
        'truncated or over-long varint',
      );
      expect(
        const UnexpectedEof().toString(),
        'unexpected end of protobuf buffer',
      );
      expect(
        const UnknownWireType(6).toString(),
        'unknown protobuf wire type 6',
      );
      expect(
        const ZeroFieldNumber().toString(),
        'protobuf field number 0 is illegal',
      );
    });

    test('error debug names mirror Rust Debug', () {
      expect(const TruncatedVarint().debugName, 'TruncatedVarint');
      expect(const UnexpectedEof().debugName, 'UnexpectedEof');
      expect(const UnknownWireType(6).debugName, 'UnknownWireType(6)');
      expect(const ZeroFieldNumber().debugName, 'ZeroFieldNumber');
    });

    test('error value semantics', () {
      expect(const TruncatedVarint(), const TruncatedVarint());
      expect(
        const TruncatedVarint().hashCode,
        const TruncatedVarint().hashCode,
      );
      expect(const UnknownWireType(3), const UnknownWireType(3));
      expect(
        const UnknownWireType(3).hashCode,
        const UnknownWireType(3).hashCode,
      );
      expect(const UnknownWireType(3) == const UnknownWireType(4), isFalse);
      expect(const UnexpectedEof(), const UnexpectedEof());
      expect(
        const UnexpectedEof().hashCode,
        const UnexpectedEof().hashCode,
      );
      expect(const UnexpectedEof() == const TruncatedVarint(), isFalse);
      expect(const ZeroFieldNumber(), const ZeroFieldNumber());
      expect(
        const ZeroFieldNumber().hashCode,
        const ZeroFieldNumber().hashCode,
      );
      expect(const ZeroFieldNumber() == const UnexpectedEof(), isFalse);
      expect(const TruncatedVarint() == const UnexpectedEof(), isFalse);
      expect(const TruncatedVarint() == 'x', isFalse);
      expect(const TruncatedVarint(), isA<Exception>());
    });

    test('wire type names mirror Rust Debug', () {
      expect(WireType.varint.toString(), 'Varint');
      expect(WireType.fixed64.toString(), 'Fixed64');
      expect(WireType.lengthDelimited.toString(), 'LengthDelimited');
      expect(WireType.fixed32.toString(), 'Fixed32');
      expect(WireType.varint.debugName, 'Varint');
    });

    test('field and value debug names mirror Rust Debug', () {
      expect(
        Field(1, VarintValue(_b(150))).toString(),
        'Field { number: 1, value: Varint(150) }',
      );
      expect(
        Field(3, BytesValue([0xDE, 0xAD])).toString(),
        'Field { number: 3, value: Bytes([222, 173]) }',
      );
      expect(
        Field(4, Fixed32Value(0x12345678)).debugName,
        'Field { number: 4, value: Fixed32(305419896) }',
      );
      expect(
        Field(5, Fixed64Value(BigInt.parse('72623859790382856'))).debugName,
        'Field { number: 5, value: Fixed64(72623859790382856) }',
      );
    });

    test('value semantics compare field contents', () {
      expect(Field(1, VarintValue(_b(7))), Field(1, VarintValue(_b(7))));
      expect(
        Field(1, VarintValue(_b(7))).hashCode,
        Field(1, VarintValue(_b(7))).hashCode,
      );
      expect(
        Field(1, VarintValue(_b(7))) == Field(2, VarintValue(_b(7))),
        isFalse,
      );
      expect(
        Field(1, VarintValue(_b(7))) == Field(1, VarintValue(_b(8))),
        isFalse,
      );
      expect(BytesValue([1, 2]), BytesValue([1, 2]));
      expect(BytesValue([1, 2]) == BytesValue([1, 3]), isFalse);
      expect(BytesValue([1]) == BytesValue([1, 2]), isFalse);
      expect(VarintValue(_b(1)) == Fixed32Value(1), isFalse);
      expect(Field(1, VarintValue(_b(1))) == 'x', isFalse);
      expect(VarintValue(_b(1)).toString(), 'Varint(1)');
      expect(
        VarintValue(_b(1)).hashCode,
        VarintValue(_b(1)).hashCode,
      );
      expect(Fixed64Value(_b(2)).toString(), 'Fixed64(2)');
      expect(
        Fixed64Value(_b(2)).hashCode,
        Fixed64Value(_b(2)).hashCode,
      );
      expect(BytesValue([3]).toString(), 'Bytes([3])');
      expect(
        BytesValue([3]).hashCode,
        BytesValue([3]).hashCode,
      );
      expect(const Fixed32Value(4).toString(), 'Fixed32(4)');
      expect(
        const Fixed32Value(4).hashCode,
        const Fixed32Value(4).hashCode,
      );
    });

    test('writer and reader debug names mirror Rust Debug', () {
      final writer = Writer()..varint(1, _b(150));
      expect(writer.toString(), 'Writer { buf: [8, 150, 1] }');
      final reader = Reader(writer.intoBytes());
      expect(reader.toString(), 'Reader { data: [8, 150, 1], pos: 0 }');
      reader.nextField();
      expect(reader.toString(), 'Reader { data: [8, 150, 1], pos: 3 }');
    });
  });
}
