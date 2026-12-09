/// Fuzz campaign for `coding_adventures_mccarthy_lisp_iir_compiler`,
/// using the in-lane `fuzz` package: hostile bytes build source
/// soup (plus valid template programs), and the model asserts
/// totality (only [CompileError] and [VmError] escape) and
/// determinism. Fixed seed, so the campaign reproduces exactly.
///
/// Runs execute under a small instruction budget: generated
/// recursion can loop, so every run is capped far below
/// [defaultInstructionBudget].
library;

import 'dart:convert';
import 'dart:typed_data';

import 'package:coding_adventures_dynval_runtime/dynval_runtime.dart';
import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_mccarthy_lisp_iir_compiler/mccarthy_lisp_iir_compiler.dart';
import 'package:coding_adventures_mccarthy_lisp_vm/mccarthy_lisp_vm.dart';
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
    return 'ok:${_shape(runWithBudget(compileSource(source, 'fz'), 5000))}';
  } on CompileError catch (e) {
    return _norm('errC:${e.message}');
  } on VmError catch (e) {
    return _norm('errR:$e');
  }
}

const _alphabet = "0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ()- '.\"";

String _source(Uint8List input) {
  if (input.length >= 2 && _at(input, 0) % 4 == 0) {
    // Valid template programs for depth: data, primitives, COND,
    // lambdas, labels, and shapes the compiler must reject.
    const templates = [
      '(CAR \'(A B C))',
      '(CONS \'A \'B)',
      '(ATOM \'X)',
      '(COND ((ATOM \'X) \'A) (\'T \'B))',
      '((LAMBDA (X) X) \'A)',
      '((LABEL FF (LAMBDA (X) X)) \'A)',
      '(QUOTE A B)',
      '((LAMBDA (X X) X) \'A)',
      '(FROBNICATE \'A)',
      '((5) \'A)',
      '(A . B)',
      '\'((A B) C)',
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
  } on CompileError {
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
        "(CAR '(A B C))",
        "(CONS 'A 'B)",
        "((LAMBDA (X) X) 'A)",
        '(ATOM 5)',
        '(COND (T 1))',
      ].map((s) => Uint8List.fromList(utf8.encode(s))),
      Uint8List.fromList(List<int>.filled(16, 0x00)),
      Uint8List.fromList(List<int>.filled(32, 0xff)),
      Uint8List.fromList(List<int>.generate(48, (i) => (i * 7 + 3) & 0xff)),
    ];

/// Runs the campaign over [_corpus] with [_target].
///
/// The committed test uses the defaults (2,000 iterations, seed
/// 660); longer ad-hoc runs import this file and pass bigger budgets.
FuzzReport runCampaign({int maxIterations = 2000, BigInt? seed}) => fuzzTarget(
      _corpus,
      FuzzOptions(
          maxIterations: maxIterations,
          maxInputLen: 96,
          seed: seed ?? BigInt.from(660)),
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
