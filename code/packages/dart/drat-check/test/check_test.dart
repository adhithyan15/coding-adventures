/// Port of the reference `drat-check` checker suite (10 tests).
library;

import 'package:coding_adventures_drat_check/drat_check.dart';
import 'package:test/test.dart';

/// Unlimited work for tests (int64 max; behaviorally identical to
/// u64::MAX here since real work counts stay tiny).
const int unlimited = 0x7FFFFFFFFFFFFFFF;

/// DIMACS integers to literal codes.
List<int> c(List<int> dimacs) => [
      for (final x in dimacs) ((x.abs() - 1) << 1) | (x < 0 ? 1 : 0),
    ];

Step add(List<int> dimacs) =>
    Step(kind: StepKind.add, lits: c(dimacs), line: 0);

Step del(List<int> dimacs) =>
    Step(kind: StepKind.delete, lits: c(dimacs), line: 0);

void main() {
  test('rup example', () {
    // (a ∨ b) ∧ (¬b ∨ c) ∧ (¬a ∨ c) ⊨ c by RUP.
    final db = Database(3, unlimited);
    for (final cl in [
      [1, 2],
      [-2, 3],
      [-1, 3]
    ]) {
      db.add(c(cl));
    }
    expect(db.isRup(c([3])), isTrue);
    expect(db.isRup(c([-3])), isFalse);
    expect(db.isRup(c([1])), isFalse);
    // Checks leave nothing assigned behind.
    expect(db.value.every((v) => v == 0), isTrue);
  });

  test('rat example', () {
    final db = Database(2, unlimited);
    db.add(c([-1, 2]));
    expect(db.isRup(c([1])), isFalse);
    expect(db.isRat(c([1])), isFalse);
    db.add(c([2]));
    expect(db.isRat(c([1])), isTrue);
    expect(db.isRat([]), isFalse);
  });

  test('tautologies and repeated literals are rup', () {
    final db = Database(2, unlimited);
    expect(db.isRup(c([1, -1])), isTrue);
    db.add(c([1, 2]));
    expect(db.isRup(c([1, 1, 2])), isTrue);
  });

  test('units and empty clauses in the database', () {
    final db = Database(2, unlimited);
    db.add(c([1]));
    db.add(c([-1]));
    expect(db.isRup([]), isTrue); // the two units clash
    expect(db.delete(c([-1])), isTrue);
    expect(db.isRup([]), isFalse);
    db.add([]);
    expect(db.isRup(c([2])), isTrue);
    expect(db.delete([]), isTrue);
    expect(db.delete([]), isFalse);
    expect(db.isRup(c([2])), isFalse);
  });

  test('deletion matches sets and removes one copy', () {
    final db = Database(3, unlimited);
    db.add(c([1, 2, 3]));
    db.add(c([3, 2, 1]));
    expect(db.delete(c([2, 3, 1, 1])), isTrue);
    expect(db.delete(c([1, 2, 3])), isTrue);
    expect(db.delete(c([1, 2, 3])), isFalse);
    expect(db.delete(c([1, 2])), isFalse);
  });

  test('deleted clauses stop propagating', () {
    final db = Database(2, unlimited);
    db.add(c([1, 2]));
    db.add(c([1, -2]));
    expect(db.isRup(c([1])), isTrue);
    expect(db.delete(c([1, -2])), isTrue);
    expect(db.isRup(c([1])), isFalse);
    expect(db.isRup(c([1])), isFalse); // the stale watch was dropped
  });

  test('refutes and counts', () {
    // (1 ∨ 2)(1 ∨ ¬2)(¬1 ∨ 2)(¬1 ∨ ¬2): learn (1), then the empty clause.
    final f = [
      c([1, 2]),
      c([1, -2]),
      c([-1, 2]),
      c([-1, -2])
    ];
    final proof = [
      add([1]),
      del([1, 2]),
      add([]),
      add([5])
    ];
    expect(
        runCheck(2, f, proof, unlimited),
        equals(const OutcomeRefuted(
            step: 2, lemmas: 2, ratLemmas: 0, deletions: 1, work: 16)));
  });

  test('rejections', () {
    final f = [
      c([1, 2]),
      c([-1, 2])
    ];
    // (x1) would pass: it is RAT, because its only resolvent (x1 ∨ x2) is
    // already a clause. (¬x2) is neither RUP nor RAT.
    expect(
        runCheck(
            2,
            f,
            [
              add([-2])
            ],
            unlimited),
        equals(const OutcomeNotImplied(step: 0)));
    expect(
        runCheck(
            2,
            f,
            [
              add([2]),
              add([])
            ],
            unlimited),
        equals(const OutcomeNotImplied(step: 1)));
    expect(
        runCheck(
            2,
            f,
            [
              del([1, -2])
            ],
            unlimited),
        equals(const OutcomeDeleteAbsent(step: 0)));
    expect(
        runCheck(
            2,
            f,
            [
              add([2])
            ],
            unlimited),
        equals(const OutcomeNoEmptyClause()));
  });

  test('running out of work rejects and never accepts', () {
    final f = [
      c([1, 2]),
      c([1, -2]),
      c([-1, 2]),
      c([-1, -2])
    ];
    final proof = [
      add([1]),
      add([])
    ];
    // The full budget accepts; the exact cost reproduces it.
    final full = runCheck(2, f, proof, unlimited);
    if (full is! OutcomeRefuted) {
      fail('expected refutation, got $full');
    }
    final work = full.work;
    expect(
        runCheck(2, f, proof, work), equals(runCheck(2, f, proof, unlimited)));
    // Any less and the same valid proof is rejected, never accepted.
    for (var budget = 0; budget < work; budget++) {
      expect(runCheck(2, f, proof, budget), isA<OutcomeResourceLimit>(),
          reason: 'budget $budget');
    }
    // A RAT step charges its partner scan.
    final f2 = [
      c([-1, 2]),
      c([2])
    ];
    expect(
        runCheck(
            2,
            f2,
            [
              add([1])
            ],
            1),
        equals(const OutcomeResourceLimit(step: 0)));
    expect(
        runCheck(
            2,
            f2,
            [
              add([1])
            ],
            unlimited),
        equals(const OutcomeNoEmptyClause()));
  });

  test('accepts rat extension', () {
    // A fresh variable x3 defined as ¬x1 by RAT steps (extended
    // resolution), then a refutation that does not need it.
    final f = [
      c([1]),
      c([-1])
    ];
    final proof = [
      add([3, 1]),
      add([-3, -1]),
      add([])
    ];
    expect(
        runCheck(3, f, proof, unlimited),
        equals(const OutcomeRefuted(
            step: 2, lemmas: 3, ratLemmas: 0, deletions: 0, work: 10)));
    final f2 = [
      c([1, 2])
    ];
    final proof2 = [
      add([3, 1]),
      add([-3, -1])
    ];
    expect(runCheck(3, f2, proof2, unlimited),
        equals(const OutcomeNoEmptyClause()));
    final db = Database(3, unlimited);
    db.add(c([1, 2]));
    expect(db.isRat(c([3, 1])), isTrue);
  });
}
