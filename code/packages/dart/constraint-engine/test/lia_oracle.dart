/// Shared generators and oracles for the LIA integration tests.
library;

import 'package:coding_adventures_constraint_core/constraint_core.dart' as core;
import 'package:coding_adventures_constraint_engine/constraint_engine.dart';

final BigInt _minI128 = -(BigInt.one << 127);
final BigInt _maxI128 = (BigInt.one << 127) - BigInt.one;

class Rng {
  Rng(this.state);

  int state;

  int next() {
    state ^= state << 13;
    state ^= state >>> 7;
    state ^= state << 17;
    return state;
  }

  int below(int n) {
    final s = next();
    if (s >= 0) {
      return s % n;
    }
    final p32 = (1 << 32) % n;
    return ((p32 * p32) % n + s) % n;
  }
}

core.Predicate v(String n) => core.PVar(n);

/// A random integer term: variables, small constants, + − and
/// scaling.
core.Predicate intTerm(Rng rng, int depth) {
  if (depth == 0 || rng.below(3) == 0) {
    switch (rng.below(3)) {
      case 0:
        return core.PInt(BigInt.from(rng.below(41)) - BigInt.from(20));
      case 1:
        return v('x');
      default:
        return v('y');
    }
  }
  switch (rng.below(4)) {
    case 0:
      return core.PAdd([intTerm(rng, depth - 1), intTerm(rng, depth - 1)]);
    case 1:
      return core.PSub(intTerm(rng, depth - 1), intTerm(rng, depth - 1));
    case 2:
      return core.PMul(
          coef: BigInt.from(rng.below(7)) - BigInt.from(3),
          term: intTerm(rng, depth - 1));
    default:
      return core.PIte(boolTerm(rng, depth - 1), intTerm(rng, depth - 1),
          intTerm(rng, depth - 1));
  }
}

/// A random Boolean term: comparisons, Bool variables, connectives.
core.Predicate boolTerm(Rng rng, int depth) {
  if (depth == 0 || rng.below(3) == 0) {
    final k = rng.below(8);
    if (k == 0) {
      return v('p');
    }
    if (k == 1) {
      return v('q');
    }
    final l = intTerm(rng, 1);
    final r = intTerm(rng, 1);
    switch (k) {
      case 2:
        return core.PLe(l, r);
      case 3:
        return core.PLt(l, r);
      case 4:
        return core.PGe(l, r);
      case 5:
        return core.PGt(l, r);
      case 6:
        return core.PEq(l, r);
      default:
        return core.PNEq(l, r);
    }
  }
  switch (rng.below(6)) {
    case 0:
      return core.PNot(boolTerm(rng, depth - 1));
    case 1:
      return core.PAnd([boolTerm(rng, depth - 1), boolTerm(rng, depth - 1)]);
    case 2:
      return core.POr([boolTerm(rng, depth - 1), boolTerm(rng, depth - 1)]);
    case 3:
      return core.PImplies(boolTerm(rng, depth - 1), boolTerm(rng, depth - 1));
    case 4:
      return core.PEq(v('p'), boolTerm(rng, depth - 1));
    default:
      return core.PNEq(v('q'), boolTerm(rng, depth - 1));
  }
}

// --- An independent evaluator: exact arithmetic, null on overflow. ---

sealed class V {
  const V();
}

final class VI extends V {
  const VI(this.value);

  final BigInt value;

  @override
  bool operator ==(Object other) => other is VI && other.value == value;

  @override
  int get hashCode => value.hashCode;
}

final class VB extends V {
  const VB(this.value);

  final bool value;

  @override
  bool operator ==(Object other) => other is VB && other.value == value;

  @override
  int get hashCode => value.hashCode;
}

