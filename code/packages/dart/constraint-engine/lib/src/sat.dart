/// SAT tactic — Boolean satisfiability through `cdcl-sat`.
///
/// An adapter: the search is the CDCL solver; this module only
/// translates predicates (via CNF) to named clauses and back.
library;

import 'package:coding_adventures_cdcl_sat/cdcl_sat.dart' as cdcl;
import 'package:coding_adventures_constraint_core/constraint_core.dart' as core;

import 'engine.dart';

/// Conflicts the CDCL search may spend before answering `Unknown`.
const int conflictBudget = 1000000;

/// The largest negation normal form, in nodes, the tactic will
/// build.
const int maxNnfNodes = 100000;

/// A named literal: a variable, positive or negative.
///
/// Public for the reference's white-box clause tests.
final class Literal {
  const Literal._({required this.variable, required this.positive});

  /// A positive literal.
  factory Literal.pos(String variable) =>
      Literal._(variable: variable, positive: true);

  /// A negative literal.
  factory Literal.neg(String variable) =>
      Literal._(variable: variable, positive: false);

  final String variable;
  final bool positive;

  @override
  bool operator ==(Object other) =>
      other is Literal &&
      other.variable == variable &&
      other.positive == positive;

  @override
  int get hashCode => Object.hash(variable, positive);

  @override
  String toString() => 'Literal { var: "$variable", positive: $positive }';
}

/// The answer for a set of named clauses.
///
/// Public for the reference's white-box clause tests.
sealed class ClauseAnswer {
  const ClauseAnswer();
}

/// SAT, with a value for every variable that occurs in a clause.
final class ClauseSat extends ClauseAnswer {
  ClauseSat(Map<String, bool> values) : values = Map.of(values);

  final Map<String, bool> values;

  @override
  bool operator ==(Object other) =>
      other is ClauseSat &&
      other.values.length == values.length &&
      values.entries.every((e) => other.values[e.key] == e.value);

  @override
  int get hashCode => Object.hashAllUnordered(
      values.entries.map((e) => Object.hash(e.key, e.value)));
}

/// UNSAT.
final class ClauseUnsat extends ClauseAnswer {
  const ClauseUnsat();

  @override
  bool operator ==(Object other) => other is ClauseUnsat;

  @override
  int get hashCode => 0xc1a5e;
}

/// The budget ran out.
final class ClauseUnknown extends ClauseAnswer {
  const ClauseUnknown(this.reason);

  final String reason;

  @override
  bool operator ==(Object other) =>
      other is ClauseUnknown && other.reason == reason;

  @override
  int get hashCode => reason.hashCode;
}

/// The Boolean SAT tactic.
///
/// Solves conjunctions of Boolean predicates with the `cdcl-sat`
/// solver.
class SatTactic {
  /// Solve the conjunction of [assertions] over [boolVars].
  static SolverResult solve(
      List<core.Predicate> assertions, List<String> boolVars) {
    // Fast paths.
    if (assertions.isEmpty) {
      final model = Model();
      for (final v in boolVars) {
        model.insert(v, const ValueBool(false));
      }
      return Sat(model);
    }

    // Reject predicates that are too deep for the recursive passes
    // (to_nnf, to_cnf, …) — a deeply nested tree can overflow the
    // OS thread stack.
    for (final p in assertions) {
      if (core.depthOf(p) > core.maxPredicateDepth) {
        return Unknown('predicate depth exceeds MAX_PREDICATE_DEPTH '
            '(${core.maxPredicateDepth}); refusing to recurse to avoid stack overflow');
      }
    }

    // Refuse predicates whose negation normal form would be huge.
    var total = 0;
    for (final p in assertions) {
      total = _saturatingAdd(total, nnfSizeBound(p));
    }
    if (total > maxNnfNodes) {
      return Unknown('predicate would expand past MAX_NNF_NODES '
          '($maxNnfNodes) nodes in negation normal form; refusing to expand '
          '(nested Iff doubles at each level)');
    }

    // Convert every assertion to CNF and collect clauses.
    final clauses = <List<Literal>>[];
    for (final p in assertions) {
      core.Predicate cnf;
      try {
        cnf = p.toCnf();
      } on FormatException catch (e) {
        return Unknown(e.message);
      }
      try {
        clauses.addAll(collectClauses(cnf));
      } on _NotCnf catch (e) {
        return Unknown(e.reason);
      }
    }

    switch (solveClauses(clauses, conflictBudget)) {
      case ClauseSat(:final values):
        final model = Model();
        for (final v in boolVars) {
          model.insert(v, ValueBool(values[v] ?? false));
        }
        return Sat(model);
      case ClauseUnsat():
        return const Unsat();
      // Reachable only past the 1M-conflict budget: probed with
      // PHP(10) (Unknown in 8.5 min) and random 3-SAT at 350
      // variables (Unknown in ~4.5 min), both too slow for the
      // committed suite. The `ClauseUnknown` construction itself
      // is covered through `solveClauses` with a tiny budget.
      // coverage:ignore-start
      case ClauseUnknown(:final reason):
        return Unknown(reason);
      // coverage:ignore-end
    }
  }
}

/// Internal signal for "not CNF" (the reference uses `Err(String)`).
final class _NotCnf implements Exception {
  const _NotCnf(this.reason);

  final String reason;
}

int _saturatingAdd(int a, int b) {
  // Operands are always non-negative here; a wrapped sum goes
  // negative.
  final s = a + b;
  return s < 0 ? 0x7FFFFFFFFFFFFFFF : s;
}

