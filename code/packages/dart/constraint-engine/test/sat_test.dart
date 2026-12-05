/// Port of the reference `constraint-engine` SAT suite (21
/// tests).
library;

import 'package:coding_adventures_constraint_core/constraint_core.dart' as core;
import 'package:coding_adventures_constraint_engine/constraint_engine.dart';
import 'package:test/test.dart';

import 'dpll_oracle.dart' as oracle;

core.Predicate vb(String name) => core.PVar(name);

List<String> vars(List<String> names) => names;

void main() {
  group('trivial', () {
    test('empty is sat', () {
      final r = SatTactic.solve([], vars(['b']));
      expect(r.isSat(), isTrue);
    });

    test('true literal is sat', () {
      final r = SatTactic.solve([const core.PBool(true)], vars(['b']));
      expect(r.isSat(), isTrue);
    });

    test('false literal is unsat', () {
      final r = SatTactic.solve([const core.PBool(false)], vars(['b']));
      expect(r.isUnsat(), isTrue);
    });
  });

  group('single variable', () {
    test('single var positive is sat', () {
      final r = SatTactic.solve([vb('a')], vars(['a']));
      expect(r.isSat(), isTrue);
      expect(r.model()!.get('a')!.asBool(), equals(true));
    });

    test('single var negated is sat', () {
      final r = SatTactic.solve([core.PNot(vb('a'))], vars(['a']));
      expect(r.isSat(), isTrue);
      expect(r.model()!.get('a')!.asBool(), equals(false));
    });

    test('var and negation is unsat', () {
      final r = SatTactic.solve([vb('a'), core.PNot(vb('a'))], vars(['a']));
      expect(r.isUnsat(), isTrue);
    });
  });

  group('two variables', () {
    test('xor is sat', () {
      // (a ∨ b) ∧ (¬a ∨ ¬b)  →  XOR
      final a = vb('a');
      final b = vb('b');
      final na = core.PNot(vb('a'));
      final nb = core.PNot(vb('b'));
      final r = SatTactic.solve([
        core.Predicate.or([a, b]),
        core.Predicate.or([na, nb])
      ], vars(['a', 'b']));
      expect(r.isSat(), isTrue);
      final m = r.model()!;
      final aVal = m.get('a')!.asBool()!;
      final bVal = m.get('b')!.asBool()!;
      // Must satisfy both clauses.
      expect(aVal || bVal, isTrue);
      expect(!aVal || !bVal, isTrue);
    });

    test('implies is sat', () {
      // a ⇒ b — satisfiable (e.g. a=false, b=anything)
      final r =
          SatTactic.solve([core.PImplies(vb('a'), vb('b'))], vars(['a', 'b']));
      expect(r.isSat(), isTrue);
    });

    test('contradiction three vars', () {
      // a ∧ b ∧ ¬(a ∨ b)
      final a = vb('a');
      final b = vb('b');
      final r = SatTactic.solve([
        a,
        b,
        core.PNot(core.Predicate.or([a, b])),
      ], vars(['a', 'b']));
      expect(r.isUnsat(), isTrue);
    });
  });

  group('model correctness', () {
    test('model satisfies assertions', () {
      // (a ∨ b) ∧ (a ∨ ¬b) — forces a=true
      final r = SatTactic.solve([
        core.Predicate.or([vb('a'), vb('b')]),
        core.Predicate.or([vb('a'), core.PNot(vb('b'))]),
      ], vars(['a', 'b']));
      expect(r.isSat(), isTrue);
      final m = r.model()!;
      // Verify model satisfies both clauses.
      final aVal = m.get('a')!.asBool()!;
      final bVal = m.get('b')!.asBool()!;
      expect(aVal || bVal, isTrue);
      expect(aVal || !bVal, isTrue);
    });
  });

  group('literal extraction', () {
    test('collect clauses single literal', () {
      final clauses = collectClauses(vb('x'));
      expect(clauses.length, equals(1));
      expect(clauses[0], equals([Literal.pos('x')]));
    });

    test('collect clauses negated literal', () {
      final clauses = collectClauses(core.PNot(vb('x')));
      expect(clauses.length, equals(1));
      expect(clauses[0], equals([Literal.neg('x')]));
    });

    test('collect clauses and of lits', () {
      final p = core.Predicate.and([vb('a'), vb('b')]);
      final clauses = collectClauses(p);
      expect(clauses.length, equals(2));
    });

    test('collect clauses or of lits', () {
      final p = core.Predicate.or([vb('a'), core.PNot(vb('b'))]);
      final clauses = collectClauses(p);
      expect(clauses.length, equals(1));
      expect(clauses[0].length, equals(2));
    });
  });

  group('eval bool integration', () {
    test('eval bool through sat model', () {
      final assertions = [
        core.Predicate.or([vb('p'), vb('q')]),
        core.PNot(vb('p')),
      ];
      final r = SatTactic.solve(assertions, vars(['p', 'q']));
      expect(r.isSat(), isTrue);
      final m = r.model()!;
      // All assertions must hold under the returned model.
      for (final a in assertions) {
        expect(evalBool(a, m), isTrue, reason: 'model violated $a');
      }
    });
  });

  group('adapter against independent oracles', () {
    test('cdcl adapter agrees with old dpll and truth tables', () {
      final rng = _Rng(0x0005EED0F5A7);
      final names = vars(_names);
      var sat = 0, unsat = 0, overCap = 0;
      for (var round = 0; round < 1000; round++) {
        final count = 1 + rng.below(4).toInt();
        final assertions = [
          for (var i = 0; i < count; i++) _randomPredicate(rng, 3)
        ];
        final expected = _bruteForce(assertions);

        final r = SatTactic.solve(assertions, names);

        // The old DPLL, on the very same clauses. The distributive
        // CNF conversion has a clause cap (it is exponential in the
        // worst case); past it the tactic must say Unknown, never
        // guess.
        List<core.Predicate>? cnfs;
        try {
          cnfs = [for (final a in assertions) a.toCnf()];
        } on FormatException {
          cnfs = null;
        }
        if (cnfs == null) {
          expect(r, isA<Unknown>(), reason: 'round $round: $r');
          overCap += 1;
          continue;
        }
        final clauses = <List<Literal>>[];
        for (final c in cnfs) {
          clauses.addAll(collectClauses(c));
        }
        final dpll = oracle.dpllSolve(clauses);
        expect(dpll != null, equals(expected),
            reason: 'round $round: DPLL vs truth table on $assertions');

        if (r is Sat) {
          expect(expected, isTrue,
              reason: 'round $round: CDCL SAT, truth table UNSAT: $assertions');
          for (final a in assertions) {
            expect(evalBool(a, r.value), isTrue,
                reason: 'round $round: model violates $a');
          }
          expect(r.value.length, equals(_names.length));
          sat += 1;
        } else if (r is Unsat) {
          expect(expected, isFalse,
              reason: 'round $round: CDCL UNSAT, truth table SAT: $assertions');
          unsat += 1;
        } else if (r is Unknown) {
          fail('round $round: unexpected Unknown: ${r.reason}');
        }
      }
      expect(sat > 100 && unsat > 100, isTrue, reason: 'sat=$sat unsat=$unsat');
      expect(overCap < 50, isTrue,
          reason:
              'too few formulas were actually solved: $overCap over the CNF cap');
    }, timeout: const Timeout(Duration(minutes: 10)));

    test('variables outside every clause default to false', () {
      final r = SatTactic.solve([vb('a')], vars(['a', 'unused']));
      final m = r.model()!;
      expect(m.get('a')!.asBool(), equals(true));
      expect(m.get('unused')!.asBool(), equals(false));
    });

    test('exhausted budget is unknown', () {
      // PHP(4, 3) over named variables needs more than one conflict.
      const holes = 3;
      Literal x(int p, int h) => Literal.pos('p${p}h$h');
      final clauses = <List<Literal>>[
        for (var p = 0; p <= holes; p++)
          [for (var h = 0; h < holes; h++) x(p, h)]
      ];
      for (var h = 0; h < holes; h++) {
        for (var p = 0; p <= holes; p++) {
          for (var q = p + 1; q <= holes; q++) {
            clauses.add([Literal.neg('p${p}h$h'), Literal.neg('p${q}h$h')]);
          }
        }
      }
      final r = solveClauses(clauses, 1);
      if (r is ClauseUnknown) {
        expect(r.reason.contains('budget (1)'), isTrue, reason: r.reason);
      } else {
        fail('expected Unknown, got $r');
      }
      expect(
          solveClauses(clauses, conflictBudget), equals(const ClauseUnsat()));
      expect(oracle.dpllSolve(clauses), isNull);
    }, timeout: const Timeout(Duration(minutes: 10)));

    test('non boolean cnf is unknown', () {
      final p = core.PLe(core.PInt(BigInt.one), vb('x'));
      expect(SatTactic.solve([p], vars(['x'])), isA<Unknown>());
      var deep = vb('a');
      for (var i = 0; i < core.maxPredicateDepth + 2; i++) {
        deep = core.PNot(deep);
      }
      final r = SatTactic.solve([deep], vars(['a']));
      if (r is Unknown) {
        expect(r.reason.contains('MAX_PREDICATE_DEPTH'), isTrue,
            reason: r.reason);
      } else {
        fail('expected Unknown, got $r');
      }
    });

    test('nested iff is refused before it explodes', () {
      // 30 nested Iffs: a 2^30-node NNF. Must come back fast, as
      // Unknown.
      var chain = vb('a');
      for (var i = 0; i < 30; i++) {
        chain = core.PIff(chain, vb(_names[i % 6]));
      }
      final r = SatTactic.solve([core.PNot(chain)], vars(_names));
      if (r is Unknown) {
        expect(r.reason.contains('MAX_NNF_NODES'), isTrue, reason: r.reason);
      } else {
        fail('expected Unknown, got $r');
      }
      // A short chain is still solved: a ⇔ (a ⇔ b) forces b.
      final short = core.PIff(vb('a'), core.PIff(vb('a'), vb('b')));
      final r2 = SatTactic.solve([short], vars(['a', 'b']));
      expect(r2.model()!.get('b')!.asBool(), equals(true));
    }, timeout: const Timeout(Duration(minutes: 10)));

    test('size bound covers every variant', () {
      core.Predicate x() => vb('x');
      final all = [
        core.PInt(BigInt.one),
        core.PReal(core.Rational.of(BigInt.one, BigInt.two)),
        core.PApply(f: 'f', args: [vb('x')]),
        core.PAdd([vb('x')]),
        core.PMul(coef: BigInt.two, term: x()),
        core.PForall(variable: 'y', sort: const core.SortInt(), body: x()),
        core.PExists(variable: 'y', sort: const core.SortInt(), body: x()),
        core.PImplies(x(), x()),
        core.PEq(x(), x()),
        core.PNEq(x(), x()),
        core.PSub(x(), x()),
        core.PLe(x(), x()),
        core.PLt(x(), x()),
        core.PGe(x(), x()),
        core.PGt(x(), x()),
        core.PSelect(arr: x(), idx: x()),
        core.PIte(x(), x(), x()),
        core.PStore(arr: x(), idx: x(), val: x()),
      ];
      for (final p in all) {
        // The bound really is an upper bound on what to_nnf builds.
        final built = _countNodes(p.toNnf());
        expect(nnfSizeBound(p) >= built, isTrue,
            reason: '$p: bound ${nnfSizeBound(p)} < $built');
      }
      // Wide operands under Iff: every leaf of the negated copy gains
      // a Not, which a bound charging leaves once would miss (≈1.5×).
      core.Predicate wide(int n, String tag) =>
          core.PAnd([for (var i = 0; i < n; i++) vb('$tag$i')]);
      var nested = wide(300, 'c');
      for (var k = 0; k < 6; k++) {
        nested = core.PIff(nested, wide(50, 'k${k}_'));
      }
      for (final p in [
        core.PIff(wide(100, 'a'), vb('x')),
        core.PIff(wide(1000, 'a'), wide(1000, 'b')),
        core.PNot(core.PIff(wide(200, 'a'), wide(3, 'b'))),
        nested,
      ]) {
        final built = _countNodes(p.toNnf());
        expect(nnfSizeBound(p) >= built, isTrue,
            reason: 'bound ${nnfSizeBound(p)} < $built');
      }
      final rng = _Rng(77);
      for (var i = 0; i < 500; i++) {
        final p = _randomPredicate(rng, 5);
        expect(nnfSizeBound(p) >= _countNodes(p.toNnf()), isTrue, reason: '$p');
      }
    }, timeout: const Timeout(Duration(minutes: 10)));
  });
}

