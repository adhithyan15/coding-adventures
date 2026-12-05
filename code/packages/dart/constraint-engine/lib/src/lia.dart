/// LIA tactic — linear integer arithmetic solver.
///
/// A bounded Cooper algorithm (Omega test fragment): variable
/// elimination with interval propagation, exhaustive only when every
/// value is tried.
library;

import 'package:coding_adventures_constraint_core/constraint_core.dart' as core;

import 'engine.dart';

/// The LIA (linear integer arithmetic) solver tactic.
class LiaTactic {
  /// Solve [assertions] (conjunction) over [intVars] and [boolVars].
  ///
  /// Returns `SAT(model)`, `UNSAT`, or `Unknown(reason)`.
  static SolverResult solve(List<core.Predicate> assertions,
      List<String> intVars, List<String> boolVars) {
    // Flatten into a conjunction of linear constraints.
    final constraints = <core.Predicate>[];
    final pending = assertions.reversed.toList();
    while (pending.isNotEmpty) {
      final p = pending.removeLast();
      if (p is core.PAnd) {
        pending.addAll(p.parts.reversed);
      } else {
        constraints.add(p);
      }
    }

    // Start with an empty partial assignment and eliminate variables
    // one by one.
    final assignment = <String, BigInt>{};

    // Eliminate int variables first. A variable no constraint mentions
    // can take any value: it is not searched (searching it unboxed would
    // only turn a proof into Unknown), and the model gives it 0 / false.
    final mentioned = <String>{};
    for (final c in constraints) {
      mentioned.addAll(c.freeVars());
    }
    final allVars = [
      ...intVars,
      // Treat Bool vars as 0-or-1 integers.
      ...boolVars,
    ].where(mentioned.contains).toList();

    // LIA budget: limits the total number of `eliminate_all` calls to
    // prevent O(search_width^N) blowup when many variables are
    // unconstrained.
    const liaBudget = 2000000;
    // Tighten the search with bounds the constraints imply (interval
    // propagation over the linear atoms). Every derived bound is a
    // consequence of the constraints, so adding it changes no answer;
    // it only lets the search be exhaustive where it otherwise samples.
    final ints = intVars.toSet();
    switch (propagateIntervals(constraints, ints)) {
      case PropagatedContradiction():
        return const Unsat();
      case PropagatedBounds(:final bounds):
        constraints.addAll(bounds);
    }

    final budget = _Budget(liaBudget);
    final bools = boolVars.toSet();
    switch (_eliminateAll(constraints, allVars, bools, assignment, budget)) {
      case _Sat():
        // Build the model from the assignment.
        final model = Model();
        for (final name in intVars) {
          model.insert(name, ValueInt(assignment[name] ?? BigInt.zero));
        }
        for (final name in boolVars) {
          model.insert(name,
              ValueBool((assignment[name] ?? BigInt.zero) != BigInt.zero));
        }
        return Sat(model);
      case _Unsat():
        return const Unsat();
      case _Unknown(:final reason):
        return Unknown(reason);
    }
  }
}

/// Mutable budget counter.
class _Budget {
  _Budget(this.left);

  int left;
}

sealed class _EliminationResult {
  const _EliminationResult();
}

final class _Sat extends _EliminationResult {
  const _Sat();
}

final class _Unsat extends _EliminationResult {
  const _Unsat();
}

final class _Unknown extends _EliminationResult {
  const _Unknown(this.reason);

  final String reason;
}

