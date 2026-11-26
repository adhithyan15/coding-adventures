/// Hostile-input fuzz campaign for
/// `coding_adventures_javascript_ast`: raw bytes decode and drive
/// [Program.fromJsonString] plus [Expression.fromJson] /
/// [Statement.fromJson] / [Declaration.fromJson] over decoded JSON.
/// Only [AstFormatException] (or dart:convert's [FormatException]
/// for non-JSON bytes) may escape; successful parses re-serialize
/// deterministically. Fixed seed.
library;

import 'dart:convert';
import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_javascript_ast/javascript_ast.dart';
import 'package:test/test.dart';

FuzzOutcome target(Uint8List input, CoverageBitmap cov) {
  final text = utf8.decode(input, allowMalformed: true);
  cov.recordEdge(input.length % 64);
  // 1: whole-program strings.
  try {
    final program = Program.fromJsonString(text);
    cov.recordEdge(200 + (program.body.length % 16));
    if (Program.fromJsonString(program.toJsonString()) != program) {
      return const OutcomeCrash('model-divergence', ['nondeterministic']);
    }
  } on AstFormatException catch (e) {
    cov.recordEdge(100 + (e.message.length % 8));
    if (e.message.isEmpty) {
      return const OutcomeCrash('model-divergence', ['error-shape']);
    }
  } on FormatException {
    return const OutcomePass();
  } catch (e) {
    return OutcomeCrash('unexpected-exception', [e.runtimeType.toString()]);
  }
  // 2: decoded-JSON values through each root (non-JSON bytes skip).
  Object? decoded;
  try {
    decoded = jsonDecode(text);
  } on FormatException {
    return const OutcomePass();
  }
  for (final parse in [
    Expression.fromJson,
    Statement.fromJson,
    Declaration.fromJson,
  ]) {
    try {
      parse(decoded);
    } on AstFormatException {
      // Expected vocabulary.
    } catch (e) {
      return OutcomeCrash('unexpected-exception', [e.runtimeType.toString()]);
    }
  }
  return const OutcomePass();
}

void main() {
  test('fuzz hostile bytes fail closed and stay consistent', () {
    final seeds = [
      Uint8List(0),
      Uint8List.fromList([0]),
      Uint8List.fromList(
          utf8.encode('{"version":"es2025","sourceType":"Script","body":[]}')),
      Uint8List.fromList(utf8.encode(
          '{"type":"BinaryExpression","operator":"+","left":{"type":"Identifier","name":"a"},"right":{"type":"NumericLiteral","value":1,"raw":"1"}}')),
      Uint8List.fromList(utf8.encode(
          '{"type":"Nope","cv":42,"body":null,"value":{},"list":[[[]]]}')),
      Uint8List.fromList(utf8.encode('{"a":' * 40)),
      Uint8List.fromList(List.filled(64, 0xFF)),
      Uint8List.fromList(List.generate(128, (i) => (i * 31 + 7) & 255)),
    ];
    final report = fuzzTarget(
      seeds,
      FuzzOptions(maxIterations: 2000, seed: BigInt.from(9210)),
      target,
    );
    expect(report.crashes, isEmpty,
        reason: report.crashes
            .map((c) => '${c.kind} ${c.frames.join(',')}')
            .join('\n'));
    expect(report.iterations, 2000);
  });
}
