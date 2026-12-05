/// Fuzz campaign for `coding_adventures_smt_lib_format`, using
/// the in-lane `fuzz` package: hostile byte strings decode into
/// SMT-LIB texts driving [read], and the model asserts that only
/// [SmtLibError] ever escapes, and that accepted programs re-print
/// and re-parse identically. Fixed seed, so the campaign reproduces
/// exactly.
library;

import 'dart:convert';
import 'dart:typed_data';

import 'package:coding_adventures_constraint_instructions/constraint_instructions.dart';
import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_smt_lib_format/smt_lib_format.dart';
import 'package:test/test.dart';

/// Hostile fragments, spliced into decoded text.
const _fragments = [
  '(assert (/ 1 0))',
  '(assert (/ 0 0))',
  '(assert (/ -170141183460469231731687303715884105728 1))',
  '(assert (- -170141183460469231731687303715884105728))',
  '(assert (* (- -170141183460469231731687303715884105728) x))',
  '(assert (>= x 1.999999999999999999999999999999999999999))',
  '(assert (>= x 99999999999999999999999999999999999999999.0))',
  '((((((((((assert true))))))))))',
  '(echo "unterminated',
  r'(echo "bad \q")',
  '(echo "trailing \\',
  '(echo "a""b")',
  '(set-option :seed 170141183460469231731687303715884105727)',
  '(set-option :seed 9223372036854775808)',
  '(set-option :seed 1.5)',
  '(declare-const v (_ BitVec 4294967296))',
  '(declare-const v (_ BitVec -1))',
  '(declare-const v (_))',
  '(declare-const a (Array Int))',
  '(check-sat oops)',
  '(do-magic)',
  '(assert (forall x x))',
  '(assert (forall ((x Int) (y Int)) x))',
  '(assert (* x y))',
  '(assert (/ x 2))',
  '(assert "str")',
  '(assert :kw)',
  '(assert ())',
  '()',
  '(5 x)',
  'lone-atom',
  '(set-logic UNKNOWN)',
  '(set-logic)',
  '(pop)',
  '(push 99999)',
  '(push -1)',
  '(declare-const and Int)',
  '(declare-const 123 Int)',
  '(declare-fun f Int Int)',
  '; comment only\n',
  '(\n"\n)',
  'héllo 世界 🦀',
  '(assert (= + -))',
  '(assert (!= a b))',
  '(exit)(set-info :a b)',
];

FuzzOutcome _target(Uint8List input, CoverageBitmap cov) {
  try {
    if (input.length < 2) {
      return const OutcomePass();
    }
    // Two decodings: Latin-1 soup (multi-byte UTF-8, exercising
    // byte offsets) and lossy UTF-8. Both are surrogate-free, so
    // the lone-surrogate guard never fires here (it has its own
    // edge test).
    final String text;
    if (input[0] & 1 == 0) {
      text = String.fromCharCodes(input.sublist(1));
    } else {
      text = utf8.decode(input.sublist(1), allowMalformed: true);
    }
    final spliced = input[1] % 3 == 0
        ? '$text\n${_fragments[input.length % _fragments.length]}'
        : text;
    cov.recordEdge(spliced.length % 32);

    Program? prog;
    try {
      prog = read(spliced);
    } on SmtLibError {
      cov.recordEdge(40);
      return const OutcomePass();
    }
    cov.recordEdge(42 + (prog.length % 8));

    // Accepted programs re-print and re-parse identically.
    final printed = write(prog);
    final again = read(printed);
    if (again != prog) {
      return const OutcomeCrash('model-divergence', ['round-trip']);
    }
    if (write(read(printed)) != printed) {
      return const OutcomeCrash('model-divergence', ['print-determinism']);
    }
    return const OutcomePass();
  } catch (e) {
    return OutcomeCrash(e.runtimeType.toString(), ['fuzz-target']);
  }
}

List<Uint8List> get _corpus => [
      Uint8List(0),
      Uint8List.fromList(List<int>.filled(16, 0x00)),
      Uint8List.fromList(List<int>.filled(32, 0xff)),
      Uint8List.fromList(List<int>.generate(48, (i) => (i * 7 + 3) & 0xff)),
      Uint8List.fromList(utf8.encode('(check-sat)\n(assert (>= x 0))\n')),
      Uint8List.fromList(utf8.encode('(echo "hi")')),
    ];

/// Runs the campaign over [_corpus] with [_target].
///
/// The committed test uses the defaults (2,000 iterations, seed
/// 631); longer ad-hoc runs import this file and pass bigger budgets.
FuzzReport runCampaign({int maxIterations = 2000, BigInt? seed}) => fuzzTarget(
      _corpus,
      FuzzOptions(
          maxIterations: maxIterations,
          maxInputLen: 128,
          seed: seed ?? BigInt.from(631)),
      _target,
    );

void main() {
  group('fuzz campaign', () {
    test('bounded run: only smt errors, round trips hold', () {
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