/// Recursively eliminate variables from the constraint set.
_EliminationResult _eliminateAll(
    List<core.Predicate> constraints,
    List<String> vars,
    Set<String> bools,
    Map<String, BigInt> assignment,
    _Budget budget) {
  // Budget guard: prevent O(search_width^N) blowup.
  if (budget.left == 0) {
    return const _Unknown('LIA search budget exceeded');
  }
  budget.left -= 1;

  // Base case: no more variables — ground evaluation, three-valued.
  if (vars.isEmpty) {
    final model = _buildModel(assignment);
    var unknown = false;
    for (final p in constraints) {
      final t = truth(p, model);
      if (t == true) {
      } else if (t == false) {
        return const _Unsat();
      } else {
        unknown = true;
      }
    }
    return unknown
        ? const _Unknown(
            'a constraint could not be evaluated (overflow or unsupported term)')
        : const _Sat();
  }

  final variable = vars[0];
  final rest = vars.sublist(1);

  // Step 1: compute bounds on `var` given the current partial
  // assignment.
  BigInt? lb; // null = −∞
  BigInt? ub; // null = +∞
  final neqs = <BigInt>{}; // x ≠ k constraints
  final equalities = <BigInt>[]; // x = k constraints

  for (final constraint in constraints) {
    switch (_extractBound(constraint, variable, assignment)) {
      case _BoundLower(:final value):
        lb = lb == null || value > lb ? value : lb;
      case _BoundUpper(:final value):
        ub = ub == null || value < ub ? value : ub;
      case _BoundEquality(:final value):
        equalities.add(value);
      case _BoundDisequality(:final value):
        neqs.add(value);
      case _BoundIrrelevant():
        break;
      case _BoundUnsatisfiable():
        return const _Unsat();
      case _BoundUnknown():
        return const _Unknown(
            'a ground constraint could not be evaluated (overflow or unsupported term)');
      case _BoundComplex():
        // Can't extract a simple bound — fall back to interval search
        // heuristic after we do finish bounds gathering.
        break;
    }
  }

  // Step 2: resolve equalities first.
  if (equalities.isNotEmpty) {
    // All equalities must agree.
    final first = equalities[0];
    if (equalities.any((k) => k != first)) {
      return const _Unsat();
    }
    // Check consistency with bounds.
    if (lb != null && first < lb) {
      return const _Unsat();
    }
    if (ub != null && first > ub) {
      return const _Unsat();
    }
    // Disequalities must not match.
    if (neqs.contains(first)) {
      // The equality forces x = k but x ≠ k — UNSAT.
      return const _Unsat();
    }
    assignment[variable] = first;
    final result = _eliminateAll(constraints, rest, bools, assignment, budget);
    // Leave the assignment as it was found unless this is the model.
    if (result is! _Sat) {
      assignment.remove(variable);
    }
    return result;
  }

  // Step 3: decide which values to try, and whether trying them all
  // is a proof.
  final maxSearchWidth = BigInt.from(1000);

  final isBool = bools.contains(variable);
  if (lb != null && ub != null && lb > ub) {
    // Two real bounds that contradict: no integer fits. A proof.
    return const _Unsat();
  }
  final BigInt lo;
  final BigInt hi;
  final bool exhaustive;
  if (isBool) {
    lo = (lb ?? BigInt.zero) > BigInt.zero ? lb! : BigInt.zero;
    hi = (ub ?? BigInt.one) < BigInt.one ? ub! : BigInt.one;
    exhaustive = true;
  } else if (lb != null && ub != null) {
    final width = ub - lb;
    if (width <= maxSearchWidth) {
      lo = lb;
      hi = ub;
      exhaustive = true;
    } else {
      lo = lb;
      hi = _saturatingAdd(lb, maxSearchWidth);
      exhaustive = false;
    }
  } else if (lb != null) {
    lo = lb;
    hi = _saturatingAdd(lb, maxSearchWidth);
    exhaustive = false;
  } else if (ub != null) {
    lo = _saturatingSub(ub, maxSearchWidth);
    hi = ub;
    exhaustive = false;
  } else {
    lo = -maxSearchWidth ~/ BigInt.two;
    hi = maxSearchWidth ~/ BigInt.two;
    exhaustive = false;
  }

  // Step 4: enumerate the candidates, smallest magnitude first.
  final candidates = <BigInt>[];
  for (var v = lo; v <= hi; v += BigInt.one) {
    if (!neqs.contains(v)) {
      candidates.add(v);
    }
  }
  if (candidates.isEmpty) {
    // Every value in range is excluded by ≠ (or the Bool domain is cut
    // empty by its bounds). That is a proof only if the range was
    // everything the variable could be.
    return exhaustive
        ? const _Unsat()
        : _Unknown(
            'variable `$variable`: every sampled value in [$lo, $hi] is excluded by ≠ constraints');
  }
  // Stable by absolute value (the reference's stable sort).
  final order = {for (var i = 0; i < candidates.length; i++) candidates[i]: i};
  candidates.sort((a, b) {
    final c = a.abs().compareTo(b.abs());
    return c != 0 ? c : order[a]!.compareTo(order[b]!);
  });

  // Try each candidate. A child's UNSAT only means "this value fails";
  // a child's Unknown is remembered, and the search goes on, since a
  // later value may still give a model.
  String? unknown;
  for (final val in candidates) {
    assignment[variable] = val;
    final result = _eliminateAll(constraints, rest, bools, assignment, budget);
    assignment.remove(variable);
    if (result is _Sat) {
      assignment[variable] = val;
      return const _Sat();
    } else if (result is _Unknown) {
      unknown ??= result.reason;
    }
  }

  // No candidate worked.
  if (unknown != null) {
    return _Unknown(unknown);
  }
  if (exhaustive) {
    return const _Unsat();
  }
  return _Unknown(
      'variable `$variable`: no model among the sampled values [$lo, $hi], and the search there is not exhaustive (missing or distant bounds)');
}

