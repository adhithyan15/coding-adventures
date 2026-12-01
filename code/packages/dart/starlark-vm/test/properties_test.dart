/// Property tests: closed failure vocabulary, determinism, float
/// round-trip, and sort order — all with fixed seeds.
library;

import 'dart:typed_data';

import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:coding_adventures_starlark_vm/starlark_vm.dart';
import 'package:test/test.dart';

void check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

Gen<String> hostileText(int minLen, int maxLen) {
  const pieces = [
    '0',
    '1',
    '7',
    '42',
    'ff',
    'FF',
    'z',
    '+',
    '-',
    '.',
    'e',
    'E',
    'inf',
    'INF',
    'nan',
    'NaN',
    'infinity',
    ' ',
    '\t',
    '\n',
    '_',
    'x',
    'n',
    'a',
    '(',
    ')',
    'é',
    '５',
    '\u00a0',
    '\u2003',
  ];
  return Gen.list(
          minLen, maxLen, Gen.oneOf([for (final p in pieces) Gen.constant(p)]))
      .map((parts) => parts.join());
}

Gen<StarlarkValue> hostileScalar() {
  return Gen.oneOf([
    Gen.integer(BigInt.from(-1000), BigInt.from(1000))
        .map((i) => StarlarkInt(i.toInt())),
    hostileText(0, 12).map((s) => StarlarkString(s)),
    Gen.boolean().map((b) => StarlarkBool(b)),
    Gen.constant(const StarlarkNone()),
  ]);
}

String fingerprint(StarlarkValue v) => v.toDisplayString();

String runToString(String name, List<StarlarkValue> args) {
  try {
    return 'ok:${fingerprint(callBuiltin(name, args))}';
  } on StarlarkError catch (e) {
    return 'err:$e';
  } on RangeError catch (e) {
    return 'range:$e';
  }
}

void main() {
  group('properties', () {
    test('builtins fail closed with engine errors only', () {
      const names = [
        'type',
        'bool',
        'int',
        'float',
        'str',
        'len',
        'list',
        'dict',
        'tuple',
        'range',
        'sorted',
        'reversed',
        'enumerate',
        'zip',
        'min',
        'max',
        'abs',
        'all',
        'any',
        'repr',
        'print',
        'nosuchbuiltin',
        '',
      ];
      check(
        'closed-vocabulary',
        checkProperty<(String, List<StarlarkValue>)>(
          BigInt.from(41111),
          PbtOptions(numTests: 600, seed: BigInt.from(41111)),
          (rng) => (
            names[(Gen.u8().sample(rng)) % names.length],
            Gen.list(0, 3, hostileScalar()).sample(rng),
          ),
          (input) {
            // Only StarlarkError/RangeError may escape; anything else
            // becomes a property-panic failure.
            runToString(input.$1, input.$2);
            return true;
          },
        ),
      );
    });

    test('builtins are deterministic', () {
      const names = ['int', 'float', 'str', 'len', 'sorted', 'min', 'max'];
      check(
        'deterministic',
        checkProperty<(String, List<StarlarkValue>)>(
          BigInt.from(41112),
          PbtOptions(numTests: 400, seed: BigInt.from(41112)),
          (rng) => (
            names[(Gen.u8().sample(rng)) % names.length],
            Gen.list(0, 3, hostileScalar()).sample(rng),
          ),
          (input) {
            final first = runToString(input.$1, input.$2);
            final second = runToString(input.$1, input.$2);
            return first == second;
          },
        ),
      );
    });

    test('float display round-trips', () {
      check(
        'display-round-trip',
        checkProperty<BigInt>(
          BigInt.from(41113),
          PbtOptions(numTests: 500, seed: BigInt.from(41113)),
          (rng) => Gen.u64().sample(rng),
          (bits) {
            final lo = (bits & BigInt.from(0xffffffff)).toInt();
            final hi = ((bits >> 32) & BigInt.from(0xffffffff)).toInt();
            final f = (ByteData(8)
                  ..setUint32(0, hi)
                  ..setUint32(4, lo))
                .getFloat64(0);
            if (!f.isFinite) return true;
            final s = StarlarkFloat(f).toDisplayString();
            final back = double.parse(s);
            final b1 = ByteData(8)..setFloat64(0, f);
            final b2 = ByteData(8)..setFloat64(0, back);
            return b1.getUint64(0) == b2.getUint64(0);
          },
        ),
      );
    });

    test('sorted orders homogeneous inputs', () {
      check(
        'sorted-order',
        checkProperty<List<StarlarkValue>>(
          BigInt.from(41114),
          PbtOptions(numTests: 300, seed: BigInt.from(41114)),
          (rng) => Gen.list(
              0,
              12,
              Gen.integer(BigInt.from(-1000), BigInt.from(1000))
                  .map((i) => StarlarkInt(i.toInt()))).sample(rng),
          (items) {
            final out =
                callBuiltin('sorted', [StarlarkList(items)]) as StarlarkList;
            if (out.items.length != items.length) return false;
            for (var i = 1; i < out.items.length; i++) {
              final a = (out.items[i - 1] as StarlarkInt).value;
              final b = (out.items[i] as StarlarkInt).value;
              if (a > b) return false;
            }
            final rev = callBuiltin(
                    'sorted', [StarlarkList(items), const StarlarkBool(true)])
                as StarlarkList;
            for (var i = 1; i < rev.items.length; i++) {
              final a = (rev.items[i - 1] as StarlarkInt).value;
              final b = (rev.items[i] as StarlarkInt).value;
              if (a < b) return false;
            }
            return true;
          },
        ),
      );
    });

    test('valid programs produce values', () {
      expect(callBuiltin('int', [const StarlarkString('42')]),
          const StarlarkInt(42));
      expect(callBuiltin('float', [const StarlarkString('3.14')]),
          const StarlarkFloat(3.14));
      expect(callBuiltin('str', [const StarlarkFloat(0.5)]),
          const StarlarkString('0.5'));
      expect(
          callBuiltin('range', [
            const StarlarkInt(0),
            const StarlarkInt(3),
            const StarlarkInt(1)
          ]),
          StarlarkList([
            const StarlarkInt(0),
            const StarlarkInt(1),
            const StarlarkInt(2)
          ]));
    });
  });
}