V? eval(core.Predicate p, BigInt x, BigInt y, bool pv, bool qv) {
  BigInt? i(core.Predicate q) {
    final e = eval(q, x, y, pv, qv);
    return e is VI ? e.value : null;
  }

  bool? t(core.Predicate q) {
    final e = eval(q, x, y, pv, qv);
    return e is VB ? e.value : null;
  }

  BigInt? checkedAdd(BigInt a, BigInt b) {
    final s = a + b;
    return (s < _minI128 || s > _maxI128) ? null : s;
  }

  BigInt? checkedSub(BigInt a, BigInt b) {
    final d = a - b;
    return (d < _minI128 || d > _maxI128) ? null : d;
  }

  BigInt? checkedMul(BigInt a, BigInt b) {
    final m = a * b;
    return (m < _minI128 || m > _maxI128) ? null : m;
  }

  if (p is core.PInt) {
    return VI(p.value);
  }
  if (p is core.PBool) {
    return VB(p.value);
  }
  if (p is core.PVar) {
    switch (p.name) {
      case 'x':
        return VI(x);
      case 'y':
        return VI(y);
      case 'p':
        return VB(pv);
      default:
        return VB(qv);
    }
  }
  if (p is core.PAdd) {
    BigInt acc = BigInt.zero;
    for (final q in p.parts) {
      final n = i(q);
      if (n == null) {
        return null;
      }
      final s = checkedAdd(acc, n);
      if (s == null) {
        return null;
      }
      acc = s;
    }
    return VI(acc);
  }
  if (p is core.PSub) {
    final a = i(p.a), b = i(p.b);
    if (a == null || b == null) {
      return null;
    }
    final d = checkedSub(a, b);
    return d == null ? null : VI(d);
  }
  if (p is core.PMul) {
    final tv = i(p.term);
    if (tv == null) {
      return null;
    }
    final m = checkedMul(p.coef, tv);
    return m == null ? null : VI(m);
  }
  if (p is core.PIte) {
    final c = t(p.c);
    if (c == null) {
      return null;
    }
    return c ? eval(p.t, x, y, pv, qv) : eval(p.e, x, y, pv, qv);
  }
  if (p is core.PLe) {
    final a = i(p.a), b = i(p.b);
    return a == null || b == null ? null : VB(a <= b);
  }
  if (p is core.PLt) {
    final a = i(p.a), b = i(p.b);
    return a == null || b == null ? null : VB(a < b);
  }
  if (p is core.PGe) {
    final a = i(p.a), b = i(p.b);
    return a == null || b == null ? null : VB(a >= b);
  }
  if (p is core.PGt) {
    final a = i(p.a), b = i(p.b);
    return a == null || b == null ? null : VB(a > b);
  }
  if (p is core.PEq) {
    final a = eval(p.a, x, y, pv, qv);
    final b = eval(p.b, x, y, pv, qv);
    return a == null || b == null ? null : VB(a == b);
  }
  if (p is core.PNEq) {
    final a = eval(p.a, x, y, pv, qv);
    final b = eval(p.b, x, y, pv, qv);
    return a == null || b == null ? null : VB(a != b);
  }
  if (p is core.PNot) {
    final a = t(p.inner);
    return a == null ? null : VB(!a);
  }
  if (p is core.PAnd) {
    var out = true;
    for (final q in p.parts) {
      final v = t(q);
      if (v == null) {
        return null;
      }
      out = out && v;
    }
    return VB(out);
  }
  if (p is core.POr) {
    var out = false;
    for (final q in p.parts) {
      final v = t(q);
      if (v == null) {
        return null;
      }
      out = out || v;
    }
    return VB(out);
  }
  if (p is core.PImplies) {
    final a = t(p.a), b = t(p.b);
    return a == null || b == null ? null : VB(!a || b);
  }
  throw StateError('unexpected $p');
}

bool holds(List<core.Predicate> asserts, BigInt x, BigInt y, bool p, bool q) =>
    asserts.every((a) => eval(a, x, y, p, q) == const VB(true));

Engine engine(List<core.Predicate> asserts) {
  final e = Engine();
  for (final (n, s) in [
    ('x', const core.SortInt()),
    ('y', const core.SortInt()),
    ('p', const core.SortBool()),
    ('q', const core.SortBool()),
  ]) {
    e.declareVar(n, s);
  }
  for (final a in asserts) {
    e.assertPred(a);
  }
  return e;
}

List<core.Predicate> theBox() => [
      for (final v in ['x', 'y']) ...[
        core.PGe(core.PVar(v), core.PInt(BigInt.from(-20))),
        core.PLe(core.PVar(v), core.PInt(BigInt.from(20))),
      ]
    ];