BigInt _saturatingAdd(BigInt a, BigInt b) {
  final s = a + b;
  if (s < _minI128) {
    return _minI128;
  }
  if (s > _maxI128) {
    return _maxI128;
  }
  return s;
}

BigInt _saturatingSub(BigInt a, BigInt b) {
  final d = a - b;
  if (d < _minI128) {
    return _minI128;
  }
  if (d > _maxI128) {
    return _maxI128;
  }
  return d;
}

final BigInt _minI128 = -(BigInt.one << 127);
final BigInt _maxI128 = (BigInt.one << 127) - BigInt.one;

// ---------------------------------------------------------------------------
// Interval propagation
// ---------------------------------------------------------------------------

/// `Σ terms[v]·v + constant`, over integer variables.
///
/// Public for the reference's white-box propagation tests.
class Linear {
  Linear({Map<String, BigInt>? terms, BigInt? constant})
      : terms = terms ?? {},
        constant = constant ?? BigInt.zero;

  final Map<String, BigInt> terms;
  BigInt constant;
}

/// The linear form of an integer expression, or null if it is not
/// linear over [ints] or its coefficients overflow.
///
/// Public for the reference's white-box propagation tests.
Linear? linearize(core.Predicate p, Set<String> ints) {
  if (p is core.PInt) {
    return Linear(constant: p.value);
  }
  if (p is core.PVar && ints.contains(p.name)) {
    return Linear(terms: {p.name: BigInt.one});
  }
  if (p is core.PAdd) {
    var acc = Linear();
    for (final q in p.parts) {
      final l = linearize(q, ints);
      if (l == null) {
        return null;
      }
      final c = _combine(acc, l, BigInt.one);
      if (c == null) {
        return null;
      }
      acc = c;
    }
    return acc;
  }
  if (p is core.PSub) {
    final a = linearize(p.a, ints);
    final b = linearize(p.b, ints);
    if (a == null || b == null) {
      return null;
    }
    return _combine(a, b, BigInt.from(-1));
  }
  if (p is core.PMul) {
    final t = linearize(p.term, ints);
    if (t == null) {
      return null;
    }
    final terms = <String, BigInt>{};
    for (final entry in t.terms.entries) {
      final m = _checkedMul(entry.value, p.coef);
      if (m == null) {
        return null;
      }
      terms[entry.key] = m;
    }
    final c = _checkedMul(t.constant, p.coef);
    if (c == null) {
      return null;
    }
    return Linear(terms: terms, constant: c);
  }
  return null;
}

BigInt? _checkedMul(BigInt a, BigInt b) {
  final m = a * b;
  return (m < _minI128 || m > _maxI128) ? null : m;
}

/// `a + sign·b`, with overflow checks.
Linear? _combine(Linear a, Linear b, BigInt sign) {
  for (final entry in b.terms.entries) {
    final scaled = _checkedMul(entry.value, sign);
    if (scaled == null) {
      return null;
    }
    final e = (a.terms[entry.key] ?? BigInt.zero) + scaled;
    if (e < _minI128 || e > _maxI128) {
      return null;
    }
    a.terms[entry.key] = e;
  }
  final scaledConst = _checkedMul(b.constant, sign);
  if (scaledConst == null) {
    return null;
  }
  final c = a.constant + scaledConst;
  if (c < _minI128 || c > _maxI128) {
    return null;
  }
  a.constant = c;
  return a;
}

