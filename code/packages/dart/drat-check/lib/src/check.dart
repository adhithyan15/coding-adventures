/// The checking core: clause database, unit propagation, RUP/RAT,
/// and the forward proof replay.
///
/// This library is the trusted kernel. Everything the verified
/// shipping program labels `proved` at the SAT level rests on it.
///
/// [Database], [Outcome], and [runCheck] are public so the
/// reference's own white-box tests port directly; the reference
/// keeps them crate-internal. Behavior is identical either way.
library;

import 'parse.dart';

// ─── Database ─────────────────────────────────────────────────────────────

/// The truth value of [lit] under [value]: 1 true, -1 false, 0 unset.
int _litValue(List<int> value, int lit) {
  final v = value[litVar(lit)];
  return lit & 1 == 1 ? -v : v;
}

/// Sorted and de-duplicated: the identity of a clause as a set.
List<int> _contentKey(List<int> lits) {
  final key = List<int>.of(lits)..sort();
  return key.toSet().toList();
}

/// The clause database and the scratch assignment used by RUP checks.
class Database {
  /// An empty database over variables `0..numVars` with work budget
  /// [maxWork].
  Database(int numVars, this.maxWork)
      : watches = [for (var i = 0; i < 2 * numVars; i++) <int>[]],
        value = List<int>.filled(numVars, 0);

  /// `watches[lit]`: clauses watching `lit`. May hold deleted
  /// clauses, which propagation drops when it meets them.
  final List<List<int>> watches;

  /// Scratch assignment per variable: 0 unassigned, 1 true, -1 false.
  final List<int> value;

  /// Clause literals. The first two of a clause with ≥ 2 literals
  /// are its watched literals; propagation reorders them.
  final List<List<int>> clauses = [];

  /// Whether each clause is still present (not deleted).
  final List<bool> alive = [];

  /// Clauses with exactly one literal. May hold deleted clauses.
  final List<int> units = [];

  /// Number of live empty clauses.
  int empties = 0;

  /// Sorted literal-set key → live clauses with that set. Finds the
  /// clause a `d` step deletes. Keys join with `,` (unambiguous:
  /// decimal ints contain no commas).
  final Map<String, List<int>> byContent = {};

  /// Literals made true during the current check, in order.
  final List<int> trail = [];

  /// Work done so far, in literal visits. Saturates instead of
  /// overflowing (the reference's `saturating_add`).
  int work = 0;

  /// The most work allowed.
  final int maxWork;

  /// Charges [units] of work. False once the budget is exhausted.
  bool spend(int units) {
    if (work > _maxInt64 - units) {
      work = _maxInt64;
    } else {
      work += units;
    }
    return work <= maxWork;
  }

  /// Whether the work budget has run out.
  bool get isExhausted => work > maxWork;

  /// Puts a clause in the database.
  void add(List<int> lits) {
    final key = _contentKey(lits);
    final id = clauses.length;
    if (key.isEmpty) {
      empties += 1;
    } else if (key.length == 1) {
      units.add(id);
    } else {
      watches[key[0]].add(id);
      watches[key[1]].add(id);
    }
    byContent.putIfAbsent(key.join(','), () => []).add(id);
    clauses.add(key);
    alive.add(true);
  }

  /// Removes one copy of a clause. False if it is not present.
  bool delete(List<int> lits) {
    final ids = byContent[_contentKeyOf(lits)];
    if (ids == null || ids.isEmpty) {
      return false;
    }
    final id = ids.removeLast();
    alive[id] = false;
    if (_contentKey(lits).isEmpty) {
      empties -= 1;
    }
    return true;
  }

  /// Makes [lit] true for the current check.
  void assign(int lit) {
    value[litVar(lit)] = lit & 1 == 1 ? -1 : 1;
    trail.add(lit);
  }

