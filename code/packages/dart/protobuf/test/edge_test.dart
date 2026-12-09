/// Edge tests for `coding_adventures_protobuf`: varint bytes and
/// overlong forms, tags, wire types, cursor-on-error behavior,
/// writer atomicity and validation, and encoding goldens.
library;

import 'package:coding_adventures_protobuf/protobuf.dart';
import 'package:test/test.dart';

BigInt _b(int v) => BigInt.from(v);
final _u64max = BigInt.parse('18446744073709551615');

List<int> _encode(void Function(Writer) build) {
  final writer = Writer();
  build(writer);
  return writer.intoBytes();
}

Field? _readOne(List<int> bytes) => Reader(bytes).nextField();

void main() {
  group('varints', () {
    test('varint byte goldens', () {
      final cases = <BigInt, List<int>>{
        _b(0): [0x00],
        _b(127): [0x7F],
        _b(128): [0x80, 0x01],
        _b(16383): [0xFF, 0x7F],
        _b(16384): [0x80, 0x80, 0x01],
        _b(0xFFFFFFFF): [0xFF, 0xFF, 0xFF, 0xFF, 0x0F],
        _u64max: [0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0x01],
      };
      cases.forEach((value, want) {
        expect(_encode((w) => w.writeVarint(value)), want);
      });
    });

    test('non-canonical long forms decode lossily like u64', () {
      final nine = List.filled(9, 0xFF);
      expect(_readOne([0x08, ...nine, 0x01]), Field(1, VarintValue(_u64max)));
      // The top six bits of a 10th byte fall off the shift.
      expect(_readOne([0x08, ...nine, 0x7F]), Field(1, VarintValue(_u64max)));
    });

    test('ten continuation bytes are over-long', () {
      expect(
        () => _readOne([0x08, ...List.filled(10, 0xFF)]),
        throwsA(const TruncatedVarint()),
      );
      expect(() => _readOne([0x08, 0xFF]), throwsA(const TruncatedVarint()));
    });
  });

  group('tags', () {
    test('maximum field number round-trips', () {
      final bytes = _encode((w) => w.varint(0xFFFFFFFF, _b(1)));
      expect(bytes, hasLength(6));
      expect(_readOne(bytes), Field(0xFFFFFFFF, VarintValue(_b(1))));
    });

    test('field zero writes but never reads', () {
      final bytes = _encode((w) => w.varint(0, _b(5)));
      expect(bytes, [0x00, 0x05]);
      expect(() => _readOne(bytes), throwsA(const ZeroFieldNumber()));
    });

    test('zero number beats unknown wire type', () {
      expect(() => _readOne([0x03]), throwsA(const ZeroFieldNumber()));
      expect(() => _readOne([0x00]), throwsA(const ZeroFieldNumber()));
    });

    test('wrapped-around zero number is still zero', () {
      // Tag 0x800000000: (tag >> 3) mod 2^32 == 0 with tag != 0.
      final tag = [0x80, 0x80, 0x80, 0x80, 0x80, 0x01];
      expect(() => _readOne(tag), throwsA(const ZeroFieldNumber()));
    });

    test('maximum tag reports wire 7', () {
      final tag = [...List.filled(9, 0xFF), 0x01];
      expect(() => _readOne(tag), throwsA(const UnknownWireType(7)));
    });
  });

  group('wire types', () {
    test('unimplemented wires report their value', () {
      for (final entry in {0x0B: 3, 0x0C: 4, 0x0E: 6, 0x0F: 7}.entries) {
        expect(
          () => _readOne([entry.key]),
          throwsA(UnknownWireType(entry.value)),
        );
      }
      expect(
        const UnknownWireType(4).toString(),
        'unknown protobuf wire type 4',
      );
    });

    test('short fixed payloads hit end of buffer', () {
      expect(
        () => _readOne([0x0D, 0x01, 0x02, 0x03]),
        throwsA(const UnexpectedEof()),
      );
      expect(
        () => _readOne([0x09, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07]),
        throwsA(const UnexpectedEof()),
      );
    });

    test('huge length fails without allocating', () {
      final bytes = [0x0A, ...List.filled(9, 0xFF), 0x01];
      expect(() => _readOne(bytes), throwsA(const UnexpectedEof()));
    });

    test('length boundary is exact', () {
      expect(
        _readOne([0x0A, 0x02, 0xAA, 0xBB]),
        Field(1, BytesValue([0xAA, 0xBB])),
      );
      expect(
        () => _readOne([0x0A, 0x03, 0xAA, 0xBB]),
        throwsA(const UnexpectedEof()),
      );
      expect(_readOne([0x0A, 0x00]), Field(1, BytesValue([])));
    });
  });

  group('cursor', () {
    test('truncated tag leaves the reader empty', () {
      final reader = Reader([0x80]);
      expect(reader.nextField, throwsA(const TruncatedVarint()));
      expect(reader.isEmpty, isTrue);
      expect(reader.nextField(), isNull);
    });

    test('short payload retries from the length end', () {
      final reader = Reader([0x0A, 0x05, 0x01, 0x02]);
      expect(reader.nextField, throwsA(const UnexpectedEof()));
      expect(reader.isEmpty, isFalse);
      // Bytes at 2.. are 0x01: a tag with field number 0.
      expect(reader.nextField, throwsA(const ZeroFieldNumber()));
    });

    test('overlong length leaves the reader empty', () {
      final reader = Reader([0x0A, 0x64]);
      expect(reader.nextField, throwsA(const UnexpectedEof()));
      expect(reader.nextField(), isNull);
    });

    test('empty reader yields nothing', () {
      final reader = Reader([]);
      expect(reader.isEmpty, isTrue);
      expect(reader.nextField(), isNull);
    });

    test('repeated fields keep their order', () {
      final bytes = _encode(
        (w) => w.varint(1, _b(1)).varint(1, _b(2)).varint(1, _b(3)),
      );
      final reader = Reader(bytes);
      expect(reader.isEmpty, isFalse);
      expect(reader.nextField(), Field(1, VarintValue(_b(1))));
      expect(reader.nextField(), Field(1, VarintValue(_b(2))));
      expect(reader.nextField(), Field(1, VarintValue(_b(3))));
      expect(reader.nextField(), isNull);
    });
  });

  group('writers', () {
    test('field calls chain on the same writer', () {
      final writer = Writer();
      final same = writer.varint(1, _b(1)).string(2, 'x');
      expect(identical(same, writer), isTrue);
      expect(writer.intoBytes(), [0x08, 0x01, 0x12, 0x01, 0x78]);
    });

    test('taken bytes survive later writes', () {
      final writer = Writer()..varint(1, _b(1));
      final taken = writer.intoBytes();
      writer.varint(2, _b(2));
      expect(taken, [0x08, 0x01]);
      expect(writer.intoBytes(), [0x08, 0x01, 0x10, 0x02]);
    });

    test('reader input is a snapshot', () {
      final data = [0x08, 0x01];
      final reader = Reader(data);
      data[0] = 0xFF;
      expect(reader.nextField(), Field(1, VarintValue(_b(1))));
    });

    test('reader rejects non-bytes up front', () {
      expect(() => Reader([300]), throwsRangeError);
      expect(() => Reader([-1]), throwsRangeError);
    });

    test('bytes reject non-bytes atomically', () {
      final writer = Writer();
      expect(() => writer.bytes(1, [0x01, 300]), throwsRangeError);
      expect(() => writer.bytes(1, [-1]), throwsRangeError);
      expect(writer.intoBytes(), isEmpty);
    });

    test('field numbers fail closed without writing', () {
      final writer = Writer();
      expect(() => writer.varint(-1, _b(0)), throwsRangeError);
      expect(() => writer.bytes(0x100000000, []), throwsRangeError);
      expect(() => writer.fixed32(-2, 0), throwsRangeError);
      expect(() => writer.fixed64(1 << 40, _b(0)), throwsRangeError);
      expect(writer.intoBytes(), isEmpty);
    });

    test('values fail closed without writing', () {
      final writer = Writer();
      expect(() => writer.writeVarint(_b(-1)), throwsRangeError);
      expect(() => writer.writeVarint(_u64max + _b(1)), throwsRangeError);
      expect(() => writer.varint(1, _u64max + _b(1)), throwsRangeError);
      expect(() => writer.fixed32(1, -1), throwsRangeError);
      expect(() => writer.fixed32(1, 0x100000000), throwsRangeError);
      expect(() => writer.fixed64(1, _b(-1)), throwsRangeError);
      expect(writer.intoBytes(), isEmpty);
    });

    test('lone surrogates fail closed without writing', () {
      final writer = Writer();
      final lone = String.fromCharCode(0xD800);
      expect(() => writer.string(1, lone), throwsArgumentError);
      expect(writer.intoBytes(), isEmpty);
    });

    test('strings encode utf-8 goldens', () {
      expect(_encode((w) => w.string(2, 'h\u{e9}llo \u{4e2d}')), [
        0x12,
        0x0A,
        0x68,
        0xC3,
        0xA9,
        0x6C,
        0x6C,
        0x6F,
        0x20,
        0xE4,
        0xB8,
        0xAD,
      ]);
    });

    test('accessors return null off-type', () {
      final v = VarintValue(BigInt.zero);
      expect(v.asBytes(), isNull);
      expect(BytesValue([]).asVarint(), isNull);
      expect(const Fixed32Value(0).asVarint(), isNull);
      expect(const Fixed32Value(0).asBytes(), isNull);
      expect(Fixed64Value(BigInt.zero).asVarint(), isNull);
      expect(Fixed64Value(BigInt.zero).asBytes(), isNull);
      expect(VarintValue(_b(9)).asVarint(), _b(9));
      final copy = BytesValue([7]).asBytes()!;
      copy[0] = 8;
      expect(BytesValue([7]).asBytes(), [7]);
    });

    test('message matches bytes', () {
      final payload = [0x01, 0x02];
      expect(
        _encode((w) => w.message(4, payload)),
        _encode((w) => w.bytes(4, payload)),
      );
    });
  });

  group('goldens', () {
    test('fixed integers are little-endian', () {
      expect(_encode((w) => w.fixed32(1, 0x01020304)), [
        0x0D,
        0x04,
        0x03,
        0x02,
        0x01,
      ]);
      expect(
        _encode(
          (w) => w.fixed64(1, BigInt.parse('102030405060708', radix: 16)),
        ),
        [0x09, 0x08, 0x07, 0x06, 0x05, 0x04, 0x03, 0x02, 0x01],
      );
    });

    test('multibyte tag formula', () {
      expect(_encode((w) => w.varint(2048, _b(0))), [0x80, 0x80, 0x01, 0x00]);
    });
  });
}
