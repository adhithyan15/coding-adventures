/// Port of the reference `cdcl-sat` solver suite (20 tests).
library;

import 'package:coding_adventures_cdcl_sat/cdcl_sat.dart';
import 'package:coding_adventures_drat_check/drat_check.dart' as kernel;
import 'package:test/test.dart';

List<Lit> lits(Solver s, List<int> dimacs) {
  final v = [for (final d in dimacs) Lit.fromDimacs(d)!];
  var max = -1;
  for (final l in v) {
    final i = l.variable.index;
    if (i > max) max = i;
  }
  if (max >= 0) {
    s.reserveVars(max + 1);
  }
  return v;
}

bool add(Solver s, List<int> dimacs) => s.addClause(lits(s, dimacs));

/// Pigeonhole: n+1 pigeons, n holes. Needs real search and learning.
void pigeonhole(Solver s, int holes) {
  final pigeons = holes + 1;
  Var v(int p, int h) => Var.fromIndex(p * holes + h);
  for (var p = 0; p < pigeons; p++) {
    s.addClause([for (var h = 0; h < holes; h++) v(p, h).positive()]);
  }
  for (var h = 0; h < holes; h++) {
    for (var p = 0; p < pigeons; p++) {
      for (var q = p + 1; q < pigeons; q++) {
        s.addClause([v(p, h).negative(), v(q, h).negative()]);
      }
    }
  }
}

/// The clauses a test added, as DIMACS text for the checker.
String dimacsOf(List<List<int>> clauses, int vars) {
  final t = StringBuffer('p cnf $vars ${clauses.length}\n');
  for (final c in clauses) {
    for (final l in c) {
      t.write('$l ');
    }
    t.write('0\n');
  }
  return t.toString();
}