  /// Unit propagation from the current trail. True on conflict, and
  /// false when there is none **or the work budget ran out**.
  bool propagate() {
    var head = 0;
    while (head < trail.length) {
      if (!spend(1)) {
        return false;
      }
      final falseLit = negLit(trail[head]);
      head += 1;
      // Take the watch list (restored below, compacted).
      final ws = watches[falseLit];
      watches[falseLit] = [];
      var keep = 0;
      var conflict = false;
      var outOfWork = false;
      var i = 0;
      while (i < ws.length) {
        final id = ws[i];
        if (!spend(1 + clauses[id].length)) {
          outOfWork = true;
          break;
        }
        i += 1;
        if (!alive[id]) {
          continue; // deleted: drop the watch
        }
        final c = clauses[id];
        if (c[0] == falseLit) {
          final tmp = c[0];
          c[0] = c[1];
          c[1] = tmp;
        }
        final other = c[0];
        if (_litValue(value, other) == 1) {
          ws[keep] = id;
          keep += 1;
          continue; // satisfied
        }
        var moved = -1;
        for (var k = 2; k < c.length; k++) {
          if (_litValue(value, c[k]) != -1) {
            moved = k;
            break;
          }
        }
        if (moved >= 0) {
          final tmp = c[1];
          c[1] = c[moved];
          c[moved] = tmp;
          watches[c[1]].add(id);
          continue; // moved to a new watch
        }
        ws[keep] = id;
        keep += 1;
        if (_litValue(value, other) == -1) {
          conflict = true;
          break;
        }
        assign(other);
      }
      // Keep the unvisited watches too, if we stopped early.
      while (i < ws.length) {
        ws[keep] = ws[i];
        keep += 1;
        i += 1;
      }
      ws.length = keep;
      watches[falseLit] = ws;
      if (conflict) {
        return true;
      }
      if (outOfWork) {
        return false;
      }
    }
    return false;
  }

  /// Is [lemma] RUP: does assuming it false lead to a conflict by
  /// unit propagation over the database?
  bool isRup(List<int> lemma) {
    // Charge for assigning (and later unassigning) the negated lemma.
    if (!spend(lemma.length)) {
      return false;
    }
    var conflict = empties > 0;
    for (final l in lemma) {
      if (conflict) {
        break;
      }
      // (Each `break` exits the switch, continuing the loop --
      // exactly the reference's per-literal flow.)
      switch (_litValue(value, l)) {
        case 1:
          conflict = true; // lemma holds l and ¬l: a tautology
          break;
        case -1:
          break; // already assumed false
        default:
          assign(negLit(l));
          break;
      }
    }
    if (!conflict && spend(units.length)) {
      units.removeWhere((id) => !alive[id]);
      for (var k = 0; k < units.length; k++) {
        final u = clauses[units[k]][0];
        final v = _litValue(value, u);
        if (v == -1) {
          conflict = true;
          break;
        }
        if (v == 0) {
          assign(u);
        }
      }
    }
    if (!conflict && !isExhausted) {
      conflict = propagate();
    }
    for (final l in trail) {
      value[litVar(l)] = 0;
    }
    trail.clear();
    return conflict;
  }

  /// Is [lemma] RAT on its first literal `p`: for every live clause
  /// `D` containing `¬p`, is the resolvent `lemma ∪ (D ∖ {¬p})` RUP?
  bool isRat(List<int> lemma) {
    if (lemma.isEmpty) {
      return false; // the empty clause has no pivot
    }
    final pivot = lemma.first;
    var scan = 0;
    for (final c in clauses) {
      scan += 1 + c.length;
    }
    if (!spend(scan)) {
      return false;
    }
    final partners = <int>[];
    for (var id = 0; id < clauses.length; id++) {
      if (alive[id] && clauses[id].contains(negLit(pivot))) {
        partners.add(id);
      }
    }
    for (final id in partners) {
      // Building a resolvent costs its length, even when it then
      // turns out to be a tautology that needs no propagation.
      if (!spend(lemma.length + clauses[id].length)) {
        return false;
      }
      final resolvent = List<int>.of(lemma)
        ..addAll(clauses[id].where((l) => l != negLit(pivot)));
      if (!isRup(resolvent)) {
        return false;
      }
    }
    return true;
  }
}