/// xorshift64, so the cross-check is deterministic and
/// dependency-free.
class _Rng {
  _Rng(this.state);

  int state;

  int next() {
    state ^= state << 13;
    state ^= state >>> 7;
    state ^= state << 17;
    return state;
  }

  int below(int n) {
    // u64 remainder of the bit pattern (see Lane 26).
    final s = next();
    if (s >= 0) {
      return s % n;
    }
    final p32 = (1 << 32) % n;
    return ((p32 * p32) % n + s) % n;
  }
}

const _names = ['a', 'b', 'c', 'd', 'e', 'f'];

/// A random propositional formula over [_names], of bounded depth,
/// using every connective `to_cnf` understands.
core.Predicate _randomPredicate(_Rng rng, int depth) {
  if (depth == 0 || rng.below(4) == 0) {
    final k = rng.below(12);
    if (k == 0) {
      return core.PBool(rng.below(2) == 0);
    }
    final v = vb(_names[k % 6]);
    return rng.below(2) == 0 ? v : core.PNot(v);
  }
  core.Predicate sub() => _randomPredicate(rng, depth - 1);
  switch (rng.below(5)) {
    case 0:
      return core.PAnd([sub(), sub()]);
    case 1:
      return core.POr([sub(), sub(), sub()]);
    case 2:
      return core.PNot(sub());
    case 3:
      return core.PImplies(sub(), sub());
    default:
      return core.PIff(sub(), sub());
  }
}