/// The atoms of [p], normalised to `form ≤ 0`.
///
/// Public for the reference's white-box propagation tests.
List<Linear> atomsLeZero(core.Predicate p, Set<String> ints) {
  Linear? diff(core.Predicate a, core.Predicate b, BigInt plus) {
    final la = linearize(a, ints);
    final lb = linearize(b, ints);
    if (la == null || lb == null) {
      return null;
    }
    final d = _combine(la, lb, BigInt.from(-1));
    if (d == null) {
      return null;
    }
    final c = d.constant + plus;
    // checked_add(plus) — plus is 0 or 1.
    if (c < _minI128 || c > _maxI128) {
      return null;
    }
    d.constant = c;
    return d;
  }

  final List<Linear?> out;
  if (p is core.PLe) {
    out = [diff(p.a, p.b, BigInt.zero)];
  } else if (p is core.PLt) {
    out = [diff(p.a, p.b, BigInt.one)]; // a < b ⇔ a − b + 1 ≤ 0
  } else if (p is core.PGe) {
    out = [diff(p.b, p.a, BigInt.zero)];
  } else if (p is core.PGt) {
    out = [diff(p.b, p.a, BigInt.one)];
  } else if (p is core.PEq) {
    out = [diff(p.a, p.b, BigInt.zero), diff(p.b, p.a, BigInt.zero)];
  } else if (p is core.PNot) {
    final inner = p.inner;
    // A negated comparison is the opposite comparison (integers are
    // totally ordered): ¬(a ≤ b) ⇔ a > b, and so on. (¬(a = b) bounds
    // nothing.)
    if (inner is core.PLe) {
      out = [diff(inner.b, inner.a, BigInt.one)];
    } else if (inner is core.PLt) {
      out = [diff(inner.b, inner.a, BigInt.zero)];
    } else if (inner is core.PGe) {
      out = [diff(inner.a, inner.b, BigInt.one)];
    } else if (inner is core.PGt) {
      out = [diff(inner.a, inner.b, BigInt.zero)];
    } else {
      out = [];
    }
  } else {
    out = [];
  }
  return [
    for (final l in out)
      if (l != null) l
  ];
}

/// `⌊a / b⌋` for `b ≠ 0`, or null on overflow.
///
/// Public for the reference's white-box propagation tests.
BigInt? floorDiv(BigInt a, BigInt b) {
  // checked_div fails only for MIN / -1.
  if (a == _minI128 && b == BigInt.from(-1)) {
    return null;
  }
  final q = a ~/ b;
  if (a.remainder(b) != BigInt.zero &&
      ((a < BigInt.zero) != (b < BigInt.zero))) {
    return q - BigInt.one;
  }
  return q;
}

/// `⌈a / b⌉` for `b ≠ 0`, or null on overflow.
///
/// Public for the reference's white-box propagation tests.
BigInt? ceilDiv(BigInt a, BigInt b) {
  if (a == _minI128 && b == BigInt.from(-1)) {
    return null;
  }
  final q = a ~/ b;
  if (a.remainder(b) != BigInt.zero &&
      ((a < BigInt.zero) == (b < BigInt.zero))) {
    return q + BigInt.one;
  }
  return q;
}

/// What interval propagation found.
///
/// Public for the reference's white-box propagation tests.
sealed class Propagated {
  const Propagated();
}

/// Implied bounds, as constraints (`x ≥ l`, `x ≤ u`).
final class PropagatedBounds extends Propagated {
  PropagatedBounds(this.bounds);

  final List<core.Predicate> bounds;
}

/// Some variable's implied interval is empty: the constraints are
/// UNSAT.
final class PropagatedContradiction extends Propagated {
  const PropagatedContradiction();
}

