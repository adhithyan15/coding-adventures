/// Property tests for `coding_adventures_protobuf` over the
/// in-lane `pbt` package: field round-trips, canonical varint
/// lengths, message concatenation, and the tag formula.
library;

import 'package:coding_adventures_protobuf/protobuf.dart';
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart'
    hide BytesValue;
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

BigInt _b(int v) => BigInt.from(v);

int _next(List<int> state) {
  state[0] = (state[0] * 1103515245 + 12345) & 0x7fffffff;
  return state[0];
}

int _draw(List<int> state, int n) => (_next(state) >> 16) % n;

/// A random 64-bit value: boundaries plus composed draws.
BigInt _u64(List<int> state) {
  switch (_draw(state, 12)) {
    case 0:
      return BigInt.zero;
    case 1:
      return _b(127);
    case 2:
      return _b(128);
    case 3:
      return _b(0xFFFFFFFF);
    case 4:
      return BigInt.parse('18446744073709551615');
    case 5:
      return BigInt.parse('9223372036854775807');
    default:
      var v = BigInt.zero;
      for (var i = 0; i < 4; i++) {
        v |= _b(_draw(state, 65536)) << (16 * i);
      }
      return v;
  }
}

/// A random nonzero field number: small, medium, and u32 edges.
int _fieldNumber(List<int> state) {
  switch (_draw(state, 10)) {
    case 0:
      return 1 + _draw(state, 10);
    case 1:
      return _draw(state, 1 << 20);
    case 2:
      return 0xFFFFFFFF;
    case 3:
      return 0xFFFFFFFF - _draw(state, 3);
    case 4:
      return (1 << 31) + _draw(state, 3) - 1;
    default:
      final v = (_draw(state, 65536) << 16) | _draw(state, 65536);
      return v == 0 ? 1 : v;
  }
}

List<Field> _readAll(List<int> bytes) {
  final reader = Reader(bytes);
  final fields = <Field>[];
  while (true) {
    final field = reader.nextField();
    if (field == null) {
      return fields;
    }
    fields.add(field);
  }
}

/// Independent tag encoder: guards the shift/wire wiring.
List<int> _tagBytes(int field, int wire) {
  var v = (field << 3) | wire;
  final out = <int>[];
  while (v >= 0x80) {
    out.add((v & 0x7F) | 0x80);
    v >>= 7;
  }
  out.add(v);
  return out;
}

void main() {
  group('properties', () {
    test('fields round-trip per wire type', () {
      _check(
        'field roundtrip',
        checkProperty<BigInt>(
          _b(20401),
          PbtOptions(numTests: 300, seed: _b(20401)),
          (rng) => Gen.integer(_b(0), _b(9999)).sample(rng),
          (seed) {
            final state = [seed.toInt() + 1];
            final number = _fieldNumber(state);
            final writer = Writer();
            final Value want;
            switch (_draw(state, 4)) {
              case 0:
                final value = _u64(state);
                writer.varint(number, value);
                want = VarintValue(value);
              case 1:
                final payload = [
                  for (var i = 0, n = _draw(state, 40); i < n; i++)
                    _draw(state, 256),
                ];
                writer.bytes(number, payload);
                want = BytesValue(payload);
              case 2:
                final value = _draw(state, 65536) << 16 | _draw(state, 65536);
                writer.fixed32(number, value);
                want = Fixed32Value(value);
              default:
                final value = _u64(state);
                writer.fixed64(number, value);
                want = Fixed64Value(value);
            }
            final reader = Reader(writer.intoBytes());
            final got = reader.nextField();
            return got == Field(number, want) && reader.isEmpty;
          },
        ),
      );
    });

    test('varints use canonical lengths', () {
      _check(
        'varint length',
        checkProperty<BigInt>(
          _b(20402),
          PbtOptions(numTests: 300, seed: _b(20402)),
          (rng) => Gen.integer(_b(0), _b(9999)).sample(rng),
          (seed) {
            final state = [seed.toInt() + 1];
            final value = _u64(state);
            final writer = Writer()..writeVarint(value);
            final want = value == BigInt.zero ? 1 : (value.bitLength + 6) ~/ 7;
            return writer.intoBytes().length == want;
          },
        ),
      );
    });

    test('concatenated messages read back in order', () {
      _check(
        'concat split',
        checkProperty<BigInt>(
          _b(20403),
          PbtOptions(numTests: 300, seed: _b(20403)),
          (rng) => Gen.integer(_b(0), _b(9999)).sample(rng),
          (seed) {
            List<int> message(List<int> state) {
              final writer = Writer();
              final count = _draw(state, 4);
              for (var i = 0; i < count; i++) {
                writer.varint(1 + _draw(state, 20), _b(_draw(state, 1000)));
              }
              return writer.intoBytes();
            }

            final state = [seed.toInt() + 1];
            final a = message(state);
            final b = message(state);
            final joined = _readAll([...a, ...b]);
            final split = [..._readAll(a), ..._readAll(b)];
            if (joined.length != split.length) {
              return false;
            }
            for (var i = 0; i < joined.length; i++) {
              if (joined[i] != split[i]) {
                return false;
              }
            }
            return true;
          },
        ),
      );
    });

    test('tags follow the shift-or formula', () {
      _check(
        'tag formula',
        checkProperty<BigInt>(
          _b(20404),
          PbtOptions(numTests: 300, seed: _b(20404)),
          (rng) => Gen.integer(_b(0), _b(9999)).sample(rng),
          (seed) {
            final state = [seed.toInt() + 1];
            final number = _fieldNumber(state);
            final writer = Writer()..varint(number, BigInt.zero);
            final bytes = writer.intoBytes();
            // Value zero encodes as one trailing byte.
            if (bytes.last != 0) {
              return false;
            }
            final tag = bytes.sublist(0, bytes.length - 1);
            final want = _tagBytes(number, 0);
            if (tag.length != want.length) {
              return false;
            }
            for (var i = 0; i < tag.length; i++) {
              if (tag[i] != want[i]) {
                return false;
              }
            }
            return true;
          },
        ),
      );
    });
  });
}
