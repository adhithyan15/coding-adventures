/// Fuzz tests for `coding_adventures_intel8008assembler`: hostile
/// bytes fail closed with [AssemblerError] only, stay deterministic,
/// and emit in-range bytes.
library;

import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_intel8008assembler/intel8008assembler.dart';
import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';

FuzzOutcome target(Uint8List input, CoverageBitmap cov) {
  final text = utf8.decode(input, allowMalformed: true);
  cov.recordEdge(input.length % 64);
  List<int> bytes;
  try {
    bytes = assemble(text);
  } on AssemblerError catch (e) {
    cov.recordEdge(100 + (e.message.length % 8));
    if (e.message.isEmpty) {
      return const OutcomeCrash('model-divergence', ['error-shape']);
    }
    return const OutcomePass();
  }
  cov.recordEdge(200 + (bytes.length % 16));
  for (final b in bytes) {
    if (b < 0 || b > 255) {
      return const OutcomeCrash('model-divergence', ['byte-range']);
    }
  }
  final again = assemble(text);
  if (again.length != bytes.length) {
    return const OutcomeCrash('model-divergence', ['nondeterministic']);
  }
  for (var i = 0; i < bytes.length; i++) {
    if (again[i] != bytes[i]) {
      return const OutcomeCrash('model-divergence', ['nondeterministic']);
    }
  }
  return const OutcomePass();
}

Future<void> main(List<String> args) async {
  final suite = Suite()
    ..add('fuzz/hostile-bytes-fail-closed', (_) {
      final seeds = [
        Uint8List(0),
        Uint8List.fromList([0]),
        Uint8List.fromList(utf8.encode('HLT\n')),
        Uint8List.fromList(utf8.encode('ORG 0x10\nMVI B, hi(x)\nJMP x\n')),
        Uint8List.fromList(utf8.encode('MVI B, 0xFFFFFFFFFFFFFFFF\n')),
        Uint8List.fromList(utf8.encode('café:\nß\nHİ(x)\n')),
        Uint8List.fromList(utf8.encode('@\$#_`"\'~?;:|&!%^')),
        Uint8List.fromList(List.filled(64, 0xFF)),
        Uint8List.fromList(List.generate(128, (i) => (i * 31 + 7) & 255)),
      ];
      final report = fuzzTarget(
        seeds,
        FuzzOptions(maxIterations: 2000, seed: BigInt.from(22510)),
        target,
      );
      expect(report.crashes.isEmpty).toBeTruthy();
      expect(report.iterations).toEqual(2000);
      return const Pass();
    });
  exitCode = await runMain(suite, args);
}