/// Exhaustive truth table over [_names] through [evalBool], which
/// shares no code with either solver or with `to_cnf`.
bool _bruteForce(List<core.Predicate> assertions) {
  for (var bits = 0; bits < 64; bits++) {
    final m = Model();
    for (var i = 0; i < _names.length; i++) {
      m.insert(_names[i], ValueBool(bits >> i & 1 == 1));
    }
    if (assertions.every((a) => evalBool(a, m))) {
      return true;
    }
  }
  return false;
}

/// Exact node count of a predicate tree, for checking the bound.
int _countNodes(core.Predicate p) {
  if (p is core.PAnd || p is core.POr || p is core.PAdd) {
    final List<core.Predicate> parts;
    if (p is core.PAnd) {
      parts = p.parts;
    } else if (p is core.POr) {
      parts = p.parts;
    } else {
      // ignore: unnecessary_cast
      parts = (p as core.PAdd).parts;
    }
    var sum = 1;
    for (final q in parts) {
      sum += _countNodes(q);
    }
    return sum;
  }
  if (p is core.PApply) {
    var sum = 1;
    for (final q in p.args) {
      sum += _countNodes(q);
    }
    return sum;
  }
  if (p is core.PNot) {
    return 1 + _countNodes(p.inner);
  }
  if (p is core.PMul) {
    return 1 + _countNodes(p.term);
  }
  if (p is core.PForall) {
    return 1 + _countNodes(p.body);
  }
  if (p is core.PExists) {
    return 1 + _countNodes(p.body);
  }
  if (p is core.PImplies ||
      p is core.PIff ||
      p is core.PEq ||
      p is core.PNEq ||
      p is core.PSub ||
      p is core.PLe ||
      p is core.PLt ||
      p is core.PGe ||
      p is core.PGt ||
      p is core.PSelect) {
    final (core.Predicate, core.Predicate) ab = _ebPair(p);
    return 1 + _countNodes(ab.$1) + _countNodes(ab.$2);
  }
  if (p is core.PIte) {
    return 1 + _countNodes(p.c) + _countNodes(p.t) + _countNodes(p.e);
  }
  if (p is core.PStore) {
    return 1 + _countNodes(p.arr) + _countNodes(p.idx) + _countNodes(p.val);
  }
  return 1;
}

(core.Predicate, core.Predicate) _ebPair(core.Predicate p) {
  if (p is core.PImplies) {
    return (p.a, p.b);
  }
  if (p is core.PIff) {
    return (p.a, p.b);
  }
  if (p is core.PEq) {
    return (p.a, p.b);
  }
  if (p is core.PNEq) {
    return (p.a, p.b);
  }
  if (p is core.PSub) {
    return (p.a, p.b);
  }
  if (p is core.PLe) {
    return (p.a, p.b);
  }
  if (p is core.PLt) {
    return (p.a, p.b);
  }
  if (p is core.PGe) {
    return (p.a, p.b);
  }
  if (p is core.PGt) {
    return (p.a, p.b);
  }
  final s = p as core.PSelect;
  return (s.arr, s.idx);
}