/// An upper bound on the node count of `p.toNnf()`, computed without
/// building it, in time linear in the size of `p`.
///
/// Public for the reference's white-box bound tests.
int nnfSizeBound(core.Predicate p) {
  int sum(List<core.Predicate> ps) {
    var acc = 4;
    for (final q in ps) {
      acc = _saturatingAdd(acc, nnfSizeBound(q));
    }
    return acc;
  }

  if (p is core.PBool || p is core.PVar || p is core.PInt || p is core.PReal) {
    // A leaf may come out wrapped in a `Not` (a negated copy inside
    // an `Iff` expansion), so it is charged two nodes.
    return 2;
  }
  if (p is core.PIff) {
    final s = sum([p.a, p.b]);
    return _saturatingMul(s, 2);
  }
  if (p is core.PAnd) {
    return sum(p.parts);
  }
  if (p is core.POr) {
    return sum(p.parts);
  }
  if (p is core.PAdd) {
    return sum(p.parts);
  }
  if (p is core.PApply) {
    return sum(p.args);
  }
  if (p is core.PNot) {
    return sum([p.inner]);
  }
  if (p is core.PMul) {
    return sum([p.term]);
  }
  if (p is core.PForall) {
    return sum([p.body]);
  }
  if (p is core.PExists) {
    return sum([p.body]);
  }
  if (p is core.PImplies) {
    return sum([p.a, p.b]);
  }
  if (p is core.PEq) {
    return sum([p.a, p.b]);
  }
  if (p is core.PNEq) {
    return sum([p.a, p.b]);
  }
  if (p is core.PSub) {
    return sum([p.a, p.b]);
  }
  if (p is core.PLe) {
    return sum([p.a, p.b]);
  }
  if (p is core.PLt) {
    return sum([p.a, p.b]);
  }
  if (p is core.PGe) {
    return sum([p.a, p.b]);
  }
  if (p is core.PGt) {
    return sum([p.a, p.b]);
  }
  if (p is core.PSelect) {
    return sum([p.arr, p.idx]);
  }
  if (p is core.PIte) {
    return sum([p.c, p.t, p.e]);
  }
  // PStore (the only remaining shape; the reference's `_` arm for
  // future variants cannot occur in a sealed hierarchy).
  // ignore: unnecessary_cast
  final store = p as core.PStore;
  return sum([store.arr, store.idx, store.val]);
}

int _saturatingMul(int a, int b) {
  // The zero guard keeps the `~/` below total; the only caller
  // passes `(bound, 2)` with `bound >= 4`, so the true side is
  // unreachable in practice.
  // coverage:ignore-start
  if (a == 0 || b == 0) {
    return 0;
  }
  // coverage:ignore-end
  if (a > 0x7FFFFFFFFFFFFFFF ~/ b) {
    return 0x7FFFFFFFFFFFFFFF;
  }
  return a * b;
}

/// Give each variable name a solver variable (in first-appearance
/// order, so the numbering is deterministic), load the clauses, and
/// solve with at most [budget] conflicts.
///
/// Public for the reference's white-box clause tests.
ClauseAnswer solveClauses(List<List<Literal>> clauses, int budget) {
  final solver = cdcl.Solver();
  final index = <String, cdcl.Var>{};
  final names = <String>[];
  for (final clause in clauses) {
    final lits = <cdcl.Lit>[];
    for (final l in clause) {
      var v = index[l.variable];
      if (v == null) {
        v = solver.newVar();
        index[l.variable] = v;
        names.add(l.variable);
      }
      lits.add(v.lit(!l.positive));
    }
    solver.addClause(lits);
  }
  solver.setConflictBudget(budget);
  switch (solver.solve()) {
    case cdcl.SolveResult.Sat:
      final model = solver.model();
      return ClauseSat({
        for (var i = 0; i < names.length; i++) names[i]: model[i],
      });
    case cdcl.SolveResult.Unsat:
      return const ClauseUnsat();
    case cdcl.SolveResult.Unknown:
      return ClauseUnknown(
          'CDCL conflict budget ($budget) exhausted before an answer');
  }
}

/// Collect clauses from a CNF predicate.
///
/// CNF is an `And` of `Or`s of literals. Throws a private
/// [_NotCnf] carrying the reason if the predicate contains
/// sub-expressions that can't be reduced to literals.
///
/// Public for the reference's white-box clause tests.
List<List<Literal>> collectClauses(core.Predicate p) {
  // Single literal (no And, no Or wrapper).
  if (p is core.PVar) {
    return [
      [Literal.pos(p.name)]
    ];
  }
  if (p is core.PNot) {
    final inner = p.inner;
    if (inner is core.PVar) {
      return [
        [Literal.neg(inner.name)]
      ];
    }
    throw _NotCnf('Not(${debugPredicate(inner)}) is not a CNF literal — '
        'the formula may not be boolean-only');
  }
  if (p is core.PBool) {
    if (p.value) {
      return []; // trivially satisfied, no clause needed
    }
    return [[]]; // empty clause = contradiction
  }
  if (p is core.PAnd) {
    final out = <List<Literal>>[];
    for (final part in p.parts) {
      out.addAll(collectClauses(part));
    }
    return out;
  }
  if (p is core.POr) {
    final clause = <Literal>[];
    for (final part in p.parts) {
      if (part is core.PVar) {
        clause.add(Literal.pos(part.name));
      } else if (part is core.PNot) {
        final inner = part.inner;
        if (inner is core.PVar) {
          clause.add(Literal.neg(inner.name));
        } else {
          throw _NotCnf(
              'Not(${debugPredicate(inner)}) inside Or is not a CNF literal');
        }
      } else if (part is core.PBool) {
        if (part.value) {
          return []; // clause trivially true
        }
        // false literal — skip
      } else {
        throw _NotCnf(
            'non-literal ${debugPredicate(part)} inside Or — formula not in CNF');
      }
    }
    return [clause];
  }
  throw _NotCnf('predicate ${debugPredicate(p)} is not boolean-CNF');
}