/// Sorted and de-duplicated literal key, joined for map lookup.
String _contentKeyOf(List<int> lits) => _contentKey(lits).join(',');

const int _maxInt64 = 0x7FFFFFFFFFFFFFFF;

// ─── Outcome ──────────────────────────────────────────────────────────────
//
// Variants carry an `Outcome` prefix: the sibling `Rejection` type
// owns the bare step-outcome names.

/// The outcome of checking a parsed proof against a parsed formula.
sealed class Outcome {
  const Outcome();
}

/// The empty clause was derived.
final class OutcomeRefuted extends Outcome {
  const OutcomeRefuted({
    required this.step,
    required this.lemmas,
    required this.ratLemmas,
    required this.deletions,
    required this.work,
  });

  /// Index of the step that added the empty clause.
  final int step;

  /// Lemmas accepted (including the empty clause).
  final int lemmas;

  /// Of those, how many needed RAT.
  final int ratLemmas;

  /// Deletions performed.
  final int deletions;

  /// Work spent.
  final int work;

  @override
  bool operator ==(Object other) =>
      other is OutcomeRefuted &&
      other.step == step &&
      other.lemmas == lemmas &&
      other.ratLemmas == ratLemmas &&
      other.deletions == deletions &&
      other.work == work;

  @override
  int get hashCode => Object.hash(step, lemmas, ratLemmas, deletions, work);
}

/// The work budget ran out while checking a step.
final class OutcomeResourceLimit extends Outcome {
  const OutcomeResourceLimit({required this.step});

  /// Index of the step being checked.
  final int step;

  @override
  bool operator ==(Object other) =>
      other is OutcomeResourceLimit && other.step == step;

  @override
  int get hashCode => step.hashCode;
}

/// A step adds a lemma that is neither RUP nor RAT.
final class OutcomeNotImplied extends Outcome {
  const OutcomeNotImplied({required this.step});

  /// Index of the offending step.
  final int step;

  @override
  bool operator ==(Object other) =>
      other is OutcomeNotImplied && other.step == step;

  @override
  int get hashCode => step.hashCode;
}

/// A step deletes a clause that is not in the database.
final class OutcomeDeleteAbsent extends Outcome {
  const OutcomeDeleteAbsent({required this.step});

  /// Index of the offending step.
  final int step;

  @override
  bool operator ==(Object other) =>
      other is OutcomeDeleteAbsent && other.step == step;

  @override
  int get hashCode => step.hashCode;
}

/// Every step checked, but the empty clause was never added.
final class OutcomeNoEmptyClause extends Outcome {
  const OutcomeNoEmptyClause();

  @override
  bool operator ==(Object other) => other is OutcomeNoEmptyClause;

  @override
  int get hashCode => 0xE4C10;
}

// ─── Replay ─────────────────────────────────────────────────────────────────

/// Replays [steps] against [formula] within [maxWork].
Outcome runCheck(
    int numVars, List<List<int>> formula, List<Step> steps, int maxWork) {
  final db = Database(numVars, maxWork);
  for (final clause in formula) {
    db.add(clause);
  }
  var lemmas = 0;
  var ratLemmas = 0;
  var deletions = 0;
  for (var step = 0; step < steps.length; step++) {
    final s = steps[step];
    if (s.kind == StepKind.delete) {
      if (!db.delete(s.lits)) {
        return OutcomeDeleteAbsent(step: step);
      }
      deletions += 1;
    } else {
      if (db.isRup(s.lits)) {
        lemmas += 1;
      } else if (db.isRat(s.lits)) {
        lemmas += 1;
        ratLemmas += 1;
      } else if (db.isExhausted) {
        return OutcomeResourceLimit(step: step);
      } else {
        return OutcomeNotImplied(step: step);
      }
      if (s.lits.isEmpty) {
        return OutcomeRefuted(
          step: step,
          lemmas: lemmas,
          ratLemmas: ratLemmas,
          deletions: deletions,
          work: db.work,
        );
      }
      db.add(s.lits);
    }
  }
  return const OutcomeNoEmptyClause();
}