void main() {
  test('empty formula is sat', () {
    var s = Solver();
    expect(s.solve(), equals(SolveResult.Sat));
    expect(s.model(), isEmpty);
    s = Solver();
    s.newVar();
    expect(s.solve(), equals(SolveResult.Sat));
    expect(s.model().length, equals(1));
  });

  test('empty clause is unsat and stays unsat', () {
    final s = Solver();
    expect(s.addClause([]), isFalse);
    expect(s.isOk(), isFalse);
    expect(s.solve(), equals(SolveResult.Unsat));
    expect(add(s, [1]), isFalse);
    expect(s.solve(), equals(SolveResult.Unsat));
    expect(s.model(), isEmpty);
  });

  test('level zero simplification', () {
    final s = Solver();
    expect(add(s, [1, -1, 2]), isTrue); // tautology: dropped
    expect(s.numClauses(), equals(0));
    expect(add(s, [1]), isTrue); // unit
    expect(add(s, [1, 2, 3]), isTrue); // satisfied: dropped
    expect(s.numClauses(), equals(0));
    expect(add(s, [-1, 2, 3]), isTrue); // ¬1 false: becomes (2 ∨ 3)
    expect(s.numClauses(), equals(1));
    expect(add(s, [2, 2, 3]), isTrue); // duplicates collapse
    expect(add(s, [-1]), isFalse); // contradicts the unit
    expect(s.solve(), equals(SolveResult.Unsat));
    expect(s.fixedLiterals(), equals([Lit.fromDimacs(1)!]));
  });

  test('contradicting units through propagation', () {
    final s = Solver();
    expect(add(s, [-1, 2]), isTrue);
    expect(add(s, [-2, 3]), isTrue);
    expect(add(s, [1]), isTrue);
    expect(add(s, [-3]), isFalse);
    expect(s.solve(), equals(SolveResult.Unsat));
  });

  test('simple sat model is correct', () {
    final s = Solver();
    add(s, [1, 2]);
    add(s, [-1, 2]);
    add(s, [-2, 3]);
    expect(s.solve(), equals(SolveResult.Sat));
    final m = s.model();
    expect(m[1] && m[2], isTrue);
    expect(s.modelValue(Var.fromIndex(1)), equals(true));
    expect(s.modelValue(Var.fromIndex(9)), isNull);
  });

  test('all four two variable clauses are unsat', () {
    final s = Solver();
    add(s, [1, 2]);
    add(s, [1, -2]);
    add(s, [-1, 2]);
    add(s, [-1, -2]);
    expect(s.solve(), equals(SolveResult.Unsat));
    expect(s.failedAssumptions(), isEmpty);
    expect(s.stats().conflicts >= 1, isTrue);
  });

  test('assumptions and failed core', () {
    final s = Solver();
    add(s, [-1, 2]); // 1 → 2
    add(s, [-2, 3]); // 2 → 3
    final a = lits(s, [1, -3, 4]);
    expect(s.solveWithAssumptions(a), equals(SolveResult.Unsat));
    final core = s.failedAssumptions().toList();
    expect(core.contains(a[0]) && core.contains(a[1]), isTrue);
    expect(core.contains(a[2]), isFalse, reason: '4 is irrelevant: $core');
    // Without assumptions it is SAT again: nothing was learned as a
    // fact.
    expect(s.solve(), equals(SolveResult.Sat));
    expect(s.failedAssumptions(), isEmpty);
  });

  test('contradictory assumptions', () {
    final s = Solver();
    s.newVar();
    final x = Var.fromIndex(0);
    expect(s.solveWithAssumptions([x.positive(), x.negative()]),
        equals(SolveResult.Unsat));
    expect(s.failedAssumptions(), equals([x.positive(), x.negative()]));
  });

  test('assumption false at level zero', () {
    final s = Solver();
    add(s, [-1]);
    final a = lits(s, [2, 1]);
    expect(s.solveWithAssumptions(a), equals(SolveResult.Unsat));
    expect(s.failedAssumptions(), equals([a[1]]));
  });

  test('repeated assumption already true', () {
    final s = Solver();
    add(s, [-1, 2]);
    final a = lits(s, [1, 2, 1]);
    expect(s.solveWithAssumptions(a), equals(SolveResult.Sat));
    expect(s.model()[0] && s.model()[1], isTrue);
  });

  test('assumptions create missing variables', () {
    final s = Solver();
    final far = Var.fromIndex(5).positive();
    expect(s.solveWithAssumptions([far]), equals(SolveResult.Sat));
    expect(s.numVars(), equals(6));
    expect(s.modelValue(Var.fromIndex(5)), equals(true));
  });

  test('pigeonhole is unsat and exercises learning', () {
    final s = Solver();
    pigeonhole(s, 6);
    expect(s.solve(), equals(SolveResult.Unsat));
    final st = s.stats();
    expect(st.learned > 0 && st.decisions > 0 && st.propagations > 0, isTrue);
  });

  test('conflict budget returns unknown and solver stays usable', () {
    final s = Solver();
    pigeonhole(s, 7);
    s.setConflictBudget(10);
    expect(s.solve(), equals(SolveResult.Unknown));
    expect(s.model(), isEmpty);
    expect(s.solve(), equals(SolveResult.Unknown)); // budget spent
    s.setConflictBudget(null);
    expect(s.solve(), equals(SolveResult.Unsat));
  });

  test('work budget returns unknown and solver stays usable', () {
    final s = Solver();
    pigeonhole(s, 7);
    s.setWorkBudget(1000);
    expect(s.solve(), equals(SolveResult.Unknown));
    expect(s.stats().work >= 1000, isTrue);
    s.setWorkBudget(null);
    expect(s.solve(), equals(SolveResult.Unsat));
    expect(s.stats().work > 1000, isTrue);
  });

  test('reduce db deletes and reuses slots', () {
    // Force very frequent reductions on a hard instance, and check
    // the answer is still right.
    final s = Solver();
    pigeonhole(s, 7);
    s.maxLearnts = 10.0;
    s.numOriginal = 0; // keep solve from raising the limit
    expect(s.solve(), equals(SolveResult.Unsat));
    expect(s.stats().deleted > 0, isTrue, reason: '${s.stats()}');
    expect(s.numLearnts() > 0, isTrue);
  });

  test('reduce db deletions appear in a checked proof', () {
    const holes = 7;
    const pigeons = holes + 1;
    final clauses = <List<int>>[];
    int x(int p, int h) => p * holes + h + 1;
    for (var p = 0; p < pigeons; p++) {
      clauses.add([for (var h = 0; h < holes; h++) x(p, h)]);
    }
    for (var h = 0; h < holes; h++) {
      for (var p = 0; p < pigeons; p++) {
        for (var q = p + 1; q < pigeons; q++) {
          clauses.add([-x(p, h), -x(q, h)]);
        }
      }
    }
    final s = Solver();
    expect(s.enableProof(), isTrue);
    for (final c in clauses) {
      add(s, c);
    }
    s.maxLearnts = 10.0;
    s.numOriginal = 0;
    expect(s.solve(), equals(SolveResult.Unsat));
    final proof = s.proof()!;
    expect(proof.steps.any((st) => st is ProofDelete), isTrue);
    final ok = kernel.checkDrat(
        dimacsOf(clauses, pigeons * holes), proof.toDratText());
    expect(ok.deletions > 0, isTrue);
  });

  test('proof logging switches', () {
    var s = Solver();
    expect(s.proof(), isNull);
    expect(s.takeProof(), isNull);
    add(s, [1, 2]);
    expect(s.enableProof(), isFalse, reason: 'too late: a clause was added');
    expect(s.proof(), isNull);

    s = Solver();
    expect(s.enableProof(), isTrue);
    expect(s.enableProof(), isTrue); // idempotent before any clause
    add(s, [1]);
    add(s, [-1, 2]); // shortened to (2): logged
    final taken = s.takeProof()!;
    expect(
        taken.steps,
        equals([
          ProofAdd([Lit.fromDimacs(2)!])
        ]));
    expect(s.proof()!.steps, equals([]));
    // Empty input clause: the empty clause is logged.
    add(s, []);
    expect(s.proof()!.derivesEmptyClause(), isTrue);
  });

  test('unit conflict while adding is logged', () {
    final clauses = [
      [-1, 2],
      [-2, 3],
      [1],
      [-3]
    ];
    final s = Solver();
    s.enableProof();
    for (final c in clauses) {
      add(s, c);
    }
    expect(s.solve(), equals(SolveResult.Unsat));
    final text = s.proof()!.toDratText();
    kernel.checkDrat(dimacsOf(clauses, 3), text);
  });

  test('activity rescaling preserves behaviour', () {
    final s = Solver();
    pigeonhole(s, 5);
    s.varInc = rescaleLimit / 2.0;
    s.claInc = clauseRescaleLimit / 2.0;
    expect(s.solve(), equals(SolveResult.Unsat));
    expect(s.varInc < rescaleLimit, isTrue);
    expect(s.claInc < clauseRescaleLimit, isTrue);
  });

  test('lbd counts distinct levels', () {
    final s = Solver();
    s.reserveVars(3);
    s.level = [2, 2, 5];
    final c = [
      Var.fromIndex(0).positive(),
      Var.fromIndex(1).positive(),
      Var.fromIndex(2).negative()
    ];
    expect(s.computeLbd(c), equals(2));
  });

  group('doc examples', () {
    test('crate example: parse, solve, verify the model', () {
      // (x1 ∨ x2) ∧ (¬x1 ∨ x2) ∧ (¬x2 ∨ x3)
      final cnf = parseDimacs('p cnf 3 3\n1 2 0\n-1 2 0\n-2 3 0\n');
      final solver = Solver.fromCnf(cnf);
      expect(solver.solve(), equals(SolveResult.Sat));
      expect(cnf.isSatisfiedBy(solver.model()), isTrue);
    });

    test('solver example: sat, then unsat under assumptions', () {
      final s = Solver();
      final a = s.newVar();
      final b = s.newVar();
      s.addClause([a.positive(), b.positive()]); //  a ∨ b
      s.addClause([a.negative()]); // ¬a
      expect(s.solve(), equals(SolveResult.Sat));
      expect(s.modelValue(b), equals(true));

      // Under the assumption ¬b the formula is UNSAT, and ¬b is to
      // blame.
      expect(s.solveWithAssumptions([b.negative()]), equals(SolveResult.Unsat));
      expect(s.failedAssumptions(), equals([b.negative()]));
    });

    test('enable proof example: the empty clause for x and not x', () {
      final s = Solver();
      expect(s.enableProof(), isTrue);
      final x = Var.fromIndex(0);
      s.addClause([x.positive()]);
      s.addClause([x.negative()]);
      expect(s.solve(), equals(SolveResult.Unsat));
      expect(s.proof()!.toDratText(), equals('0\n'));
    });
  });
}