/// Derive the bounds the top-level linear atoms of [constraints]
/// imply.
///
/// Public for the reference's white-box propagation tests.
Propagated propagateIntervals(
    List<core.Predicate> constraints, Set<String> ints) {
  const maxRounds = 64;
  const maxTermVisits = 2000000;
  final atoms = <Linear>[];
  for (final c in constraints) {
    atoms.addAll(atomsLeZero(c, ints));
  }
  // Interval per variable: (lower, upper); null is unbounded.
  final iv = <String, (BigInt?, BigInt?)>{};
  var visits = 0;
  var stop = false;
  for (var round = 0; round < maxRounds && !stop; round++) {
    var changed = false;
    for (final atom in atoms) {
      visits += 2 * atom.terms.length;
      if (visits > maxTermVisits) {
        stop = true;
        break;
      }
      // min(aᵢ·xᵢ) for each term, or null when that term is unbounded
      // below (or overflows).
      BigInt? minOf(String x, BigInt a) {
        final bounds = iv[x];
        final lo = bounds?.$1;
        final hi = bounds?.$2;
        if (a > BigInt.zero) {
          return lo == null ? null : _checkedMul(a, lo);
        } else {
          return hi == null ? null : _checkedMul(a, hi);
        }
      }

      final mins = <(String, BigInt, BigInt?)>[];
      for (final entry in atom.terms.entries) {
        if (entry.value != BigInt.zero) {
          mins.add((entry.key, entry.value, minOf(entry.key, entry.value)));
        }
      }
      final unbounded = mins.where((m) => m.$3 == null).length;
      if (unbounded > 1) {
        continue; // every variable has another unbounded term beside it
      }
      // c + Σ of the finite minimums.
      BigInt? finite = atom.constant;
      for (final m in mins) {
        if (m.$3 != null) {
          if (finite == null) {
            break;
          }
          final s = finite + m.$3!;
          finite = (s < _minI128 || s > _maxI128) ? null : s;
        }
      }
      if (finite == null) {
        continue;
      }
      for (final m in mins) {
        final xj = m.$1, aj = m.$2, minJ = m.$3;
        // S = Σ_{i≠j} min(aᵢ·xᵢ) + c
        final BigInt? s;
        if (unbounded == 0 && minJ != null) {
          final d = finite - minJ;
          s = (d < _minI128 || d > _maxI128) ? null : d;
        } else if (unbounded == 1 && minJ == null) {
          s = finite; // xⱼ is the one unbounded term
        } else {
          s = null; // another term is unbounded
        }
        // aⱼ·xⱼ ≤ −S
        if (s == null || s == _minI128) {
          continue; // checked_neg fails on MIN
        }
        final rhs = -s;
        var entry = iv[xj] ?? (null, null);
        if (aj > BigInt.zero) {
          final u = floorDiv(rhs, aj);
          if (u != null && (entry.$2 == null || u < entry.$2!)) {
            entry = (entry.$1, u);
            iv[xj] = entry;
            changed = true;
          }
        } else {
          final l = ceilDiv(rhs, aj);
          if (l != null && (entry.$1 == null || l > entry.$1!)) {
            entry = (l, entry.$2);
            iv[xj] = entry;
            changed = true;
          }
        }
        final e = iv[xj];
        if (e != null && e.$1 != null && e.$2 != null && e.$1! > e.$2!) {
          return const PropagatedContradiction();
        }
      }
    }
    if (!changed) {
      break;
    }
  }
  final names = iv.keys.toList()..sort();
  final bounds = <core.Predicate>[];
  for (final v in names) {
    final (lo, hi) = iv[v]!;
    final variable = core.PVar(v);
    if (lo != null) {
      bounds.add(core.PGe(variable, core.PInt(lo)));
    }
    if (hi != null) {
      bounds.add(core.PLe(variable, core.PInt(hi)));
    }
  }
  return PropagatedBounds(bounds);
}

/// Build a `Model` (for evaluation) from an `assignment` map.
Model _buildModel(Map<String, BigInt> assignment) {
  final m = Model();
  for (final entry in assignment.entries) {
    m.insert(entry.key, ValueInt(entry.value));
  }
  return m;
}

// ---------------------------------------------------------------------------
// Bound extraction
// ---------------------------------------------------------------------------

/// What a single constraint says about the target variable.
sealed class _BoundInfo {
  const _BoundInfo();
}

/// `var ≥ n` (lower bound).
final class _BoundLower extends _BoundInfo {
  const _BoundLower(this.value);

  final BigInt value;
}

/// `var ≤ n` (upper bound).
final class _BoundUpper extends _BoundInfo {
  const _BoundUpper(this.value);

  final BigInt value;
}

/// `var = n` (equality).
final class _BoundEquality extends _BoundInfo {
  const _BoundEquality(this.value);

  final BigInt value;
}

/// `var ≠ n` (disequality).
final class _BoundDisequality extends _BoundInfo {
  const _BoundDisequality(this.value);

  final BigInt value;
}

/// Constraint doesn't mention `var` and is already satisfied (or is
/// irrelevant given the current partial assignment).
final class _BoundIrrelevant extends _BoundInfo {
  const _BoundIrrelevant();
}

/// Constraint doesn't mention `var` and is *not* satisfied.
final class _BoundUnsatisfiable extends _BoundInfo {
  const _BoundUnsatisfiable();
}

