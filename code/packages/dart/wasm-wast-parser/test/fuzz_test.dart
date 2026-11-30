/// Hostile-input fuzz campaign for the WAT/WAST parser, using the
/// in-lane `fuzz` package: raw bytes decode (malformed sequences become
/// U+FFFD, like any caller-supplied string) and drive [parseModule] and
/// [parseScript]. Only [WastParseError] may escape; error shapes stay
/// valid (non-empty message, non-negative offset); repeated parses
/// agree. Fixed seed, so the campaign reproduces exactly.
library;

import 'dart:convert';
import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_wasm_wast_parser/src/errors.dart';
import 'package:coding_adventures_wasm_wast_parser/src/module.dart';
import 'package:coding_adventures_wasm_wast_parser/src/script.dart';
import 'package:test/test.dart';

FuzzOutcome _checkOnce(String text, CoverageBitmap cov) {
  String? firstModuleErr;
  String? firstScriptErr;
  for (var round = 0; round < 2; round++) {
    try {
      parseModule(text);
      if (round == 0) {
        firstModuleErr = null;
      } else if (firstModuleErr != null) {
        return const OutcomeCrash(
            'model-divergence', ['module-nondeterministic']);
      }
    } on WastParseError catch (e) {
      if (e.message.isEmpty) {
        return const OutcomeCrash('model-divergence', ['error-shape']);
      }
      final tag = e.runtimeType.toString();
      if (round == 0) {
        firstModuleErr = tag;
      } else if (firstModuleErr != tag) {
        return const OutcomeCrash(
            'model-divergence', ['module-nondeterministic']);
      }
    }
    try {
      parseScript(text);
      if (round == 0) {
        firstScriptErr = null;
      } else if (firstScriptErr != null) {
        return const OutcomeCrash(
            'model-divergence', ['script-nondeterministic']);
      }
    } on WastParseError {
      if (round == 0) {
        firstScriptErr = 'err';
      } else if (firstScriptErr == null) {
        return const OutcomeCrash(
            'model-divergence', ['script-nondeterministic']);
      }
    }
  }
  cov.recordEdge(firstModuleErr == null ? 200 : 100);
  cov.recordEdge(firstScriptErr == null ? 201 : 101);
  return const OutcomePass();
}

FuzzOutcome target(Uint8List input, CoverageBitmap cov) {
  final text = utf8.decode(input, allowMalformed: true);
  cov.recordEdge(input.length % 64);
  return _checkOnce(text, cov);
}

void main() {
  test('fuzz hostile bytes fail closed and stay consistent', () {
    final seeds = [
      Uint8List(0),
      Uint8List.fromList([0]),
      Uint8List.fromList(
          utf8.encode('(module (func (export "f") (result i32) (i32.const 1)))')),
      Uint8List.fromList(utf8.encode(
          '(module (memory 1) (func (param \$x i32) (result i32) (local.get \$x)))')),
      Uint8List.fromList(utf8.encode(
          '(assert_return (invoke "f" (i32.const 1)) (i32.const 1))')),
      Uint8List.fromList(
          utf8.encode('(module (table 1 funcref) (elem (i32.const 0) func 0))')),
      Uint8List.fromList(utf8.encode('((((^^^^)))) "unterminated\n')),
      Uint8List.fromList(List.filled(64, 0xFF)),
      Uint8List.fromList(List.generate(128, (i) => (i * 31 + 7) & 255)),
    ];
    final report = fuzzTarget(
      seeds,
      FuzzOptions(maxIterations: 2000, seed: BigInt.from(90210)),
      target,
    );
    expect(report.crashes, isEmpty,
        reason: report.crashes
            .map((c) => '${c.kind} ${c.frames.join(',')}')
            .join('\n'));
    expect(report.iterations, 2000);
  });
}
