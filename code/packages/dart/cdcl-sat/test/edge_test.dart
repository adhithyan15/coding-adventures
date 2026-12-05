/// Edge cases the reference suite does not pin: encoding
/// boundaries, white-box field rules, snapshot semantics, and budget
/// corners.
library;

import 'package:coding_adventures_cdcl_sat/cdcl_sat.dart';
import 'package:test/test.dart';

import 'common.dart' show pigeonhole;

void main() {
  group('encoding boundaries', () {
    test('literal codes reject out-of-range input', () {
      expect(Lit.fromCode(0).code(), equals(0));
      expect(Lit.fromCode(0xFFFFFFFF).code(), equals(0xFFFFFFFF));
      for (final bad in [-1, -100, 0x100000000, 0x7FFFFFFFFFFFFFFF]) {
        try {
          Lit.fromCode(bad);
          fail('accepted code $bad');
        } on RangeError catch (e) {
          expect('$e', contains('exceeds u32'), reason: '$bad');
        }
      }
      for (final bad in [-1, -2, 1 << 31, (1 << 31) + 5]) {
        try {
          Var.fromIndex(bad);
          fail('accepted index $bad');
        } on RangeError catch (e) {
          expect('$e', contains('exceeds 2^31'), reason: '$bad');
        }
      }
      // Largest encodable variable round-trips through DIMACS.
      final top = Var.fromIndex((1 << 31) - 1);
      expect(Lit.fromDimacs(1 << 31), equals(top.positive()));
      expect(Lit.fromDimacs(-(1 << 31)), equals(top.negative()));
      expect(top.positive().toDimacs(), equals(1 << 31));
    });

    test('literals order by code and print as dimacs', () {
      final a = Var.fromIndex(0).positive();
      final b = Var.fromIndex(0).negative();
      final c = Var.fromIndex(1).positive();
      expect(a.compareTo(b) < 0, isTrue);
      expect(b.compareTo(c) < 0, isTrue);
      expect(a.compareTo(a), equals(0));
      expect(Var.fromIndex(0).compareTo(Var.fromIndex(1)) < 0, isTrue);
      expect('$a $b $c', equals('1 -1 2'));
    });

    test('trailing newline adds no phantom line', () {
      // End-of-input errors report the last real line, with or
      // without a final newline (differential-caught).
      for (final text in [
        'p cnf 2 2\n1 0\n',
        'p cnf 2 2\n1 0',
        'p cnf 2 2\n1 0\n\n',
      ]) {
        try {
          parseDimacs(text);
          fail('accepted $text');
        } on DimacsError catch (e) {
          expect(e.kind, isA<ClauseCountMismatch>(), reason: text);
          expect(e.line, equals(text.endsWith('\n\n') ? 3 : 2), reason: text);
        }
      }
      try {
        parseDimacs('p cnf 2 1\n1 2\n');
        fail('accepted unterminated');
      } on DimacsError catch (e) {
        expect(e.line, equals(2));
      }
      // Blank lines still count (they are real lines).
      try {
        parseDimacs('c x\n\n1 0\n');
        fail('accepted headerless');
      } on DimacsError catch (e) {
        expect(e.line, equals(3));
      }
    });
  });

  group('reader and formula corners', () {
    test('u64-wide header counts compare and print exactly', () {
      try {
        parseDimacs('p cnf 3 18446744073709551615\n1 0\n');
        fail('accepted');
      } on DimacsError catch (e) {
        expect(
            e.kind,
            equals(ClauseCountMismatch(
                declared: BigInt.parse('18446744073709551615'), found: 1)));
        expect('$e', contains('declares 18446744073709551615 clauses but 1'));
      }
      // Past u64 the header itself is malformed.
      try {
        parseDimacs('p cnf 3 18446744073709551616\n1 0\n');
        fail('accepted');
      } on DimacsError catch (e) {
        expect(e.kind, isA<BadHeader>());
      }
      // A huge variable count names the exact declaration.
      try {
        parseDimacs('p cnf 18446744073709551615 0\n');
        fail('accepted');
      } on DimacsError catch (e) {
        expect(
            e.kind,
            equals(TooManyVars(
                declared: BigInt.parse('18446744073709551615'),
                limit: defaultMaxVars)));
      }
    });

    test('formula growth and satisfaction corners', () {
      final cnf = Cnf.empty(1);
      expect(cnf.numVars, equals(1));
      cnf.addClause([]);
      expect(cnf.numVars, equals(1)); // empty clause grows nothing
      cnf.addClause([Lit.fromDimacs(-5)!]);
      expect(cnf.numVars, equals(5));
      expect(cnf.isSatisfiedBy([]), isFalse);
      expect(Cnf.empty(3).isSatisfiedBy([]), isTrue); // no clauses
    });

    test('error values compare and display', () {
      final kinds = [
        const MissingHeader(),
        const DuplicateHeader(),
        const BadHeader('why'),
        TooManyVars(declared: BigInt.from(11), limit: 10),
        const BadLiteral('x'),
        const VarOutOfRange(literal: -3, numVars: 2),
        const UnterminatedClause(),
        ClauseCountMismatch(declared: BigInt.two, found: 1),
      ];
      for (final k in kinds) {
        expect(k, equals(k));
        expect(k.hashCode, equals(k.hashCode));
        expect(
            '${DimacsError(line: 4, kind: k)}', startsWith('DIMACS line 4: '));
      }
      expect(const BadLiteral('x'), isNot(equals(const BadLiteral('y'))));
      expect(TooManyVars(declared: BigInt.from(11), limit: 10),
          isNot(equals(TooManyVars(declared: BigInt.from(11), limit: 9))));
    });
  });

  group('solver corners', () {
    test('stats snapshot does not alias the solver', () {
      final s = Solver();
      s.addClause([Var.fromIndex(0).positive(), Var.fromIndex(1).positive()]);
      s.solve();
      final a = s.stats();
      final b = s.stats();
      expect(a, equals(b));
      expect(a.hashCode, equals(b.hashCode));
      expect(identical(a, b), isFalse);
      a.conflicts += 100;
      expect(s.stats(), equals(b));
    });

    test('model and core views are read-only', () {
      final s = Solver();
      s.addClause([Var.fromIndex(0).positive()]);
      expect(s.solve(), equals(SolveResult.Sat));
      expect(() => s.model().add(true), throwsA(isA<Error>()));
      expect(() => s.failedAssumptions().add(Var.fromIndex(0).positive()),
          throwsA(isA<Error>()));
    });

    test('learned limit rule and reduction growth', () {
      // Untouched solver: the limit initializes from originals.
      final s = Solver();
      s.addClause([Var.fromIndex(0).positive(), Var.fromIndex(1).positive()]);
      expect(s.maxLearnts, equals(2000.0));
      s.solve();
      expect(s.maxLearnts, equals(2000.0)); // max(1/3, 2000)
      // An explicitly low limit is raised, not kept.
      final t = Solver();
      t.maxLearnts = 10.0;
      t.numOriginal = 9000; // as if 9000 originals were stored
      t.solve();
      expect(t.maxLearnts, equals(3000.0));
    });

    test('budgets of zero decide nothing but stay usable', () {
      final s = Solver();
      s.addClause([Var.fromIndex(0).positive(), Var.fromIndex(1).positive()]);
      s.setWorkBudget(0);
      expect(s.solve(), equals(SolveResult.Unknown));
      s.setWorkBudget(null);
      s.setConflictBudget(0);
      expect(s.solve(), equals(SolveResult.Unknown));
      s.setConflictBudget(null);
      expect(s.solve(), equals(SolveResult.Sat));
    });

    test('proof logging continues after take', () {
      final s = Solver();
      expect(s.enableProof(), isTrue);
      s.addClause([Var.fromIndex(0).positive()]); // unit: not logged
      final first = s.takeProof()!;
      expect(first.steps, isEmpty);
      expect(s.proof()!.steps, isEmpty);
      // Logging continues into the fresh proof: a shortened clause
      // is a lemma there.
      s.addClause([Var.fromIndex(0).negative(), Var.fromIndex(1).positive()]);
      expect(
          s.proof()!.steps,
          equals([
            ProofAdd([Var.fromIndex(1).positive()])
          ]));
      expect(first.steps, isEmpty); // the taken proof is untouched
    });

    test('empty assumptions solve plainly', () {
      final s = Solver();
      s.addClause([Var.fromIndex(0).positive()]);
      expect(s.solveWithAssumptions([]), equals(SolveResult.Sat));
      expect(s.failedAssumptions(), isEmpty);
    });

    test('fixed literals are the level zero trail', () {
      final s = Solver();
      expect(s.fixedLiterals(), isEmpty);
      s.addClause([Var.fromIndex(0).positive()]);
      s.addClause([Var.fromIndex(1).positive(), Var.fromIndex(2).positive()]);
      expect(s.solve(), equals(SolveResult.Sat));
      // Only x0 was forced; the rest were decided.
      expect(s.fixedLiterals(), equals([Var.fromIndex(0).positive()]));
    });

    test('proof steps compare by value', () {
      final a = ProofAdd([Lit.fromDimacs(1)!]);
      expect(a, equals(ProofAdd([Lit.fromDimacs(1)!])));
      expect(a.hashCode, equals(ProofAdd([Lit.fromDimacs(1)!]).hashCode));
      expect(a, isNot(equals(ProofAdd([Lit.fromDimacs(2)!]))));
      expect(a, isNot(equals(ProofDelete([Lit.fromDimacs(1)!]))));
      expect(DratProof(steps: [a]), equals(DratProof(steps: [a])));
      expect(DratProof(), isNot(equals(DratProof(steps: [a]))));
    });

    test('value hashes and messages', () {
      final c1 = parseDimacs('p cnf 2 2\n1 0\n-2 0\n');
      final c2 = parseDimacs('p cnf 2 2\n1 0\n-2 0\n');
      expect(c1.hashCode, equals(c2.hashCode));
      const e1 = DimacsError(line: 4, kind: BadLiteral('x'));
      const e2 = DimacsError(line: 4, kind: BadLiteral('x'));
      expect(e1, equals(e2));
      expect(e1.hashCode, equals(e2.hashCode));
      expect(e1 == 'not an error', isFalse);
      expect(Var.fromIndex(3).hashCode, equals(Var.fromIndex(3).hashCode));
      expect('${Var.fromIndex(3)}', equals('Var(3)'));
      final d = ProofDelete([Lit.fromDimacs(1)!]);
      expect(d.hashCode, equals(d.hashCode));
      expect(DratProof().hashCode, equals(DratProof().hashCode));
      expect(DratProof(), isNot(equals('not a proof')));
    });

    test('reduction breaks full ties by age', () {
      // With clause bumps disabled every learned clause keeps
      // activity 0.0, so clauses sharing an LBD tie fully and the
      // sort falls back to insertion order (the reference's stable
      // sort). The answer is unaffected: activities steer, never
      // decide. PHP(8,7) learns thousands of clauses, so reduction
      // runs and ties abound.
      final s = Solver.fromCnf(pigeonhole(7));
      s.claInc = 0.0;
      expect(s.solve(), equals(SolveResult.Unsat));
      expect(s.stats().deleted > 0, isTrue);
    });

    test('heap corners: empty pops and missing keys', () {
      final h = VarHeap();
      expect(h.isEmpty, isTrue);
      expect(h.popMax([]), isNull);
      expect(h.contains(0), isFalse);
      expect(h.contains(-1), isFalse);
      h.growTo(3);
      expect(h.isEmpty, isTrue); // room is not membership
      h.increased(2, [0.0, 0.0, 0.0]); // absent: ignored
      h.insert(1, [0.0, 5.0]);
      expect(h.popMax([0.0, 5.0]), equals(1));
      expect(h.popMax([0.0, 5.0]), isNull);
    });
  });
}
