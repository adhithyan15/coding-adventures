/// Property tests for the prolog-parser lane over the in-lane `pbt`
/// package: determinism, statement counts, variable identity, and lowering
/// shapes over generated valid programs. Fixed seeds.
library;

import 'package:coding_adventures_logic_core/logic_core.dart';
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:coding_adventures_prolog_parser/prolog_parser.dart';
import 'package:test/test.dart';

void check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

Gen<int> smallInt(int lo, int hi) =>
    Gen.integer(BigInt.from(lo), BigInt.from(hi)).map((i) => i.toInt());

/// A valid term fragment (atom, variable, int, or shallow list/compound).
Gen<String> termFrag(int depth) => Gen((rng) {
      const atoms = ['a', 'b', 'foo', 'homer', 'bart'];
      const vars = ['X', 'Y', 'Z', 'Who'];
      final pick = rng.bounded(depth <= 0 ? 3 : 5);
      if (pick == 0) return atoms[rng.bounded(atoms.length)];
      if (pick == 1) return vars[rng.bounded(vars.length)];
      if (pick == 2) {
        // Non-negative only: the grammar has no negative-integer literal.
        return Gen.integer(BigInt.zero, BigInt.from(999))
            .sample(rng)
            .toString();
      }
      if (pick == 3) {
        final a = termFrag(0).sample(rng);
        final b = termFrag(0).sample(rng);
        return '[$a, $b]';
      }
      final f = atoms[rng.bounded(atoms.length)];
      final a = termFrag(0).sample(rng);
      return '$f($a)';
    });

/// A valid fact statement.
Gen<String> factStmt() => Gen((rng) {
      const atoms = ['a', 'p', 'father', 'parent'];
      final f = atoms[rng.bounded(atoms.length)];
      final n = rng.bounded(3);
      if (n == 0) return '$f.';
      final args = List<String>.generate(n, (_) => termFrag(1).sample(rng));
      return '$f(${args.join(', ')}).';
    });

/// A valid rule statement with a conjunction body.
Gen<String> ruleStmt() => Gen((rng) {
      final head = factStmt().sample(rng);
      final headTrim = head.substring(0, head.length - 1);
      final b1 = factStmt().sample(rng);
      final b1Trim = b1.substring(0, b1.length - 1);
      if (rng.bounded(2) == 0) return '$headTrim :- $b1Trim.';
      final b2 = factStmt().sample(rng);
      final b2Trim = b2.substring(0, b2.length - 1);
      return '$headTrim :- $b1Trim, $b2Trim.';
    });

void main() {
  group('properties', () {
    test('parse and collect are deterministic', () {
      check(
        'determinism',
        checkProperty<String>(
          BigInt.from(301),
          PbtOptions(numTests: 200, seed: BigInt.from(301)),
          (rng) => Gen.oneOf([factStmt(), ruleStmt()]).sample(rng),
          (src) {
            List<ProgramItem> run() =>
                collectClausesAndQueries(parseIsoProlog(src));
            final a = run();
            final b = run();
            if (a.length != b.length) return false;
            for (var i = 0; i < a.length; i++) {
              // Identity-bearing vars get fresh ids per run; compare shape.
              if (a[i].runtimeType != b[i].runtimeType) return false;
            }
            return true;
          },
        ),
      );
    });

    test('statement count matches item count', () {
      check(
        'statement-count',
        checkProperty<String>(
          BigInt.from(302),
          PbtOptions(numTests: 200, seed: BigInt.from(302)),
          (rng) {
            final n = 1 + rng.bounded(4);
            final parts = List<String>.generate(
                n, (_) => Gen.oneOf([factStmt(), ruleStmt()]).sample(rng));
            return parts.join('\n');
          },
          (src) =>
              collectClausesAndQueries(parseIsoProlog(src)).length ==
              '\n'.allMatches(src).length + 1,
        ),
      );
    });

    test('same name same clause shares identity', () {
      check(
        'var-identity',
        checkProperty<String>(
          BigInt.from(303),
          PbtOptions(numTests: 200, seed: BigInt.from(303)),
          (rng) {
            const vars = ['X', 'Y', 'Z'];
            final v = vars[rng.bounded(vars.length)];
            return 'p($v, $v).';
          },
          (src) {
            final items = collectClausesAndQueries(parseIsoProlog(src));
            final first = items[0];
            if (first is! FactItem) return false;
            final term = first.term;
            if (term is! CompoundTerm) return false;
            final a0 = term.args[0];
            final a1 = term.args[1];
            if (a0 is! VarTerm || a1 is! VarTerm) return false;
            return a0.variable.id == a1.variable.id;
          },
        ),
      );
    });

    test('different names differ within a clause', () {
      check(
        'var-distinct',
        checkProperty<String>(
          BigInt.from(304),
          PbtOptions(numTests: 200, seed: BigInt.from(304)),
          (rng) => 'p(X, Y).',
          (src) {
            final items = collectClausesAndQueries(parseIsoProlog(src));
            final first = items[0];
            if (first is! FactItem) return false;
            final term = first.term;
            if (term is! CompoundTerm) return false;
            final a0 = term.args[0];
            final a1 = term.args[1];
            if (a0 is! VarTerm || a1 is! VarTerm) return false;
            return a0.variable.id != a1.variable.id;
          },
        ),
      );
    });

    test('lists lower to cons cells', () {
      check(
        'list-shape',
        checkProperty<String>(
          BigInt.from(305),
          PbtOptions(numTests: 200, seed: BigInt.from(305)),
          (rng) {
            final n = 1 + rng.bounded(3);
            final items = List<String>.generate(
                n, (i) => <String>['a', 'b', '${i + 1}'][i % 3]);
            return 'p([${items.join(', ')}]).';
          },
          (src) {
            final items = collectClausesAndQueries(parseIsoProlog(src));
            final first = items[0];
            if (first is! FactItem) return false;
            final term = first.term;
            if (term is! CompoundTerm || term.args.length != 1) {
              return false;
            }
            // Walk the cons spine: every cell is ./2 ending in [].
            Term cursor = term.args[0];
            while (cursor is CompoundTerm && cursor.functor == '.') {
              if (cursor.args.length != 2) return false;
              cursor = cursor.args[1];
            }
            return cursor == atom('[]');
          },
        ),
      );
    });

    test('naf goals keep the backslash-plus shape', () {
      check(
        'naf-shape',
        checkProperty<String>(
          BigInt.from(306),
          PbtOptions(numTests: 100, seed: BigInt.from(306)),
          (rng) {
            const goals = ['p', 'q(a)', 'r(X, Y)'];
            return '?- \\+ ${goals[rng.bounded(goals.length)]}.';
          },
          (src) {
            final items = collectClausesAndQueries(parseIsoProlog(src));
            final first = items[0];
            if (first is! QueryItem || first.goals.length != 1) {
              return false;
            }
            final goal = first.goals[0];
            return goal is CompoundTerm &&
                goal.functor == r'\+' &&
                goal.args.length == 1;
          },
        ),
      );
    });
  });
}