/// Constraint doesn't mention `var` and is ground, but cannot be
/// evaluated (an overflow, an unsupported term).
final class _BoundUnknown extends _BoundInfo {
  const _BoundUnknown();
}

/// Constraint is too complex to extract a simple bound.
final class _BoundComplex extends _BoundInfo {
  const _BoundComplex();
}

/// Try to extract bound information on [variable] from [constraint]
/// given the current partial [assignment].
_BoundInfo _extractBound(core.Predicate constraint, String variable,
    Map<String, BigInt> assignment) {
  // Evaluate any sub-expression that doesn't mention `var` to a
  // constant. Then classify the remaining relation.
  if (constraint is core.PLe) {
    return _extractCmp(
        constraint.a, constraint.b, variable, assignment, _CmpOp.le);
  }
  if (constraint is core.PLt) {
    return _extractCmp(
        constraint.a, constraint.b, variable, assignment, _CmpOp.lt);
  }
  if (constraint is core.PGe) {
    return _extractCmp(
        constraint.a, constraint.b, variable, assignment, _CmpOp.ge);
  }
  if (constraint is core.PGt) {
    return _extractCmp(
        constraint.a, constraint.b, variable, assignment, _CmpOp.gt);
  }
  if (constraint is core.PEq) {
    return _extractEq(constraint.a, constraint.b, variable, assignment, false);
  }
  if (constraint is core.PNEq) {
    return _extractEq(constraint.a, constraint.b, variable, assignment, true);
  }

  // (No `And` arm: `LiaTactic.solve` flattens conjunctions before the
  // search, so every constraint reaching here is a single conjunct.)

  // ─── Bool literal ─────────────────────────────────────────────
  if (constraint is core.PBool) {
    return constraint.value
        ? const _BoundIrrelevant()
        : const _BoundUnsatisfiable();
  }

  // ─── If the constraint doesn't mention `var`, defer or evaluate ──
  if (!mentionsVar(constraint, variable)) {
    // Only evaluate if the constraint is fully ground (all vars
    // it mentions are already assigned). If any variable is
    // unbound, return Irrelevant and re-check at the base case.
    if (_isGroundUnder(constraint, assignment)) {
      final model = _buildModel(assignment);
      final t = truth(constraint, model);
      if (t == true) {
        return const _BoundIrrelevant();
      }
      if (t == false) {
        return const _BoundUnsatisfiable();
      }
      return const _BoundUnknown();
    } else {
      return const _BoundIrrelevant(); // not yet ground — defer
    }
  }
  return const _BoundComplex();
}

enum _CmpOp { le, lt, ge, gt }

/// Extract a bound from `lhs ⊙ rhs` where exactly one side is (or
/// linearly contains) `var`.
_BoundInfo _extractCmp(core.Predicate lhs, core.Predicate rhs, String variable,
    Map<String, BigInt> assignment, _CmpOp op) {
  // Try: var ⊙ const_rhs
  if (_isVarRef(lhs, variable)) {
    final rhsVal = evalAsConst(rhs, assignment);
    if (rhsVal != null) {
      switch (op) {
        case _CmpOp.le:
          return _BoundUpper(rhsVal);
        // x < n  ≡  x ≤ n−1  (integers).
        // If n = i128::MIN then x < i128::MIN has no solution.
        case _CmpOp.lt:
          return rhsVal == _minI128
              ? const _BoundUnsatisfiable()
              : _BoundUpper(rhsVal - BigInt.one);
        case _CmpOp.ge:
          return _BoundLower(rhsVal);
        // x > n  ≡  x ≥ n+1  (integers).
        // If n = i128::MAX then x > i128::MAX has no solution.
        case _CmpOp.gt:
          return rhsVal == _maxI128
              ? const _BoundUnsatisfiable()
              : _BoundLower(rhsVal + BigInt.one);
      }
    }
  }
  // Try: const_lhs ⊙ var  (flip the operator)
  if (_isVarRef(rhs, variable)) {
    final lhsVal = evalAsConst(lhs, assignment);
    if (lhsVal != null) {
      switch (op) {
        case _CmpOp.le:
          return _BoundLower(lhsVal); // lhs ≤ x ≡ x ≥ lhs
        // lhs < x  ≡  x ≥ lhs+1.  If lhs = i128::MAX no integer x satisfies this.
        case _CmpOp.lt:
          return lhsVal == _maxI128
              ? const _BoundUnsatisfiable()
              : _BoundLower(lhsVal + BigInt.one);
        case _CmpOp.ge:
          return _BoundUpper(lhsVal);
        // lhs > x  ≡  x ≤ lhs−1.  If lhs = i128::MIN no integer x satisfies this.
        case _CmpOp.gt:
          return lhsVal == _minI128
              ? const _BoundUnsatisfiable()
              : _BoundUpper(lhsVal - BigInt.one);
      }
    }
  }
  // Check if the constraint mentions `var` at all.
  if (!mentionsVar(lhs, variable) && !mentionsVar(rhs, variable)) {
    // Constraint is over other variables. Evaluate only if every
    // variable it mentions is already in the assignment. If not,
    // defer: return Irrelevant and let the constraint be
    // re-evaluated once the other variables are assigned.
    final lv = evalAsConst(lhs, assignment);
    final rv = evalAsConst(rhs, assignment);
    if (lv == null || rv == null) {
      return const _BoundIrrelevant(); // not ground yet — defer
    }
    final ok = switch (op) {
      _CmpOp.le => lv <= rv,
      _CmpOp.lt => lv < rv,
      _CmpOp.ge => lv >= rv,
      _CmpOp.gt => lv > rv,
    };
    return ok ? const _BoundIrrelevant() : const _BoundUnsatisfiable();
  }
  return const _BoundComplex();
}

