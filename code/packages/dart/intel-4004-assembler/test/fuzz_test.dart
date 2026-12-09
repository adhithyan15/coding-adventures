/// Fuzz campaign for `coding_adventures_intel_4004_assembler` over
/// the in-lane `fuzz` package: hostile byte blobs shaped into
/// programs must only ever fail as [AssemblerError] or the
/// documented panic-parity [StateError], and must stay
/// deterministic.
library;

import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_intel_4004_assembler/intel_4004_assembler.dart';
import 'package:test/test.dart';

// Valid fragments plus hostile scalars (never unassigned Cn),
// so inputs mix real instructions with garbage.
const _table = [
  0x4E,
  0x4F,
  0x50,
  0x20,
  0x0A,
  0x2C,
  0x3A,
  0x3B,
  0x52,
  0x50,
  0x30,
  0x78,
  0x2B,
  0x4A,
  0x43,
  0x4E,
  0x00,
  0x01,
  0x7F,
  0x80,
  0xA0,
  0xAD,
  0x22,
  0x5C,
  0x0D,
  0x09,
  0x131,
  0xDF,
  0x149,
  0xFB01,
  0x2028,
  0xFEFF,
  0x2603,
  0x10348,
  0xFFFE,
];

String _program(Uint8List input, int Function() byte) {
  final codes = <int>[];
  final len = 1 + byte() % 220;
  for (var i = 0; i < len; i++) {
    codes.add(_table[byte() % _table.length]);
  }
  return String.fromCharCodes(codes);
}

String _outcome(String source) {
  try {
    return 'OK:${assemble(source).join(',')}';
  } on AssemblerError catch (error) {
    return 'ERR:${error.message}';
  } on StateError {
    return 'PANIC';
  }
}

FuzzOutcome _target(Uint8List input, CoverageBitmap cov) {
  if (input.isEmpty) {
    return const OutcomePass();
  }
  cov.recordEdge(input[0] % 32);
  var cursor = 0;
  int byte() => input[(cursor++) % input.length];
  final source = _program(input, byte);
  final first = _outcome(source);
  cov.recordEdge(first.length % 32);
  if (first != _outcome(source)) {
    return const OutcomeCrash('nondeterministic', ['run']);
  }
  return const OutcomePass();
}

void main() {
  group('fuzz', () {
    test('hostile blobs stay in declared channels and deterministic', () {
      final report = fuzzTarget(
        [
          Uint8List.fromList([0, 1, 2, 3, 4, 5]),
          Uint8List.fromList('NOP\nORG 4\nJCN 0, 8\nHLT'.codeUnits),
          Uint8List.fromList(List.filled(40, 0x4E)),
          Uint8List.fromList([255, 0, 127, 34, 92, 10, 200, 40]),
        ],
        FuzzOptions(maxIterations: 600, seed: BigInt.from(20307)),
        _target,
      );
      expect(
        report.crashes,
        isEmpty,
        reason: 'crashes: ${report.crashes.map((c) => c.signature).join(',')}',
      );
      expect(report.totalEdges, greaterThan(0));
    });
  });
}
