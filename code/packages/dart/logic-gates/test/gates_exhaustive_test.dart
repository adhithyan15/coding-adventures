import 'dart:io';

import 'package:coding_adventures_logic_gates/coding_adventures_logic_gates.dart';
import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';

// Dart ints are 64-bit on the VM; write the extremes without a literal that
// would overflow on the web.
//
// On dart2js ints are JS numbers (`identical(1, 1.0)`): shifts are 32-bit,
// `1.0 is int`, and integral doubles pass as bits. Those cases are VM-only.
final bool isWeb = identical(1, 1.0);
final int int64Min = isWeb ? -4503599627370496 : -(1 << 62) * 2;
final int int64Max = isWeb ? 4503599627370496 : (1 << 62) - 1 + (1 << 62);

final List<int> badValues = [
  for (var v = -1024; v <= 1024; v++)
    if (v != 0 && v != 1) v,
  int64Min,
  int64Max,
  2147483648,
  -2147483648,
];

void registerGatesExhaustiveTests(Suite suite) {
  const pairs = [(0, 0), (0, 1), (1, 0), (1, 1)];

  final binary = <String, (int Function(int, int), List<int>)>{
    'AND': (AND, [0, 0, 0, 1]),
    'OR': (OR, [0, 1, 1, 1]),
    'XOR': (XOR, [0, 1, 1, 0]),
    'NAND': (NAND, [1, 1, 1, 0]),
    'NOR': (NOR, [1, 0, 0, 0]),
    'XNOR': (XNOR, [1, 0, 0, 1]),
    'nandAnd': (nandAnd, [0, 0, 0, 1]),
    'nandOr': (nandOr, [0, 1, 1, 1]),
    'nandXor': (nandXor, [0, 1, 1, 0]),
    'nandNor': (nandNor, [1, 0, 0, 0]),
    'nandXnor': (nandXnor, [1, 0, 0, 1]),
  };
  final unary = <String, (int Function(int), List<int>)>{
    'NOT': (NOT, [1, 0]),
    'nandNot': (nandNot, [1, 0]),
  };
  final direct = <String, int Function(int, int)>{
    'nandAnd': AND,
    'nandOr': OR,
    'nandXor': XOR,
    'nandNor': NOR,
    'nandXnor': XNOR,
  };

  InvalidBitError capture(void Function() body) {
    try {
      body();
    } on InvalidBitError catch (e) {
      return e;
    }
    throw BootstrapAssertionError('expected InvalidBitError');
  }

  binary.forEach((name, spec) {
    suite
      ..add('gates-exhaustive/truth-table/$name', (ctx) {
        final got = [for (final p in pairs) spec.$1(p.$1, p.$2)];
        expect(got).toEqual(spec.$2);
        return const Pass();
      })
      ..add('gates-exhaustive/invalid-bits/$name', (ctx) {
        final gate = spec.$1;
        for (final v in badValues) {
          for (final other in [0, 1]) {
            var e = capture(() => gate(v, other));
            expect(e.name).toBe('a');
            expect(e.invalidValue).toBe(v);
            e = capture(() => gate(other, v));
            expect(e.name).toBe('b');
            expect(e.invalidValue).toBe(v);
          }
          // Both invalid: the FIRST invalid parameter is reported.
          final e = capture(() => gate(v, 2));
          expect(e.name).toBe('a');
          expect(e.invalidValue).toBe(v);
        }
        return const Pass();
      });
  });

  unary.forEach((name, spec) {
    suite
      ..add('gates-exhaustive/truth-table/$name', (ctx) {
        expect([spec.$1(0), spec.$1(1)]).toEqual(spec.$2);
        return const Pass();
      })
      ..add('gates-exhaustive/invalid-bits/$name', (ctx) {
        for (final v in badValues) {
          final e = capture(() => spec.$1(v));
          expect(e.name).toBe('a');
          expect(e.invalidValue).toBe(v);
          expect(e).toBeInstanceOf<ArgumentError>();
        }
        return const Pass();
      });
  });

  suite
    ..add('gates-exhaustive/nand-built-equal-direct', (ctx) {
      expect(nandNot(0)).toBe(NOT(0));
      expect(nandNot(1)).toBe(NOT(1));
      direct.forEach((name, gate) {
        for (final p in pairs) {
          expect(binary[name]!.$1(p.$1, p.$2)).toBe(gate(p.$1, p.$2));
        }
      });
      return const Pass();
    })
    ..add('gates-exhaustive/invalid-bits/nandOr-reports-b', (ctx) {
      final e = capture(() => nandOr(1, 2));
      expect(e.name).toBe('b');
      expect(e.invalidValue).toBe(2);
      return const Pass();
    })
    ..add('gates-exhaustive/all-valid-inputs-return-0-or-1', (ctx) {
      for (final p in pairs) {
        for (final spec in binary.values) {
          final r = spec.$1(p.$1, p.$2);
          expect(r == 0 || r == 1).toBeTruthy();
        }
      }
      for (final spec in unary.values) {
        for (final b in [0, 1]) {
          final r = spec.$1(b);
          expect(r == 0 || r == 1).toBeTruthy();
        }
      }
      return const Pass();
    });

  if (!isWeb) {
    suite.add('gates-exhaustive/dynamic-type-confusion-vm', (ctx) {
      final confused = <Object?>[1.0, 0.0, true, false, '1', null];
      final gates = <String, Function>{
        for (final e in binary.entries) e.key: e.value.$1,
        for (final e in unary.entries) e.key: e.value.$1,
      };
      gates.forEach((name, gate) {
        final arity = unary.containsKey(name) ? 1 : 2;
        for (final bad in confused) {
          for (var position = 0; position < arity; position++) {
            final args = List<Object?>.filled(arity, 1);
            args[position] = bad;
            var threw = false;
            try {
              Function.apply(gate, args);
            } on TypeError {
              threw = true;
            } on ArgumentError {
              threw = true;
            }
            expect(threw).toBeTruthy();
          }
        }
      });
      return const Pass();
    });
  }
}

Future<void> main(List<String> args) async {
  final suite = Suite();
  registerGatesExhaustiveTests(suite);
  exitCode = await runMain(suite, args);
}