/// Extract equality or disequality information.
_BoundInfo _extractEq(core.Predicate lhs, core.Predicate rhs, String variable,
    Map<String, BigInt> assignment, bool negated) {
  if (_isVarRef(lhs, variable)) {
    final rhsVal = evalAsConst(rhs, assignment);
    if (rhsVal != null) {
      return negated ? _BoundDisequality(rhsVal) : _BoundEquality(rhsVal);
    }
  }
  if (_isVarRef(rhs, variable)) {
    final lhsVal = evalAsConst(lhs, assignment);
    if (lhsVal != null) {
      return negated ? _BoundDisequality(lhsVal) : _BoundEquality(lhsVal);
    }
  }
  if (!mentionsVar(lhs, variable) && !mentionsVar(rhs, variable)) {
    // Same deferral logic as in extract_cmp: only evaluate if ground.
    final lv = evalAsConst(lhs, assignment);
    final rv = evalAsConst(rhs, assignment);
    if (lv == null || rv == null) {
      return const _BoundIrrelevant(); // not ground yet — defer
    }
    final ok = negated ? lv != rv : lv == rv;
    return ok ? const _BoundIrrelevant() : const _BoundUnsatisfiable();
  }
  return const _BoundComplex();
}

// ---------------------------------------------------------------------------
// Predicate helpers
// ---------------------------------------------------------------------------

/// Return `true` if [p] is exactly `Var(name)`.
///
/// Public for the reference's white-box helper tests.
bool _isVarRef(core.Predicate p, String name) =>
    p is core.PVar && p.name == name;

/// Return `true` if [p] contains any reference to [name].
///
/// Public for the reference's white-box helper tests.
bool mentionsVar(core.Predicate p, String name) {
  if (p is core.PVar) {
    return p.name == name;
  }
  if (p is core.PBool || p is core.PInt || p is core.PReal) {
    return false;
  }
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
    return parts.any((q) => mentionsVar(q, name));
  }
  if (p is core.PNot) {
    return mentionsVar(p.inner, name);
  }
  if (p is core.PMul) {
    return mentionsVar(p.term, name);
  }
  if (p is core.PImplies ||
      p is core.PIff ||
      p is core.PEq ||
      p is core.PNEq ||
      p is core.PSub ||
      p is core.PLe ||
      p is core.PLt ||
      p is core.PGe ||
      p is core.PGt) {
    final (core.Predicate, core.Predicate) ab = _mPair(p);
    return mentionsVar(ab.$1, name) || mentionsVar(ab.$2, name);
  }
  if (p is core.PIte) {
    return mentionsVar(p.c, name) ||
        mentionsVar(p.t, name) ||
        mentionsVar(p.e, name);
  }
  if (p is core.PApply) {
    return p.args.any((a) => mentionsVar(a, name));
  }
  if (p is core.PForall || p is core.PExists) {
    final String boundVar;
    final core.Predicate body;
    if (p is core.PForall) {
      boundVar = p.variable;
      body = p.body;
    } else {
      // ignore: unnecessary_cast
      final exists = p as core.PExists;
      boundVar = exists.variable;
      body = exists.body;
    }
    return boundVar != name && mentionsVar(body, name);
  }
  if (p is core.PSelect) {
    return mentionsVar(p.arr, name) || mentionsVar(p.idx, name);
  }
  if (p is core.PStore) {
    return mentionsVar(p.arr, name) ||
        mentionsVar(p.idx, name) ||
        mentionsVar(p.val, name);
  }
  return false;
}

