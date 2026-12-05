/// Differential tests: the solver against exhaustive enumeration
/// (7 tests).
///
/// Formulas are drawn around the 3-SAT phase transition, where random
/// instances are hardest and SAT and UNSAT are roughly equally
/// likely. Every SAT answer's model is re-checked with code that
/// shares nothing with the solver.
library;

import 'package:coding_adventures_cdcl_sat/cdcl_sat.dart';
import 'package:test/test.dart';

import 'common.dart';

void main() {
  test('random formulas agree with brute force', () {
    final rng = Rng(-7046029254386353131); // 0x9E3779B97F4A7C15
    var sat = 0, unsat = 0;
    for (var round = 0; round < 3000; round++) {
      final vars = 1 + rng.below(12);
      final clauses = (vars * (2.0 + 4.0 * (rng.below(100) / 100.0))).toInt();
      final cnf = randomCnf(rng, vars, clauses);
      final s = Solver.fromCnf(cnf);
      final expected = bruteForceSat(cnf, []);
      switch (s.solve()) {
        case SolveResult.Sat:
          expect(expected, isTrue,
              reason:
                  'round $round: solver SAT, brute force UNSAT\n${writeDimacs(cnf)}');
          expect(cnf.isSatisfiedBy(s.model()), isTrue,
              reason: 'round $round: bad model\n${writeDimacs(cnf)}');
          sat += 1;
        case SolveResult.Unsat:
          expect(expected, isFalse,
              reason:
                  'round $round: solver UNSAT, brute force SAT\n${writeDimacs(cnf)}');
          unsat += 1;
        case SolveResult.Unknown:
          fail('no budget was set');
      }
    }
    // Both answers must actually have been exercised.
    expect(sat > 300 && unsat > 300, isTrue, reason: 'sat=$sat unsat=$unsat');
  });

  test('assumptions agree with brute force and cores are sound', () {
    final rng = Rng(-2401053089206439923); // 0xDEADBEEFCAFEF00D
    var cores = 0;
    for (var round = 0; round < 1500; round++) {
      final vars = 2 + rng.below(11);
      final cnf = randomCnf(rng, vars, vars * 3);
      final assumptions = [
        for (var i = 0, n = 1 + rng.below(4); i < n; i++) rng.lit(vars)
      ];
      final s = Solver.fromCnf(cnf);
      final expected = bruteForceSat(cnf, assumptions);
      switch (s.solveWithAssumptions(assumptions)) {
        case SolveResult.Sat:
          expect(expected, isTrue, reason: 'round $round');
          final m = s.model();
          expect(cnf.isSatisfiedBy(m), isTrue);
          expect(assumptions.every((l) => m[l.variable.index] != l.isNegated()),
              isTrue);
        case SolveResult.Unsat:
          expect(expected, isFalse, reason: 'round $round');
          final core = s.failedAssumptions().toList();
          // The core is drawn from the assumptions…
          expect(core.every((l) => assumptions.contains(l)), isTrue,
              reason: 'round $round: $core');
          // …and is itself enough for UNSAT.
          expect(bruteForceSat(cnf, core), isFalse,
              reason: 'round $round: core $core is not UNSAT');
          if (core.isNotEmpty) {
            cores += 1;
          }
        case SolveResult.Unknown:
          fail('no budget was set');
      }
      // The same solver answers the unassumed question correctly
      // afterwards.
      final plain = s.solve();
      expect(plain == SolveResult.Sat, equals(bruteForceSat(cnf, [])),
          reason: 'round $round (no assumptions)');
    }
    expect(cores > 100, isTrue, reason: 'only $cores non-trivial cores');
  });

  test('incremental clause batches agree with brute force', () {
    final rng = Rng(0x0123456789ABCDEF);
    for (var round = 0; round < 300; round++) {
      final vars = 3 + rng.below(10);
      final soFar = Cnf.empty(vars);
      final s = Solver();
      s.reserveVars(vars);
      for (var batch = 0; batch < 8; batch++) {
        final count = 1 + rng.below(vars);
        final more = randomCnf(rng, vars, count);
        for (final c in more.clauses) {
          soFar.addClause(c);
          s.addClause(c);
        }
        final expected = bruteForceSat(soFar, []);
        final got = s.solve();
        expect(got == SolveResult.Sat, equals(expected),
            reason: 'round $round batch $batch');
        if (got == SolveResult.Sat) {
          expect(soFar.isSatisfiedBy(s.model()), isTrue);
        }
        // Probe with a random assumption between batches, as BMC
        // does.
        final a = rng.lit(vars);
        final expectedA = bruteForceSat(soFar, [a]);
        expect(
            s.solveWithAssumptions([a]) == SolveResult.Sat, equals(expectedA));
      }
    }
  });

  test('pigeonhole instances are unsat', () {
    for (var holes = 1; holes <= 7; holes++) {
      final cnf = pigeonhole(holes);
      final s = Solver.fromCnf(cnf);
      expect(s.solve(), equals(SolveResult.Unsat),
          reason: 'PHP(${holes + 1}, $holes)');
    }
  });

  test('pigeonhole with one hole fewer pigeon is sat', () {
    // n pigeons in n holes is satisfiable; check the model is a real
    // placement.
    for (var holes = 1; holes <= 7; holes++) {
      final pigeons = holes;
      Var x(int p, int h) => Var.fromIndex(p * holes + h);
      final cnf = Cnf.empty(pigeons * holes);
      for (var p = 0; p < pigeons; p++) {
        cnf.addClause([for (var h = 0; h < holes; h++) x(p, h).positive()]);
      }
      for (var h = 0; h < holes; h++) {
        for (var p = 0; p < pigeons; p++) {
          for (var q = p + 1; q < pigeons; q++) {
            cnf.addClause([x(p, h).negative(), x(q, h).negative()]);
          }
        }
      }
      final s = Solver.fromCnf(cnf);
      expect(s.solve(), equals(SolveResult.Sat));
      expect(cnf.isSatisfiedBy(s.model()), isTrue);
    }
  });

  test('dimacs round trip preserves the answer', () {
    final rng = Rng(42);
    for (var i = 0; i < 200; i++) {
      final vars = 1 + rng.below(10);
      final cnf = randomCnf(rng, vars, vars * 4);
      final text = writeDimacs(cnf);
      final back = parseDimacs(text);
      expect(back, equals(cnf));
      final a = Solver.fromCnf(cnf).solve();
      final b = Solver.fromCnf(back).solve();
      expect(a, equals(b));
    }
  });

  test('larger random instances are consistent', () {
    // Too big for brute force: check SAT models, and check UNSAT
    // answers are stable under clause reordering (a different
    // search, same formula).
    final rng = Rng(7);
    for (var i = 0; i < 20; i++) {
      const vars = 60;
      final cnf = randomCnf(rng, vars, 255);
      final s = Solver.fromCnf(cnf);
      final r = s.solve();
      if (r == SolveResult.Sat) {
        expect(cnf.isSatisfiedBy(s.model()), isTrue);
      }
      final reversed =
          Cnf(numVars: cnf.numVars, clauses: cnf.clauses.reversed.toList());
      expect(Solver.fromCnf(reversed).solve(), equals(r));
    }
  });
}
