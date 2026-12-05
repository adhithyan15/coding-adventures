/// Port of the reference `bit-blaster` Tseitin suite (4 tests).
library;

import 'package:coding_adventures_bit_blaster/bit_blaster.dart';
import 'package:coding_adventures_cdcl_sat/cdcl_sat.dart' as sat;
import 'package:test/test.dart';

void main() {
  test('encodes an and gate exactly', () {
    final g = Aig();
    final a = g.input();
    final b = g.input();
    final ab = g.and(a, b);
    final cnf = sat.Cnf.empty(0);
    final t = Tseitin();
    final l = t.lit(g, ab, CnfSink(cnf));
    expect(cnf.numVars, equals(3));
    expect(cnf.clauses.length, equals(3));
    // In every model of the clauses, the gate variable is a ∧ b.
    for (var bits = 0; bits < 8; bits++) {
      final m = [for (var i = 0; i < 3; i++) bits >> i & 1 == 1];
      if (cnf.isSatisfiedBy(m)) {
        final va = m[t.nodeVar(a.node())!.index];
        final vb = m[t.nodeVar(b.node())!.index];
        expect(m[l.variable.index], equals(va && vb));
      }
    }
    // Asking again adds nothing.
    final again = t.lit(g, ab.negate(), CnfSink(cnf));
    expect(again, equals(l.negate()));
    expect(cnf.clauses.length, equals(3));
  });

  test('constants are pinned', () {
    final g = Aig();
    final s = sat.Solver();
    final t = Tseitin();
    t.assertTrue(g, Edge.True, SolverSink(s));
    expect(s.solve(), equals(sat.SolveResult.Sat));
    t.assertTrue(g, Edge.False, SolverSink(s));
    expect(s.solve(), equals(sat.SolveResult.Unsat));
  });

  test('input values come back from the model', () {
    final g = Aig();
    final a = g.input();
    final b = g.input();
    final unused = g.input();
    final f = g.and(a, b.negate());
    final s = sat.Solver();
    final t = Tseitin();
    t.assertTrue(g, f, SolverSink(s));
    expect(s.solve(), equals(sat.SolveResult.Sat));
    expect(t.inputValue(g, 0, s.model()), equals(true));
    expect(t.inputValue(g, 1, s.model()), equals(false));
    expect(t.inputValue(g, 2, s.model()), isNull, reason: 'never encoded');
    expect(t.inputValue(g, 7, s.model()), isNull, reason: 'no such input');
    expect(unused.node() > 0, isTrue);
  });

  test('deep chains do not recurse', () {
    // A 200 000-gate chain would overflow a recursive encoder's
    // stack.
    final g = Aig();
    var acc = g.input();
    for (var i = 0; i < 200000; i++) {
      final x = g.input();
      acc = g.and(acc, x);
    }
    final cnf = sat.Cnf.empty(0);
    final t = Tseitin();
    t.lit(g, acc, CnfSink(cnf));
    expect(cnf.clauses.length, equals(3 * 200000));
  }, timeout: const Timeout(Duration(minutes: 5)));
}