(core.Predicate, core.Predicate) _mPair(core.Predicate p) {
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
  // ignore: unnecessary_cast
  final gt = p as core.PGt;
  return (gt.a, gt.b);
}

/// Return `true` if every `Var` referenced in [p] is present in
/// [assignment].
bool _isGroundUnder(core.Predicate p, Map<String, BigInt> assignment) {
  if (p is core.PVar) {
    return assignment.containsKey(p.name);
  }
  if (p is core.PBool || p is core.PInt || p is core.PReal) {
    return true;
  }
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
    return parts.every((q) => _isGroundUnder(q, assignment));
  }
  if (p is core.PNot) {
    return _isGroundUnder(p.inner, assignment);
  }
  if (p is core.PMul) {
    return _isGroundUnder(p.term, assignment);
  }
  if (p is core.PImplies ||
      p is core.PIff ||
      p is core.PEq ||
      p is core.PNEq ||
      p is core.PSub ||
      p is core.PLe ||
      p is core.PLt ||
      p is core.PGe ||
      p is core.PGt) {
    final (core.Predicate, core.Predicate) ab = _mPair(p);
    return _isGroundUnder(ab.$1, assignment) &&
        _isGroundUnder(ab.$2, assignment);
  }
  if (p is core.PIte) {
    return _isGroundUnder(p.c, assignment) &&
        _isGroundUnder(p.t, assignment) &&
        _isGroundUnder(p.e, assignment);
  }
  if (p is core.PApply) {
    return p.args.every((a) => _isGroundUnder(a, assignment));
  }
  if (p is core.PForall || p is core.PExists) {
    final core.Predicate body;
    if (p is core.PForall) {
      body = p.body;
    } else {
      // ignore: unnecessary_cast
      body = (p as core.PExists).body;
    }
    return _isGroundUnder(body, assignment);
  }
  if (p is core.PSelect) {
    return _isGroundUnder(p.arr, assignment) &&
        _isGroundUnder(p.idx, assignment);
  }
  if (p is core.PStore) {
    return _isGroundUnder(p.arr, assignment) &&
        _isGroundUnder(p.idx, assignment) &&
        _isGroundUnder(p.val, assignment);
  }
  return true;
}

/// Try to evaluate [p] to a concrete integer given [assignment].
/// Returns null if the expression is not a ground integer expression
/// under the partial assignment.
///
/// Public for the reference's white-box helper tests.
BigInt? evalAsConst(core.Predicate p, Map<String, BigInt> assignment) {
  if (p is core.PInt) {
    return p.value;
  }
  if (p is core.PVar) {
    return assignment[p.name];
  }
  if (p is core.PAdd) {
    var sum = BigInt.zero;
    for (final part in p.parts) {
      final v = evalAsConst(part, assignment);
      if (v == null) {
        return null;
      }
      final s = sum + v;
      if (s < _minI128 || s > _maxI128) {
        return null;
      }
      sum = s;
    }
    return sum;
  }
  if (p is core.PSub) {
    final av = evalAsConst(p.a, assignment);
    final bv = evalAsConst(p.b, assignment);
    if (av == null || bv == null) {
      return null;
    }
    final d = av - bv;
    return (d < _minI128 || d > _maxI128) ? null : d;
  }
  if (p is core.PMul) {
    final tv = evalAsConst(p.term, assignment);
    if (tv == null) {
      return null;
    }
    final m = p.coef * tv;
    return (m < _minI128 || m > _maxI128) ? null : m;
  }
  if (p is core.PIte) {
    final model = _buildModel(assignment);
    // A condition that cannot be evaluated yet (unassigned
    // variables, overflow) means "not a constant yet": defer.
    final c = truth(p.c, model);
    if (c == null) {
      return null;
    }
    return c ? evalAsConst(p.t, assignment) : evalAsConst(p.e, assignment);
  }
  return null;
}
