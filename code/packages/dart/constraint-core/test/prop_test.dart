/// Property tests for `coding_adventures_constraint_core`, using
/// the in-lane `pbt` package: NNF idempotence and shape, simplify
/// structure, free-variable scoping, depth rules, rational
/// normalization, and CNF shape — all with fixed seeds.
library;

import 'package:coding_adventures_constraint_core/constraint_core.dart';
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

/// A random predicate of depth at most [depth], over variables
/// x0..x2 and small integers.
Gen<Predicate> _pred(int depth) {
  Gen<Predicate> atom() => Gen.oneOf([
        Gen.boolean().map(PBool.new),
        Gen.integer(BigInt.zero, BigInt.two).map((i) => PVar('x${i.toInt()}')),
        Gen.integer(BigInt.from(-9), BigInt.from(9)).map(PInt.new),
      ]);
  if (depth <= 0) {
    return atom();
  }
  final sub = _pred(depth - 1);
  final pair = Gen.tuple2(sub, sub);
  return Gen.oneOf([
    atom(),
    Gen.list(0, 3, sub).map(Predicate.and),
    Gen.list(0, 3, sub).map(Predicate.or),
    sub.map(Predicate.not),
    pair.map((t) => PImplies(t.$1, t.$2)),
    pair.map((t) => PIff(t.$1, t.$2)),
    pair.map((t) => PEq(t.$1, t.$2)),
    pair.map((t) => PNEq(t.$1, t.$2)),
    Gen.list(0, 3, sub).map((ps) => PAdd(ps)),
    pair.map((t) => PSub(t.$1, t.$2)),
    Gen.tuple2(Gen.integer(BigInt.from(-3), BigInt.from(3)), sub)
        .map((t) => PMul(coef: t.$1, term: t.$2)),
    pair.map((t) => PLe(t.$1, t.$2)),
    pair.map((t) => PLt(t.$1, t.$2)),
    Gen.tuple3(sub, sub, sub).map((t) => PIte(t.$1, t.$2, t.$3)),
    Gen.tuple2(Gen.integer(BigInt.zero, BigInt.two), sub).map((t) => PForall(
        variable: 'x${t.$1.toInt()}', sort: const SortInt(), body: t.$2)),
  ]);
}

/// Whether [p] is in CNF shape: an And of clauses (or a lone clause
/// or atom), where a clause holds no And/Or.
bool _isCnf(Predicate p) {
  bool isClause(Predicate q) {
    if (q is POr) {
      return q.parts.every((l) => l is! PAnd && l is! POr);
    }
    return q is! PAnd;
  }

  if (p is PAnd) {
    return p.parts.every(isClause);
  }
  return isClause(p);
}

void _collectVars(Predicate p, Set<String> out) {
  if (p is PVar) {
    out.add(p.name);
    return;
  }
  if (p is PAnd) {
    for (final q in p.parts) {
      _collectVars(q, out);
    }
  } else if (p is POr) {
    for (final q in p.parts) {
      _collectVars(q, out);
    }
  } else if (p is PAdd) {
    for (final q in p.parts) {
      _collectVars(q, out);
    }
  } else if (p is PNot) {
    _collectVars(p.inner, out);
  } else if (p is PImplies) {
    _collectVars(p.a, out);
    _collectVars(p.b, out);
  } else if (p is PIff) {
    _collectVars(p.a, out);
    _collectVars(p.b, out);
  } else if (p is PEq) {
    _collectVars(p.a, out);
    _collectVars(p.b, out);
  } else if (p is PNEq) {
    _collectVars(p.a, out);
    _collectVars(p.b, out);
  } else if (p is PSub) {
    _collectVars(p.a, out);
    _collectVars(p.b, out);
  } else if (p is PMul) {
    _collectVars(p.term, out);
  } else if (p is PLe) {
    _collectVars(p.a, out);
    _collectVars(p.b, out);
  } else if (p is PLt) {
    _collectVars(p.a, out);
    _collectVars(p.b, out);
  } else if (p is PGe) {
    _collectVars(p.a, out);
    _collectVars(p.b, out);
  } else if (p is PGt) {
    _collectVars(p.a, out);
    _collectVars(p.b, out);
  } else if (p is PIte) {
    _collectVars(p.c, out);
    _collectVars(p.t, out);
    _collectVars(p.e, out);
  } else if (p is PForall) {
    _collectVars(p.body, out);
  } else if (p is PExists) {
    _collectVars(p.body, out);
  } else if (p is PApply) {
    for (final q in p.args) {
      _collectVars(q, out);
    }
  } else if (p is PSelect) {
    _collectVars(p.arr, out);
    _collectVars(p.idx, out);
  } else if (p is PStore) {
    _collectVars(p.arr, out);
    _collectVars(p.idx, out);
    _collectVars(p.val, out);
  }
}

