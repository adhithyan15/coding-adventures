/// Fuzz campaign for `coding_adventures_drat_check`, using the
/// in-lane `fuzz` package: hostile byte strings decode into (formula
/// text, proof text, limits) triples driving [checkDratWithLimits],
/// and the model asserts that only [Rejection] ever escapes, that
/// verdicts are deterministic, and that acceptances are well-formed.
/// Fixed seed, so the campaign reproduces exactly.
///
/// Decoding keeps every accepted variable count small (limits cap at
/// 64 variables), so no input can size the checker tables beyond a
/// few kilobytes; huge-but-parseable counts still flow through the
/// hostile token pool and are rejected at parse time.
library;

import 'dart:convert';
import 'dart:typed_data';

import 'package:coding_adventures_drat_check/drat_check.dart';
import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:test/test.dart';

/// Hostile tokens, spliced into otherwise valid text.
const _tokenPool = [
  'd',
  'D',
  'x',
  '%',
  'c',
  'p',
  'cnf',
  '-0',
  '-00',
  '00',
  '01',
  '+1',
  '+',
  '-',
  '--1',
  '1-',
  '1.0',
  '1e3',
  '0x1',
  '１２',
  '١',
  '9223372036854775807',
  '9223372036854775808',
  '-9223372036854775808',
  '-9223372036854775809',
  '99999999999999999999',
  '18446744073709551615',
  '18446744073709551616',
];

String _decodeText(Uint8List input, int start, int end) =>
    utf8.decode(input.sublist(start, end), allowMalformed: true);

FuzzOutcome _target(Uint8List input, CoverageBitmap cov) {
  try {
    if (input.length < 4) {
      return const OutcomePass();
    }
    final split = input[0] % (input.length + 1);
    var formula = _decodeText(input, 0, split);
    var proof = _decodeText(input, split, input.length);
    cov.recordEdge(input.length % 32);

    // Splice hostile tokens so malformed inputs dominate.
    final pick = input[1] % (_tokenPool.length + 2);
    if (pick < _tokenPool.length) {
      final token = _tokenPool[pick];
      if (input[2] % 2 == 0) {
        formula = '$token $formula';
      } else {
        proof = '$proof $token';
      }
    }
    final maxVars = 1 + (input[2] % 64);
    final maxWork = input[3] % 2000;
    cov.recordEdge(40 + (maxVars % 8));
    cov.recordEdge(50 + (maxWork % 8));

    final limits = Limits(maxVars: maxVars, maxWork: maxWork);
    Object? first;
    try {
      first = checkDratWithLimits(formula, proof, limits);
    } on Rejection catch (e) {
      first = e;
    }
    cov.recordEdge(first is Accepted ? 60 : 61);

    // Determinism: the same input decides the same way twice.
    Object? second;
    try {
      second = checkDratWithLimits(formula, proof, limits);
    } on Rejection catch (e) {
      second = e;
    }
    if (first != second) {
      return const OutcomeCrash('model-divergence', ['determinism']);
    }

    // Acceptances are well-formed: the empty clause is always a
    // lemma, its line exists, and RAT lemmas are a subset.
    if (first is Accepted) {
      if (first.lemmas < 1 ||
          first.emptyClauseLine < 1 ||
          first.ratLemmas > first.lemmas ||
          first.work < 0) {
        return const OutcomeCrash('model-divergence', ['acceptance-shape']);
      }
      cov.recordEdge(70 + (first.lemmas % 8));
    } else if (first is ParseRejection) {
      cov.recordEdge(80);
    } else if (first is NotImplied) {
      cov.recordEdge(81);
    } else if (first is DeleteAbsent) {
      cov.recordEdge(82);
    } else if (first is NoEmptyClause) {
      cov.recordEdge(83);
    } else if (first is ResourceLimit) {
      cov.recordEdge(84);
    }
    return const OutcomePass();
  } catch (e) {
    // Anything but Rejection (caught above, at each call site) is a
    // crash: the kernel must never throw it.
    return OutcomeCrash(e.runtimeType.toString(), ['fuzz-target']);
  }
}

List<Uint8List> get _corpus => [
      Uint8List(0),
      Uint8List.fromList(List<int>.filled(16, 0x00)),
      Uint8List.fromList(List<int>.filled(32, 0xff)),
      Uint8List.fromList(List<int>.generate(48, (i) => (i * 7 + 3) & 0xff)),
      Uint8List.fromList(
          utf8.encode('p cnf 2 4\n1 2 0\n1 -2 0\n-1 2 0\n-1 -2 0\n1 0\n0\n')),
      Uint8List.fromList(utf8.encode('p cnf 1 2\n1 0\n-1 0\n3 1 0\n0\n')),
    ];

/// Runs the campaign over [_corpus] with [_target].
///
/// The committed test uses the defaults (2,000 iterations, seed
/// 625); longer ad-hoc runs import this file and pass bigger budgets.
FuzzReport runCampaign({int maxIterations = 2000, BigInt? seed}) => fuzzTarget(
      _corpus,
      FuzzOptions(
          maxIterations: maxIterations,
          maxInputLen: 128,
          seed: seed ?? BigInt.from(625)),
      _target,
    );

void main() {
  group('fuzz campaign', () {
    test('bounded run: only rejections escape, verdicts deterministic', () {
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
