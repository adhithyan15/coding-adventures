/// The old DPLL, kept as a test oracle.
///
/// Until VER09 this was `SatTactic`'s solver. It shares no code with
/// `cdcl-sat`, so the adapter's tests run both on the same random
/// formulas and require the same answer.
library;

import 'package:coding_adventures_constraint_engine/constraint_engine.dart';

/// Solve [clauses]: an assignment if SAT, null if UNSAT.
///
/// Throws if the budget runs out, which no test formula should
/// cause.
Map<String, bool>? dpllSolve(List<List<Literal>> clauses) {
  final assignment = <String, bool>{};
  final budget = _Budget(1000000);
  switch (_dpll(clauses, assignment, budget)) {
    case _Sat():
      return assignment;
    case _Unsat():
      return null;
    case _Unknown(:final reason):
      throw StateError('DPLL oracle gave up: $reason');
  }
}

class _Budget {
  _Budget(this.left);

  int left;
}

sealed class _DpllResult {
  const _DpllResult();
}

final class _Sat extends _DpllResult {
  const _Sat();
}

final class _Unsat extends _DpllResult {
  const _Unsat();
}

final class _Unknown extends _DpllResult {
  const _Unknown(this.reason);

  final String reason;
}

_DpllResult _dpll(
    List<List<Literal>> clauses, Map<String, bool> assignment, _Budget budget) {
  if (budget.left == 0) {
    return const _Unknown('DPLL node budget exceeded');
  }
  budget.left -= 1;

  // Step 1: unit propagation.
  var (owned, forced) = _unitPropagate(clauses);
  assignment.addAll(forced);

  // Check for contradictions (empty clause) or satisfaction (no clauses).
  if (owned.any((c) => c.isEmpty)) {
    return const _Unsat();
  }
  if (owned.isEmpty) {
    return const _Sat();
  }

  // Step 2: pure literal elimination.
  final pure = _findPureLiterals(owned);
  for (final entry in pure.entries) {
    assignment[entry.key] = entry.value;
    owned = _simplifyClauses(owned, entry.key, entry.value);
  }

  if (owned.isEmpty) {
    return const _Sat();
  }
  if (owned.any((c) => c.isEmpty)) {
    return const _Unsat();
  }

  // Step 3: choose an unassigned variable and branch.
  final branchVar = _chooseVariable(owned, assignment);
  if (branchVar == null) {
    // All variables assigned — check if satisfied.
    return const _Sat();
  }

  // Try branch_var = true.
  {
    final a = Map<String, bool>.of(assignment);
    final simplified = _simplifyClauses(owned, branchVar, true);
    a[branchVar] = true;
    final r = _dpll(simplified, a, budget);
    if (r is _Sat) {
      assignment
        ..clear()
        ..addAll(a);
      return const _Sat();
    }
    if (r is _Unknown) {
      return r;
    }
    // try false branch
  }

  // Try branch_var = false.
  {
    final a = Map<String, bool>.of(assignment);
    final simplified = _simplifyClauses(owned, branchVar, false);
    a[branchVar] = false;
    final r = _dpll(simplified, a, budget);
    if (r is _Sat) {
      assignment
        ..clear()
        ..addAll(a);
      return const _Sat();
    }
    if (r is _Unknown) {
      return r;
    }
    // backtrack — both branches failed
  }

  return const _Unsat();
}

/// Unit propagation: repeatedly find unit clauses and propagate.
///
/// Returns (simplified_clauses, forced_assignments).
(List<List<Literal>>, Map<String, bool>) _unitPropagate(
    List<List<Literal>> clauses) {
  var current = [for (final c in clauses) List<Literal>.of(c)];
  final forced = <String, bool>{};

  while (true) {
    Literal? unit;
    for (final c in current) {
      if (c.length == 1) {
        unit = c[0];
        break;
      }
    }
    if (unit == null) {
      break;
    }

    // Force this literal.
    forced[unit.variable] = unit.positive;
    current = _simplifyClauses(current, unit.variable, unit.positive);

    if (current.any((c) => c.isEmpty)) {
      break; // Contradiction found — let dpll handle it.
    }
  }

  return (current, forced);
}

/// Pure-literal elimination: find variables that appear in only one
/// polarity.
Map<String, bool> _findPureLiterals(List<List<Literal>> clauses) {
  final pos = <String>{};
  final neg = <String>{};

  for (final clause in clauses) {
    for (final lit in clause) {
      if (lit.positive) {
        pos.add(lit.variable);
      } else {
        neg.add(lit.variable);
      }
    }
  }

  final pure = <String, bool>{};
  for (final v in pos) {
    if (!neg.contains(v)) {
      pure[v] = true;
    }
  }
  for (final v in neg) {
    if (!pos.contains(v)) {
      pure[v] = false;
    }
  }
  return pure;
}

/// Simplify [clauses] by setting [variable] = [val].
List<List<Literal>> _simplifyClauses(
    List<List<Literal>> clauses, String variable, bool val) {
  final out = <List<Literal>>[];
  for (final clause in clauses) {
    // Does this clause contain the satisfied literal?
    if (clause.any((l) => l.variable == variable && l.positive == val)) {
      continue; // Clause satisfied — drop it.
    }
    // Remove the falsified literal from the clause.
    out.add([
      for (final l in clause)
        if (!(l.variable == variable && l.positive != val)) l
    ]);
  }
  return out;
}

/// Pick the first unassigned variable from the clauses.
String? _chooseVariable(
    List<List<Literal>> clauses, Map<String, bool> assignment) {
  for (final clause in clauses) {
    for (final lit in clause) {
      if (!assignment.containsKey(lit.variable)) {
        return lit.variable;
      }
    }
  }
  return null;
}
