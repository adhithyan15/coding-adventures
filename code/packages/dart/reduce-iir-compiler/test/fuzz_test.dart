/// Fuzz campaign for `coding_adventures_reduce_iir_compiler`,
/// using the in-lane `fuzz` package: hostile bytes build source
/// soup (plus valid template worksheets), and the model asserts
/// totality (only [ReduceIirError] and [VmError] escape) and
/// determinism. Fixed seed, so the campaign reproduces exactly.
library;

import 'dart:convert';
import 'dart:typed_data';

import 'package:coding_adventures_reduce_iir_compiler/reduce_iir_compiler.dart';
import 'package:coding_adventures_reduce_vm/reduce_vm.dart';
import 'package:coding_adventures_dynval_runtime/dynval_runtime.dart';
import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:test/test.dart';

int _at(Uint8List input, int k) => input[k % input.length];

String _norm(String s) =>
    s.replaceAll(RegExp('<heap@0x[0-9a-fA-F]+>'), '<heap>');

/// Structural key for a value: immediates by content, heap objects
/// by shape (fresh allocations differ in address run to run).
String _shape(LispyValue v, [int depth = 0]) {
  if (depth > 24) {
    return '(truncated)';
  }
  if (v.isInt()) {
    return 'i:${v.asInt()}';
  }
  if (v.isNil()) {
    return 'nil';
  }
  if (v == LispyValue.trueValue) {
    return '#t';
  }
  if (v == LispyValue.falseValue) {
    return '#f';
  }
  if (v.isSymbol()) {
    return 'sym#${nameOf(v.asSymbol()!)}';
  }
  if (isCons(v)) {
    return '(${_shape(car(v)!, depth + 1)} . ${_shape(cdr(v)!, depth + 1)})';
  }
  if (isString(v)) {
    return 'str#${stringBytes(v)!.length}';
  }
  if (isClosure(v)) {
    return 'clo';
  }
  return 'heap';
}

String _outcome(String source) {
  try {
    return 'ok:${_shape(run(compileSource(source, 'fz')))}';
  } on ReduceIirError catch (e) {
    return _norm('errC:${e.message}');
  } on VmError catch (e) {
    return _norm('errR:$e');
  }
}

const _alphabet = '0123456789+-*/() xyz:=.\n#^;{}<>';

String _source(Uint8List input) {
  if (input.length >= 2 && _at(input, 0) % 4 == 0) {
    // Valid template worksheets for depth: arithmetic, assignment,
    // symbols, groups, and shapes the compiler must reject.
    const templates = [
      '2 + 3;\n',
      'x + y;\n',
      '(2 + 3) * 4;\n',
      'x := 2 + 3;\n',
      '-x;\n',
      '20 / 4;\n',
      '7 / 2;\n',
      'f(x);\n',
      'first(x);\n',
      'x^2;\n',
      'x**2;\n',
      '1.5;\n',
      'x := 3;\nx + 1;\n',
      'x = y;\n',
      'x neq y;\n',
      'x and y;\n',
      'not x;\n',
      '{1, 2};\n',
      'a . {b};\n',
      'h(x) := x + 1;\n',
      'if x > 0 then 1 else 0;\n',
      '<< x := 1; x + 1 >>;\n',
      'x := 6;\nx / 2;\n',
    ];
    final t = templates[_at(input, 1) % templates.length];
    return '$t${' ' * (_at(input, 0) % 3)}';
  }
  final len = input.isEmpty ? 0 : _at(input, 0) % 41;
  final buf = StringBuffer();
  for (var k = 0; k < len; k++) {
    buf.write(_alphabet[_at(input, k + 1) % _alphabet.length]);
  }
  return buf.toString();
}

FuzzOutcome _target(Uint8List input, CoverageBitmap cov) {
  if (input.isEmpty) {
    return const OutcomePass();
  }
  cov.recordEdge(input[0] % 32);
  try {
    final source = _source(input);
    cov.recordEdge(40 + source.length % 32);
    final r1 = _outcome(source);
    cov.recordEdge(80 + r1.length % 32);
    final r2 = _outcome(source);
    if (r1 != r2) {
      return OutcomeCrash('nondeterministic', ['eval', r1, r2]);
    }
    return const OutcomePass();
  } on ReduceIirError {
    // Unreachable: _outcome catches every compiler error already.
    return const OutcomeCrash('model-divergence', ['compiler-escape']);
  } on VmError {
    // Unreachable: _outcome catches every VM error already.
    return const OutcomeCrash('model-divergence', ['vm-escape']);
  } catch (e) {
    return OutcomeCrash(e.runtimeType.toString(), ['fuzz-target']);
  }
}

List<Uint8List> get _corpus => [
      Uint8List(0),
      ...[
        '2 + 3;\n',
        'x + y;\n',
        '(2 + 3) * 4;\n',
        'x := 2 + 3;\n',
        '-x;\n',
        '20 / 4;\n',
        '7 / 2;\n',
        'f(x);\n',
      ].map((s) => Uint8List.fromList(utf8.encode(s))),
      Uint8List.fromList(List<int>.filled(16, 0x00)),
      Uint8List.fromList(List<int>.filled(32, 0xff)),
      Uint8List.fromList(List<int>.generate(48, (i) => (i * 7 + 3) & 0xff)),
    ];

/// Runs the campaign over [_corpus] with [_target].
///
/// The committed test uses the defaults (2,000 iterations, seed
/// 653); longer ad-hoc runs import this file and pass bigger budgets.
FuzzReport runCampaign({int maxIterations = 2000, BigInt? seed}) => fuzzTarget(
      _corpus,
      FuzzOptions(
          maxIterations: maxIterations,
          maxInputLen: 96,
          seed: seed ?? BigInt.from(653)),
      _target,
    );

void main() {
  group('fuzz campaign', () {
    test('bounded run: total, deterministic, consistent', () {
      final report = runCampaign();
      expect(report.crashes, isEmpty,
          reason: report.crashes
              .map((c) =>
                  '${c.signature} ${c.kind} ${c.frames} input=${c.minimalInput}')
              .join('; '));
      expect(report.iterations, greaterThan(100));
      expect(report.totalEdges, greaterThan(5));
    });
  });
}