void main() {
  group('properties', () {
    test('nnf is idempotent', () {
      _check(
        'nnf idempotence',
        checkProperty<Predicate>(
          BigInt.from(2801),
          PbtOptions(numTests: 300, seed: BigInt.from(2801)),
          (rng) => _pred(4).sample(rng),
          (p) => p.toNnf().toNnf() == p.toNnf(),
        ),
      );
    });

    test('simplify preserves free vars and flattens', () {
      _check(
        'simplify structure',
        checkProperty<Predicate>(
          BigInt.from(2802),
          PbtOptions(numTests: 300, seed: BigInt.from(2802)),
          (rng) => _pred(4).sample(rng),
          (p) {
            final s = p.simplify();
            // Rules only drop subtrees (false short-circuit,
            // decided ITE), never add variables.
            if (!s.freeVars().every(p.freeVars().contains)) {
              return false;
            }
            // No nested same-operator And/Or survives, anywhere.
            bool flat(Predicate q) {
              if (q is PAnd && q.parts.any((c) => c is PAnd)) {
                return false;
              }
              if (q is POr && q.parts.any((c) => c is POr)) {
                return false;
              }
              return _children(q).every(flat);
            }

            if (!flat(s)) {
              return false;
            }
            // No Bool operands linger under And/Or, anywhere.
            bool noBools(Predicate q) {
              if (q is PAnd && q.parts.any((c) => c is PBool)) {
                return false;
              }
              if (q is POr && q.parts.any((c) => c is PBool)) {
                return false;
              }
              return _children(q).every(noBools);
            }

            return noBools(s);
          },
        ),
      );
    });

    test('free vars are mentioned and unbound', () {
      _check(
        'free vars scope',
        checkProperty<Predicate>(
          BigInt.from(2803),
          PbtOptions(numTests: 300, seed: BigInt.from(2803)),
          (rng) => _pred(4).sample(rng),
          (p) {
            final mentioned = <String>{};
            _collectVars(p, mentioned);
            // Free vars are mentioned…
            if (!p.freeVars().every(mentioned.contains)) {
              return false;
            }
            // …sorted…
            final fv = p.freeVars().toList();
            for (var i = 0; i + 1 < fv.length; i++) {
              if (fv[i].compareTo(fv[i + 1]) >= 0) {
                return false;
              }
            }
            // …and binding one removes it.
            if (fv.isNotEmpty) {
              final bound =
                  PForall(variable: fv.first, sort: const SortInt(), body: p);
              if (bound.freeVars().contains(fv.first)) {
                return false;
              }
            }
            return true;
          },
        ),
      );
    });

    test('depth follows the structure', () {
      _check(
        'depth rules',
        checkProperty<Predicate>(
          BigInt.from(2804),
          PbtOptions(numTests: 300, seed: BigInt.from(2804)),
          (rng) => _pred(3).sample(rng),
          (p) {
            final d = depthOf(p);
            if (d < 0 || d > 3) {
              return false;
            }
            if (depthOf(PNot(p)) != d + 1) {
              return false;
            }
            if (p is PBool || p is PVar || p is PInt || p is PReal) {
              return d == 0;
            }
            return d >= 1;
          },
        ),
      );
    });

    test('rationals normalize', () {
      final gen = Gen.tuple2(
          Gen.integer(-(BigInt.one << 130), BigInt.one << 130),
          Gen.integer(-(BigInt.one << 130), BigInt.one << 130));
      _check(
        'rational normalization',
        checkProperty<(BigInt, BigInt)>(
          BigInt.from(2805),
          PbtOptions(numTests: 300, seed: BigInt.from(2805)),
          (rng) => gen.sample(rng),
          (input) {
            final (n, d) = input;
            if (d == BigInt.zero || n == minI128 || d == minI128) {
              try {
                Rational.of(n, d);
                return false; // must refuse
              } on ArgumentError {
                return true;
              }
            }
            final r = Rational.of(n, d);
            if (r.den <= BigInt.zero) {
              return false;
            }
            // Value preserved: n/d == num/den.
            return n * r.den == r.num * d;
          },
        ),
      );
    });

    test('cnf output is cnf shaped', () {
      _check(
        'cnf shape',
        checkProperty<Predicate>(
          BigInt.from(2806),
          PbtOptions(numTests: 200, seed: BigInt.from(2806)),
          (rng) => _pred(3).sample(rng),
          (p) {
            try {
              return _isCnf(p.toCnf());
            } on FormatException {
              return true; // budget refusal is honest
            }
          },
        ),
      );
    });
  });
}

List<Predicate> _children(Predicate q) {
  if (q is PAnd) {
    return q.parts;
  }
  if (q is POr) {
    return q.parts;
  }
  if (q is PAdd) {
    return q.parts;
  }
  if (q is PNot) {
    return [q.inner];
  }
  if (q is PImplies) {
    return [q.a, q.b];
  }
  if (q is PIff) {
    return [q.a, q.b];
  }
  if (q is PEq) {
    return [q.a, q.b];
  }
  if (q is PNEq) {
    return [q.a, q.b];
  }
  if (q is PSub) {
    return [q.a, q.b];
  }
  if (q is PMul) {
    return [q.term];
  }
  if (q is PLe) {
    return [q.a, q.b];
  }
  if (q is PLt) {
    return [q.a, q.b];
  }
  if (q is PGe) {
    return [q.a, q.b];
  }
  if (q is PGt) {
    return [q.a, q.b];
  }
  if (q is PIte) {
    return [q.c, q.t, q.e];
  }
  if (q is PForall) {
    return [q.body];
  }
  if (q is PExists) {
    return [q.body];
  }
  if (q is PApply) {
    return q.args;
  }
  if (q is PSelect) {
    return [q.arr, q.idx];
  }
  if (q is PStore) {
    return [q.arr, q.idx, q.val];
  }
  return const [];
}
