/// Fuzz campaign for `coding_adventures_cdcl_sat`, using the
/// in-lane `fuzz` package: hostile byte strings decode into (DIMACS
/// text, proof flag, budgets) triples driving parse and solve, and
/// the model asserts that only [DimacsError] ever escapes the reader,
/// that solving never throws, that SAT models verify, and that every
/// verdict is deterministic. Fixed seed, so the campaign reproduces
/// exactly.
///
/// Decoding keeps every variable count small (at most 16 variables),
/// so no input can size the solver tables beyond a few kilobytes;
/// huge-but-parseable counts still flow through the hostile token
/// pool and are rejected at parse time.
library;

import 'dart:convert';
import 'dart:typed_data';

import 'package:coding_adventures_cdcl_sat/cdcl_sat.dart';
import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:test/test.dart';

/// Hostile tokens, spliced into otherwise valid text.
const _tokenPool = [
  'x',
  '%',
  'c',
  'p',
  'cnf',
  '+1',
  '+0',
  '-0',
  '-00',
  '00',
  '01',
  '-01',
  '007',
  '1-',
  '--1',
  '1.0',
  '1e3',
  '0x1',
  '１２',
  '١',
  '9223372036854775807',
  '9223372036854775808',
  '-9223372036854775808',
  '99999999999999999999',
  '18446744073709551615',
  '18446744073709551616',
];

FuzzOutcome _target(Uint8List input, CoverageBitmap cov) {
  try {
    if (input.length < 6) {
      return const OutcomePass();
    }
    // Small structured formula from the bytes, then hostile
    // splices: comments, truncation, token injection.
    final nvars = 1 + (input[0] % 8);
    final nclauses = input[1] % 10;
    final lines = ['p cnf $nvars $nclauses'];
    var k = 2;
    for (var i = 0; i < nclauses && k < input.length; i++) {
      final w = input[k] % 4;
      k += 1;
      final toks = <String>[];
      for (var j = 0; j < w && k < input.length; j++, k++) {
        final v = 1 + (input[k] % nvars);
        toks.add(input[k] & 0x80 == 0 ? '$v' : '${-v}');
      }
      toks.add('0');
      lines.add(toks.join(' '));
    }
    if (input[2] % 3 == 0 && lines.length > 1) {
      lines.insert(1 + (input[3] % (lines.length - 1)),
          input[4] % 2 == 0 ? 'c fuzz' : '%');
    }
    if (input[3] % 4 == 0 && lines.length > 1) {
      lines.removeRange(1 + (input[4] % (lines.length - 1)), lines.length);
    }
    if (input[4] % 2 == 0) {
      lines.add(_tokenPool[input[5] % _tokenPool.length]);
    }
    var text = lines.join('\n');
    if (input[5] % 2 == 0) {
      text += '\n';
    }
    final withProof = input[0] & 1 == 1;
    final conflictBudget = input[1] % 3 == 0 ? null : input[2] % 200;
    final workBudget = input[3] % 3 == 0 ? null : input[4] % 2000;
    cov.recordEdge(nvars);
    cov.recordEdge(20 + (withProof ? 1 : 0));

    Cnf? cnf;
    try {
      cnf = parseDimacs(text);
    } on DimacsError {
      cov.recordEdge(30);
      return const OutcomePass();
    }
    cov.recordEdge(31 + (cnf.clauses.length % 8));

    final s = withProof ? Solver.fromCnfWithProof(cnf) : Solver.fromCnf(cnf);
    s.setConflictBudget(conflictBudget);
    s.setWorkBudget(workBudget);
    final r = s.solve();
    final first = (
      r,
      [for (final b in s.model()) b],
      s.proof()?.toDratText() ?? '',
    );
    if (r == SolveResult.Sat && !cnf.isSatisfiedBy(s.model())) {
      return const OutcomeCrash('model-divergence', ['bad-model']);
    }
    cov.recordEdge(41 + first.$1.index);

    // Determinism: the same input decides the same way twice.
    final s2 = withProof ? Solver.fromCnfWithProof(cnf) : Solver.fromCnf(cnf);
    s2.setConflictBudget(conflictBudget);
    s2.setWorkBudget(workBudget);
    final r2 = s2.solve();
    final second = (
      r2,
      [for (final b in s2.model()) b],
      s2.proof()?.toDratText() ?? '',
    );
    if (first.$1 != second.$1 ||
        first.$3 != second.$3 ||
        first.$2.length != second.$2.length) {
      return const OutcomeCrash('model-divergence', ['determinism']);
    }
    for (var i = 0; i < first.$2.length; i++) {
      if (first.$2[i] != second.$2[i]) {
        return const OutcomeCrash('model-divergence', ['determinism']);
      }
    }
    return const OutcomePass();
  } catch (e) {
    // Anything but DimacsError (caught above, at the call site) is a
    // crash: the reader and solver must never throw it.
    return OutcomeCrash(e.runtimeType.toString(), ['fuzz-target']);
  }
}

List<Uint8List> get _corpus => [
      Uint8List(0),
      Uint8List.fromList(List<int>.filled(16, 0x00)),
      Uint8List.fromList(List<int>.filled(32, 0xff)),
      Uint8List.fromList(List<int>.generate(48, (i) => (i * 7 + 3) & 0xff)),
      Uint8List.fromList(utf8.encode('p cnf 2 4\n1 2 0\n1 -2 0\n')),
      Uint8List.fromList(utf8.encode('p cnf 1 2\n1 0\n-1 0\n')),
    ];

/// Runs the campaign over [_corpus] with [_target].
///
/// The committed test uses the defaults (2,000 iterations, seed
/// 626); longer ad-hoc runs import this file and pass bigger budgets.
FuzzReport runCampaign({int maxIterations = 2000, BigInt? seed}) => fuzzTarget(
      _corpus,
      FuzzOptions(
          maxIterations: maxIterations,
          maxInputLen: 128,
          seed: seed ?? BigInt.from(626)),
      _target,
    );

void main() {
  group('fuzz campaign', () {
    test('bounded run: only DimacsError escapes, verdicts deterministic', () {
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
