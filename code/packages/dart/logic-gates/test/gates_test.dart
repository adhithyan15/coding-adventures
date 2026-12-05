import 'dart:io';

import 'package:coding_adventures_logic_gates/coding_adventures_logic_gates.dart';
import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';

void _expectThrowsArgumentError(void Function() body) {
  try {
    body();
  } on ArgumentError {
    return;
  }
  throw BootstrapAssertionError('expected ArgumentError to be thrown');
}

void registerGatesTests(Suite suite) {
  const pairs = [(0, 0), (0, 1), (1, 0), (1, 1)];

  suite
    ..add('gates/primitive/NOT', (ctx) {
      expect([NOT(0), NOT(1)]).toEqual([1, 0]);
      return const Pass();
    })
    ..add('gates/primitive/two-input-gates', (ctx) {
      expect([for (final pair in pairs) AND(pair.$1, pair.$2)])
          .toEqual([0, 0, 0, 1]);
      expect([for (final pair in pairs) OR(pair.$1, pair.$2)])
          .toEqual([0, 1, 1, 1]);
      expect([for (final pair in pairs) XOR(pair.$1, pair.$2)])
          .toEqual([0, 1, 1, 0]);
      expect([for (final pair in pairs) NAND(pair.$1, pair.$2)])
          .toEqual([1, 1, 1, 0]);
      expect([for (final pair in pairs) NOR(pair.$1, pair.$2)])
          .toEqual([1, 0, 0, 0]);
      expect([for (final pair in pairs) XNOR(pair.$1, pair.$2)])
          .toEqual([1, 0, 0, 1]);
      return const Pass();
    })
    ..add('gates/primitive/invalid-bits-rejected', (ctx) {
      _expectThrowsArgumentError(() => NOT(2));
      for (final gate in [AND, OR, XOR, NAND, NOR, XNOR]) {
        _expectThrowsArgumentError(() => gate(0, -1));
      }
      return const Pass();
    })
    ..add('gates/derived/nand-derivations-equal-primitives', (ctx) {
      for (final bit in [0, 1]) {
        expect(nandNot(bit)).toBe(NOT(bit));
      }
      for (final pair in pairs) {
        expect(nandAnd(pair.$1, pair.$2)).toBe(AND(pair.$1, pair.$2));
        expect(nandOr(pair.$1, pair.$2)).toBe(OR(pair.$1, pair.$2));
        expect(nandXor(pair.$1, pair.$2)).toBe(XOR(pair.$1, pair.$2));
        expect(nandNor(pair.$1, pair.$2)).toBe(NOR(pair.$1, pair.$2));
        expect(nandXnor(pair.$1, pair.$2)).toBe(XNOR(pair.$1, pair.$2));
      }
      return const Pass();
    })
    ..add('gates/derived/multi-input-gates-and-parity', (ctx) {
      expect(andN([1, 1, 1, 1])).toBe(1);
      expect(andN([1, 1, 0, 1])).toBe(0);
      expect(orN([0, 0, 0, 1])).toBe(1);
      expect(xorN([])).toBe(0);
      expect(xorN([1])).toBe(1);
      expect(xorN([1, 1, 1])).toBe(1);
      expect(xorN([1, 1, 0, 0])).toBe(0);
      return const Pass();
    })
    ..add('gates/derived/and-or-require-at-least-two-inputs', (ctx) {
      _expectThrowsArgumentError(() => andN([1]));
      _expectThrowsArgumentError(() => orN([]));
      return const Pass();
    })
    ..add('gates/two-way-mux-and-dmux', (ctx) {
      expect(mux(0, 1, 0)).toBe(0);
      expect(mux(0, 1, 1)).toBe(1);
      expect(dmux(1, 0) == (1, 0)).toBeTruthy();
      expect(dmux(1, 1) == (0, 1)).toBeTruthy();
      expect(dmux(0, 1) == (0, 0)).toBeTruthy();
      return const Pass();
    });
}

Future<void> main(List<String> args) async {
  final suite = Suite();
  registerGatesTests(suite);
  exitCode = await runMain(suite, args);
}
