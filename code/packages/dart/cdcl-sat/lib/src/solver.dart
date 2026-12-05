/// The CDCL solver: propagation, learning, heuristics, search.
///
/// The parts are in textbook order: adding clauses (level-0
/// simplification), assignment and the trail, unit propagation with
/// two watched literals, conflict analysis (first UIP and
/// minimisation), failed assumptions, heuristics (VSIDS, phase
/// saving, reduction), and the search loop with the restart driver.
///
/// Proofs for the trusted kernel are recorded at four places:
/// [Solver.addClause] (simplifications), `_recordLearnt` (lemmas),
/// `_reduceDb` (deletions) and `_search` (the empty clause).
library;

import 'dart:collection';

import 'dimacs.dart';
import 'heap.dart';
import 'lit.dart';
import 'luby.dart';
import 'proof.dart';

// ─── Public result and statistics types ─────────────────────────────────────

/// The answer to a `solve` call.
enum SolveResult {
  /// A satisfying assignment exists; read it with [Solver.model].
  Sat,

  /// No assignment satisfies the clauses (and assumptions, if any).
  /// If assumptions were given, [Solver.failedAssumptions] says
  /// which.
  Unsat,

  /// The conflict budget ran out before an answer was found.
  Unknown,
}

/// Counters describing the work a solver has done. Useful for tests,
/// benchmarks and budget tuning; nothing in the search reads them.
///
/// Counts are 64-bit signed (the reference counts in `u64`).
class Stats {
  Stats({
    this.conflicts = 0,
    this.decisions = 0,
    this.propagations = 0,
    this.restarts = 0,
    this.learned = 0,
    this.deleted = 0,
    this.minimizedLiterals = 0,
    this.work = 0,
  });

  /// Number of conflicts analysed.
  int conflicts;

  /// Number of decisions made (assumptions included).
  int decisions;

  /// Number of literals assigned by unit propagation.
  int propagations;

  /// Number of restarts.
  int restarts;

  /// Number of learned clauses (unit learned clauses included).
  int learned;

  /// Number of learned clauses deleted by database reduction.
  int deleted;

  /// Number of literals removed from learned clauses by
  /// minimisation.
  int minimizedLiterals;

  /// Watch-list entries visited by unit propagation: the solver's
  /// main cost, and what [Solver.setWorkBudget] bounds.
  int work;

  /// A copy: [Solver.stats] snapshots, like the reference's
  /// by-value return.
  Stats copy() => Stats(
        conflicts: conflicts,
        decisions: decisions,
        propagations: propagations,
        restarts: restarts,
        learned: learned,
        deleted: deleted,
        minimizedLiterals: minimizedLiterals,
        work: work,
      );

  @override
  bool operator ==(Object other) =>
      other is Stats &&
      other.conflicts == conflicts &&
      other.decisions == decisions &&
      other.propagations == propagations &&
      other.restarts == restarts &&
      other.learned == learned &&
      other.deleted == deleted &&
      other.minimizedLiterals == minimizedLiterals &&
      other.work == work;

  @override
  int get hashCode => Object.hash(conflicts, decisions, propagations, restarts,
      learned, deleted, minimizedLiterals, work);
}

// ─── Internal storage ──────────────────────────────────────────────────────

/// "No reason": the variable is a decision, an assumption, or a
/// level-0 unit.
const int _noReason = 0xFFFFFFFF;

/// A stored clause of length ≥ 2. (Unit clauses are never stored:
/// they are assigned at level 0 the moment they are added or
/// learned.)
class _Clause {
  _Clause({
    required this.lits,
    required this.learnt,
    required this.lbd,
  })  : activity = 0.0,
        deleted = false;

  /// The literals. Positions 0 and 1 are the two watched literals.
  List<Lit> lits;

  /// Learned (deletable) rather than original.
  final bool learnt;

  /// Literal block distance at learning time: how many distinct
  /// decision levels its literals spanned. Low LBD ("glue") clauses
  /// are kept.
  final int lbd;

  /// Bumped when the clause takes part in conflict analysis.
  double activity;

  /// Tombstone: the slot is free and must not be used.
  bool deleted;
}

/// An entry in a watch list.
///
/// `watches[l]` lists the clauses watching literal `l`; they are
/// visited when `l` becomes false. The **blocker** is some other
/// literal of the clause: if it is already true the clause is
/// satisfied and the solver skips it without touching the clause's
/// memory, which is most of the time.
class _Watcher {
  const _Watcher({required this.cref, required this.blocker});

  final int cref;
  final Lit blocker;
}

/// The value of [lit] under [assigns].
LBool _litValue(List<LBool> assigns, Lit lit) =>
    assigns[lit.variable.index].negateIf(lit.isNegated());

// Tuning constants. The values are MiniSat's, which most CDCL
// solvers start from; nothing here depends on them for correctness.
/// VSIDS decay: every conflict, all variable activities shrink by
/// this factor (implemented by growing the bump increment instead).
const double _varDecay = 0.95;

/// Clause activity decay.
const double _clauseDecay = 0.999;

/// Conflicts per Luby unit: restart `i` comes after
/// `100 · luby(i)`.
const int _restartUnit = 100;

/// Activities above this are rescaled to stay inside `double`
/// range. Public for the reference's white-box rescaling test.
const double rescaleLimit = 1e100;

/// Clause activities above this are rescaled. Public for the
/// reference's white-box rescaling test.
const double clauseRescaleLimit = 1e20;

/// The learned-clause limit starts at `max(originals / 3, this)`.
const double _minLearntLimit = 2000.0;

/// The learned-clause limit grows by this factor at each reduction.
const double _learntLimitGrowth = 1.1;

const int _maxInt64 = 0x7FFFFFFFFFFFFFFF;

// ─── The solver ──────────────────────────────────────────────────────────────

/// A conflict-driven clause-learning SAT solver.
///
/// The fields [maxLearnts], [numOriginal], [varInc], [claInc] and
/// [level], and the method [computeLbd], are public so the
/// reference's own white-box tests port directly; the reference
/// keeps them private. Behavior is identical either way.
class Solver {
  Solver();

  /// A solver loaded with every clause of [cnf], and with all of its
  /// variables created (even ones no clause mentions).
  factory Solver.fromCnf(Cnf cnf) => _load(Solver(), cnf);

  /// As [Solver.fromCnf], recording a DRAT proof from the start.
  factory Solver.fromCnfWithProof(Cnf cnf) {
    final s = Solver();
    s.enableProof();
    return _load(s, cnf);
  }

  static Solver _load(Solver s, Cnf cnf) {
    s.reserveVars(cnf.numVars);
    for (final clause in cnf.clauses) {
      s.addClause(clause);
    }
    return s;
  }

  // --- clause database ---
  /// Clause arena; references index it.
  final List<_Clause> _clauses = [];

  /// Freed arena slots, reused before the arena grows.
  final List<int> _freeSlots = [];

  /// References of the live learned clauses.
  final List<int> _learnts = [];

  /// Number of live original (non-learned) stored clauses.
  int numOriginal = 0;

  /// `watches[code]`: clauses watching that literal code.
  final List<List<_Watcher>> _watches = [];

  // --- assignment ---
  /// Current value of each variable.
  final List<LBool> _assigns = [];

  /// Decision level at which each variable was assigned. Public for
  /// the reference's white-box LBD test.
  List<int> level = [];

  /// The clause that forced each variable, or "no reason".
  final List<int> _reason = [];

  /// Assigned literals in order.
  final List<Lit> _trail = [];

  /// `trailLim[d]` = trail length when decision level `d + 1` began.
  final List<int> _trailLim = [];

  /// Next trail position unit propagation has not yet processed.
  int _qhead = 0;

  // --- heuristics ---
  /// VSIDS activity per variable.
  final List<double> _activity = [];

  /// Current activity bump. Public for the reference's white-box
  /// rescaling test.
  double varInc = 1.0;

  /// Decision order.
  final VarHeap _order = VarHeap();

  /// Saved phase: `true` means the variable was last assigned
  /// false, so the next decision on it will be the negative
  /// literal. Starts `true`.
  final List<bool> _savedNegated = [];

  /// Current clause-activity bump. Public for the reference's
  /// white-box rescaling test.
  double claInc = 1.0;

  /// Learned-clause count that triggers a reduction. Public so the
  /// reference's reduction tests can force frequent reductions.
  double maxLearnts = _minLearntLimit;

  // --- conflict-analysis scratch space (kept to avoid reallocating) ---
  final List<bool> _seen = [];
  final List<Lit> _analyzeStack = [];
  final List<Lit> _analyzeToclear = [];

  // --- status and results ---
  /// False once the clauses alone are known to be UNSAT.
  bool _ok = true;

  /// Assumptions for the current call.
  List<Lit> _assumptions = [];

  /// Model after a SAT answer.
  List<bool> _model = [];

  /// Failed assumptions after an UNSAT-under-assumptions answer.
  List<Lit> _failed = [];

  /// Remaining conflicts allowed, if the caller set a budget.
  int? _conflictBudget;

  /// [Stats.work] value at which the search stops, if the caller set
  /// a work budget.
  int? _workLimit;

  final Stats _stats = Stats();

  // --- proof logging ---
  /// The DRAT proof being recorded, if logging is on.
  DratProof? _proof;

  /// Whether any clause has ever been added. Logging must start
  /// before the first one, or level-0 simplifications would go
  /// unrecorded.
  bool _touched = false;

  // ---------------------------------------------------------------------
  // Variables
  // ---------------------------------------------------------------------

  /// Creates a fresh variable.
  Var newVar() {
    final v = Var.fromIndex(_assigns.length);
    _assigns.add(LBool.Undef);
    level.add(0);
    _reason.add(_noReason);
    _activity.add(0.0);
    _savedNegated.add(true);
    _seen.add(false);
    _watches.add([]);
    _watches.add([]);
    _order.insert(v.index, _activity);
    return v;
  }

  /// Makes sure variables `0..n` exist, creating any that are
  /// missing.
  void reserveVars(int n) {
    while (_assigns.length < n) {
      newVar();
    }
  }

  /// Number of variables.
  int numVars() => _assigns.length;

  /// Number of live stored clauses (original and learned). Unit
  /// clauses are assignments, not stored clauses, and are not
  /// counted.
  int numClauses() => numOriginal + _learnts.length;

  /// Number of live learned clauses.
  int numLearnts() => _learnts.length;

  /// Work counters (a snapshot).
  Stats stats() => _stats.copy();

  /// False once the clauses alone (without assumptions) are known
  /// UNSAT. After that every `solve` answers `Unsat` immediately.
  bool isOk() => _ok;

  /// Limits the propagation work (watch-list visits, [Stats.work])
  /// the **next** `solve` calls may do in total. Null removes the
  /// limit.
  ///
  /// When it runs out, `solve` returns [SolveResult.Unknown] and the
  /// solver remains usable. The limit is measured from the work done
  /// so far, and each `Unknown` restarts the search from level 0; a
  /// caller that resumes in a loop must therefore **grow** the
  /// budget.
  void setWorkBudget(int? budget) {
    _workLimit = budget == null ? null : _saturatingAdd(_stats.work, budget);
  }

  /// Whether a conflict or work budget has run out.
  bool _outOfBudget() =>
      _conflictBudget == 0 ||
      (_workLimit != null && _stats.work >= _workLimit!);

  /// Starts recording a DRAT proof. Must be called before the first
  /// clause is added, because simplifications made while adding
  /// clauses are part of the proof; returns `false` (and records
  /// nothing) if clauses were already added.
  ///
  /// The proof lives in memory and keeps every learned clause and a
  /// copy of every deleted one, so it grows with the search even
  /// when database reduction keeps the solver itself small.
  bool enableProof() {
    if (_touched) {
      return false;
    }
    _proof ??= DratProof();
    return true;
  }

  /// The DRAT proof recorded so far, if logging was enabled. After
  /// an `Unsat` answer without assumptions it ends with the empty
  /// clause.
  DratProof? proof() => _proof;

  /// Takes the recorded proof out of the solver. Logging continues
  /// into a fresh, empty proof.
  DratProof? takeProof() {
    final p = _proof;
    if (p == null) {
      return null;
    }
    _proof = DratProof();
    return p;
  }

  /// Records a lemma, if logging.
  void _logAdd(List<Lit> lits) {
    _proof?.steps.add(ProofAdd(lits));
  }

  /// Limits the number of conflicts the **next** `solve` calls may
  /// use in total. Null removes the limit. When the budget runs out,
  /// `solve` returns [SolveResult.Unknown] and the solver remains
  /// usable.
  void setConflictBudget(int? budget) {
    _conflictBudget = budget;
  }

  // ---------------------------------------------------------------------
  // 1. Adding clauses
  // ---------------------------------------------------------------------

  /// Adds a clause (an OR of literals). Variables that do not exist
  /// yet are created: **every** variable up to the largest index
  /// mentioned, at about 100 bytes each.
  ///
  /// Returns `false` if the solver now knows the clauses are UNSAT
  /// (the clause was empty after simplification, or contradicted a
  /// level-0 fact). Adding more clauses after that is allowed and
  /// does nothing.
  ///
  /// The clause is simplified against what is already known at
  /// level 0: tautologies and satisfied clauses are dropped, false
  /// literals are removed, empty results are UNSAT, and units are
  /// assigned at level 0.
  bool addClause(List<Lit> lits) {
    // Clauses are only added between searches, at level 0.
    _cancelUntil(0);
    _touched = true;
    if (!_ok) {
      return false;
    }
    var max = -1;
    for (final l in lits) {
      final i = l.variable.index;
      if (i > max) max = i;
    }
    if (max >= 0) {
      reserveVars(max + 1);
    }

    // Sort so that duplicates and complementary pairs are adjacent:
    // x and ¬x have codes 2v and 2v+1.
    final c = List<Lit>.of(lits)..sort((a, b) => a.code().compareTo(b.code()));
    final deduped = <Lit>[];
    for (final l in c) {
      if (deduped.isEmpty || deduped.last != l) {
        deduped.add(l);
      }
    }
    final kept = <Lit>[];
    for (var i = 0; i < deduped.length; i++) {
      final l = deduped[i];
      if (i > 0 && deduped[i - 1] == l.negate()) {
        return true; // tautology
      }
      switch (_litValue(_assigns, l)) {
        case LBool.True:
          return true; // already satisfied
        case LBool.False:
          break; // false at level 0: drop it
        case LBool.Undef:
          kept.add(l);
      }
    }
    // The checker sees the clause as given. If level-0 facts
    // shortened it, the shorter clause is a lemma (RUP: the dropped
    // literals are false by units the checker can propagate too). An
    // empty result is the empty clause, whether or not anything was
    // dropped.
    if (kept.length < deduped.length || kept.isEmpty) {
      _logAdd(kept);
    }

    if (kept.isEmpty) {
      _ok = false;
      return false;
    }
    if (kept.length == 1) {
      _enqueue(kept[0], _noReason);
      // Propagate now, so a contradiction among units is found
      // before the next clause is simplified against them.
      if (_propagate() != null) {
        _ok = false;
        _logAdd([]);
      }
      return _ok;
    }
    final cref = _allocClause(kept, false, 0);
    _attach(cref);
    numOriginal += 1;
    return true;
  }

  /// Puts a clause in the arena, reusing a freed slot if there is
  /// one.
  int _allocClause(List<Lit> lits, bool learnt, int lbd) {
    final clause = _Clause(lits: lits, learnt: learnt, lbd: lbd);
    if (_freeSlots.isNotEmpty) {
      final slot = _freeSlots.removeLast();
      _clauses[slot] = clause;
      return slot;
    }
    final slot = _clauses.length;
    // coverage:ignore-line
    if (slot >= _noReason) throw StateError('clause arena exhausted');
    _clauses.add(clause);
    return slot;
  }

  /// Starts watching a clause's first two literals.
  void _attach(int cref) {
    final lits = _clauses[cref].lits;
    final l0 = lits[0], l1 = lits[1];
    _watches[l0.code()].add(_Watcher(cref: cref, blocker: l1));
    _watches[l1.code()].add(_Watcher(cref: cref, blocker: l0));
  }

  // ---------------------------------------------------------------------
  // 2. Assignment and the trail
  // ---------------------------------------------------------------------

  int _decisionLevel() => _trailLim.length;

  LBool _value(Lit lit) => _litValue(_assigns, lit);

  /// Makes [lit] true at the current decision level, with the given
  /// reason. The caller guarantees [lit] is unassigned.
  void _enqueue(Lit lit, int reason) {
    final v = lit.variable.index;
    _assigns[v] = LBool.fromBool(!lit.isNegated());
    level[v] = _decisionLevel();
    _reason[v] = reason;
    _trail.add(lit);
  }

  void _newDecisionLevel() {
    _trailLim.add(_trail.length);
  }

  /// Backtracks: unassigns everything above decision level [target].
  ///
  /// Each unassigned variable remembers the polarity it had (phase
  /// saving) and goes back into the decision heap. The watch lists
  /// need no repair: the two-watched-literal invariant survives
  /// unassignment.
  void _cancelUntil(int target) {
    if (_decisionLevel() <= target) {
      return;
    }
    final keep = _trailLim[target];
    for (var i = _trail.length - 1; i >= keep; i--) {
      final lit = _trail[i];
      final v = lit.variable.index;
      _assigns[v] = LBool.Undef;
      _reason[v] = _noReason;
      _savedNegated[v] = lit.isNegated();
      _order.insert(v, _activity);
    }
    _trail.length = keep;
    _trailLim.length = target;
    _qhead = keep;
  }

  // ---------------------------------------------------------------------
  // 3. Unit propagation with two watched literals
  // ---------------------------------------------------------------------

  /// Propagates every assignment on the trail not yet processed.
  /// Returns the conflicting clause, if one became all-false.
  ///
  /// When literal `p` becomes true, `¬p` becomes false, and only the
  /// clauses watching `¬p` can have become unit or conflicting.
  int? _propagate() {
    int? conflict;
    while (_qhead < _trail.length) {
      final p = _trail[_qhead];
      _qhead += 1;
      final falseLit = p.negate();
      // Take the watch list out so clauses can be inspected and
      // other watch lists extended while this one is rewritten in
      // place.
      final ws = _watches[falseLit.code()];
      _watches[falseLit.code()] = [];
      var i = 0;
      var j = 0;
      while (i < ws.length) {
        final w = ws[i];
        i += 1;
        _stats.work += 1;
        if (_litValue(_assigns, w.blocker) == LBool.True) {
          ws[j] = w;
          j += 1;
          continue;
        }
        final cref = w.cref;
        final lits = _clauses[cref].lits;
        // Normalise: the false literal goes to position 1.
        if (lits[0] == falseLit) {
          final tmp = lits[0];
          lits[0] = lits[1];
          lits[1] = tmp;
        }
        final first = lits[0];
        final keep = _Watcher(cref: cref, blocker: first);
        if (first != w.blocker && _litValue(_assigns, first) == LBool.True) {
          ws[j] = keep;
          j += 1;
          continue;
        }
        // Look for a replacement watch.
        var moved = false;
        for (var k = 2; k < lits.length; k++) {
          if (_litValue(_assigns, lits[k]) != LBool.False) {
            final tmp = lits[1];
            lits[1] = lits[k];
            lits[k] = tmp;
            final newWatch = lits[1];
            _watches[newWatch.code()].add(keep);
            moved = true;
            break;
          }
        }
        if (moved) {
          continue; // no longer watches falseLit: drop from ws
        }
        // Every literal but `first` is false.
        ws[j] = keep;
        j += 1;
        if (_litValue(_assigns, first) == LBool.False) {
          conflict = cref;
          _qhead = _trail.length;
          // Keep the watchers not yet visited.
          while (i < ws.length) {
            ws[j] = ws[i];
            j += 1;
            i += 1;
          }
        } else {
          _stats.propagations += 1;
          _enqueue(first, cref);
        }
      }
      ws.length = j;
      _watches[falseLit.code()] = ws;
      if (conflict != null) {
        break;
      }
    }
    return conflict;
  }

  // ---------------------------------------------------------------------
  // 4. Conflict analysis
  // ---------------------------------------------------------------------

  /// Derives a learned clause from a conflict.
  ///
  /// Returns the learned clause with the asserting (UIP) literal
  /// first and a literal of the backjump level second, the backjump
  /// level, and the clause's LBD.
  ///
  /// The walk resolves the conflict clause with reasons of
  /// current-level literals, newest first, until exactly one
  /// current-level literal is left: the first unique implication
  /// point. Lower-level literals go straight into the learned
  /// clause; level-0 literals are dropped because they are false in
  /// every assignment the solver will consider.
  (List<Lit>, int, int) _analyze(int conflict) {
    final current = _decisionLevel();
    // learnt[0] is a placeholder for the UIP literal.
    final learnt = <Lit>[Lit.fromCode(0)];
    var pathCount = 0; // current-level literals still to resolve
    var index = _trail.length;
    var confl = conflict;
    Lit? uip;

    while (true) {
      _bumpClause(confl);
      // For a reason clause, position 0 is the literal it implied
      // (that is `uip`, already handled), so skip it.
      final start = uip == null ? 0 : 1;
      final len = _clauses[confl].lits.length;
      for (var k = start; k < len; k++) {
        final q = _clauses[confl].lits[k];
        final v = q.variable.index;
        if (!_seen[v] && level[v] > 0) {
          _bumpVar(v);
          _seen[v] = true;
          if (level[v] >= current) {
            pathCount += 1;
          } else {
            learnt.add(q);
          }
        }
      }
      // Next: the newest trail literal marked as seen.
      while (true) {
        index -= 1;
        if (_seen[_trail[index].variable.index]) {
          break;
        }
      }
      final p = _trail[index];
      uip = p;
      _seen[p.variable.index] = false;
      pathCount -= 1;
      if (pathCount == 0) {
        break;
      }
      confl = _reason[p.variable.index];
    }
    learnt[0] = uip.negate();

    // --- Minimisation (MiniSat's recursive form) ---
    //
    // A literal is redundant if it is implied by the other literals
    // of the learned clause: following its reason backwards only
    // ever reaches literals already in the clause (or level-0
    // facts). Dropping it keeps the clause implied and RUP.
    _analyzeToclear.clear();
    _analyzeToclear.addAll(learnt);
    var abstractLevels = 0;
    for (var i = 1; i < learnt.length; i++) {
      abstractLevels |= _abstractLevel(learnt[i].variable);
    }
    final before = learnt.length;
    var j = 1;
    for (var i = 1; i < learnt.length; i++) {
      final l = learnt[i];
      if (_reason[l.variable.index] == _noReason ||
          !_litRedundant(l, abstractLevels)) {
        learnt[j] = l;
        j += 1;
      }
    }
    learnt.length = j;
    _stats.minimizedLiterals += before - learnt.length;
    final tocLength = _analyzeToclear.length;
    for (var k = 0; k < tocLength; k++) {
      final v = _analyzeToclear[k].variable.index;
      _seen[v] = false;
    }

    // --- Backjump level: the highest level among the other literals ---
    final int backjump;
    if (learnt.length == 1) {
      backjump = 0;
    } else {
      var maxI = 1;
      for (var i = 2; i < learnt.length; i++) {
        if (level[learnt[i].variable.index] >
            level[learnt[maxI].variable.index]) {
          maxI = i;
        }
      }
      final tmp = learnt[1];
      learnt[1] = learnt[maxI];
      learnt[maxI] = tmp;
      backjump = level[learnt[1].variable.index];
    }

    final lbd = computeLbd(learnt);
    return (learnt, backjump, lbd);
  }

  /// A 32-bit summary of a variable's level, used to cut
  /// minimisation short: a literal whose level is not among the
  /// clause's levels cannot be implied by the clause's literals.
  int _abstractLevel(Var v) => 1 << (level[v.index] & 31);

  /// Whether [p] is implied by literals already marked seen. Marks
  /// every literal it proves redundant along the way, and undoes its
  /// marks if the answer is no.
  bool _litRedundant(Lit p, int abstractLevels) {
    _analyzeStack.clear();
    _analyzeStack.add(p);
    final top = _analyzeToclear.length;
    while (_analyzeStack.isNotEmpty) {
      final q = _analyzeStack.removeLast();
      final cref = _reason[q.variable.index];
      final len = _clauses[cref].lits.length;
      for (var k = 1; k < len; k++) {
        final l = _clauses[cref].lits[k];
        final v = l.variable.index;
        if (_seen[v] || level[v] == 0) {
          continue;
        }
        if (_reason[v] != _noReason &&
            (_abstractLevel(l.variable) & abstractLevels) != 0) {
          _seen[v] = true;
          _analyzeStack.add(l);
          _analyzeToclear.add(l);
        } else {
          for (var t = top; t < _analyzeToclear.length; t++) {
            final tv = _analyzeToclear[t].variable.index;
            _seen[tv] = false;
          }
          _analyzeToclear.length = top;
          return false;
        }
      }
    }
    return true;
  }

  /// Number of distinct decision levels among [lits]. Public for the
  /// reference's white-box LBD test.
  int computeLbd(List<Lit> lits) {
    final levels = [for (final l in lits) level[l.variable.index]]..sort();
    var count = 0;
    var prev = -1;
    for (final lv in levels) {
      if (count == 0 || lv != prev) {
        count += 1;
        prev = lv;
      }
    }
    return count;
  }

  /// Stores a learned clause and asserts its first literal. The
  /// solver has already backjumped to the level where the clause is
  /// unit.
  void _recordLearnt(List<Lit> learnt, int lbd) {
    _stats.learned += 1;
    _logAdd(learnt);
    if (learnt.length == 1) {
      _enqueue(learnt[0], _noReason);
    } else {
      final first = learnt[0];
      final cref = _allocClause(learnt, true, lbd);
      _attach(cref);
      _learnts.add(cref);
      _bumpClause(cref);
      _enqueue(first, cref);
    }
  }

  // ---------------------------------------------------------------------
  // 5. Failed assumptions
  // ---------------------------------------------------------------------

  /// Assumption [p] turned out false. Finds which assumptions forced
  /// that, by following reasons back from `¬p` to the decisions they
  /// rest on. Above level 0, while assumptions are being placed,
  /// every decision is an assumption, so the decisions reached are
  /// the core.
  void _analyzeFinal(Lit p) {
    _failed.clear();
    _failed.add(p);
    if (_decisionLevel() == 0) {
      return; // ¬p is a level-0 fact: p fails on its own
    }
    _seen[p.variable.index] = true;
    for (var i = _trail.length - 1; i >= _trailLim[0]; i--) {
      final lit = _trail[i];
      final v = lit.variable.index;
      if (!_seen[v]) {
        continue;
      }
      final r = _reason[v];
      if (r == _noReason) {
        // A decision: an assumption that is part of the core. (If it
        // is `¬p` itself, `p` and `¬p` were both assumed.)
        _failed.add(lit);
      } else {
        final len = _clauses[r].lits.length;
        for (var k = 1; k < len; k++) {
          final l = _clauses[r].lits[k];
          if (level[l.variable.index] > 0) {
            _seen[l.variable.index] = true;
          }
        }
      }
      _seen[v] = false;
    }
    _seen[p.variable.index] = false;
    _failed.sort((a, b) => a.code().compareTo(b.code()));
    var j = 0;
    for (var i = 0; i < _failed.length; i++) {
      if (j == 0 || _failed[i] != _failed[j - 1]) {
        _failed[j] = _failed[i];
        j += 1;
      }
    }
    _failed.length = j;
  }

  // ---------------------------------------------------------------------
  // 6. Heuristics
  // ---------------------------------------------------------------------

  /// VSIDS: raises [v]'s activity by the current increment.
  void _bumpVar(int v) {
    _activity[v] += varInc;
    if (_activity[v] > rescaleLimit) {
      // Scale everything down; relative order is unchanged.
      for (var i = 0; i < _activity.length; i++) {
        _activity[i] *= 1.0 / rescaleLimit;
      }
      varInc *= 1.0 / rescaleLimit;
    }
    _order.increased(v, _activity);
  }

  /// Decays all variable activities, by growing the increment
  /// instead of touching every variable: bumps made later count for
  /// more.
  void _decayVarActivity() {
    varInc /= _varDecay;
  }

  void _bumpClause(int cref) {
    final c = _clauses[cref];
    if (!c.learnt) {
      return;
    }
    c.activity += claInc;
    if (c.activity > clauseRescaleLimit) {
      for (final l in _learnts) {
        _clauses[l].activity *= 1.0 / clauseRescaleLimit;
      }
      claInc *= 1.0 / clauseRescaleLimit;
    }
  }

  void _decayClauseActivity() {
    claInc /= _clauseDecay;
  }

  /// The next decision literal: the most active unassigned variable,
  /// in its saved phase. Null when every variable is assigned.
  Lit? _pickBranchLit() {
    while (true) {
      final v = _order.popMax(_activity);
      if (v == null) {
        return null;
      }
      if (_assigns[v] == LBool.Undef) {
        return Var.fromIndex(v).lit(_savedNegated[v]);
      }
    }
  }

  /// Whether the clause is the reason for a current assignment. Such
  /// a clause must not be deleted: conflict analysis may need it.
  bool _locked(int cref) {
    final first = _clauses[cref].lits[0];
    return _reason[first.variable.index] == cref && _value(first) == LBool.True;
  }

  /// Deletes the worse half of the learned clauses.
  ///
  /// "Worse" means higher LBD, then lower activity. Kept regardless:
  /// clauses that are currently reasons, binary clauses, and glue
  /// clauses (LBD ≤ 2), which experience shows stay useful for the
  /// whole search.
  void _reduceDb() {
    final order = List<int>.of(_learnts);
    _learnts.clear();
    // The reference sorts stably (higher LBD, then lower activity);
    // Dart's sort is not stable, so the old position breaks ties.
    final rank = {for (var i = 0; i < order.length; i++) order[i]: i};
    order.sort((a, b) {
      final ca = _clauses[a], cb = _clauses[b];
      final byLbd = cb.lbd.compareTo(ca.lbd);
      if (byLbd != 0) {
        return byLbd;
      }
      final byActivity = ca.activity.compareTo(cb.activity);
      if (byActivity != 0) {
        return byActivity;
      }
      return rank[a]!.compareTo(rank[b]!);
    });
    final target = order.length ~/ 2;
    var removed = 0;
    final kept = <int>[];
    for (final cref in order) {
      final c = _clauses[cref];
      final deletable =
          removed < target && c.lbd > 2 && c.lits.length > 2 && !_locked(cref);
      if (deletable) {
        if (_proof != null) {
          _proof!.steps.add(ProofDelete(List<Lit>.of(c.lits)));
        }
        _clauses[cref].deleted = true;
        removed += 1;
      } else {
        kept.add(cref);
      }
    }
    _learnts.addAll(kept);
    if (removed > 0) {
      // Detach deleted clauses from every watch list, then free
      // their slots. Watches must go first: a freed slot can be
      // reused.
      for (final ws in _watches) {
        ws.removeWhere((w) => _clauses[w.cref].deleted);
      }
      for (var i = 0; i < _clauses.length; i++) {
        final c = _clauses[i];
        if (c.deleted && c.lits.isNotEmpty) {
          c.lits = [];
          _freeSlots.add(i);
        }
      }
      _stats.deleted += removed;
    }
    maxLearnts *= _learntLimitGrowth;
  }

  // ---------------------------------------------------------------------
  // 7. Search
  // ---------------------------------------------------------------------

  /// Runs CDCL until a model, a proof of UNSAT, [maxConflicts]
  /// conflicts (time to restart) or the budget runs out. Returns
  /// `True` (SAT), `False` (UNSAT, possibly only under the
  /// assumptions) or `Undef` (restart or budget).
  LBool _search(int maxConflicts) {
    var conflictsHere = 0;
    while (true) {
      final confl = _propagate();
      if (confl != null) {
        _stats.conflicts += 1;
        conflictsHere += 1;
        if (_conflictBudget != null) {
          _conflictBudget = _conflictBudget! > 0 ? _conflictBudget! - 1 : 0;
        }
        if (_decisionLevel() == 0) {
          // A conflict with nothing guessed: UNSAT.
          _ok = false;
          _logAdd([]);
          return LBool.False;
        }
        final (learnt, backjump, lbd) = _analyze(confl);
        _cancelUntil(backjump);
        _recordLearnt(learnt, lbd);
        _decayVarActivity();
        _decayClauseActivity();
        continue;
      }

      if (conflictsHere >= maxConflicts || _outOfBudget()) {
        _cancelUntil(0);
        return LBool.Undef;
      }
      if (_learnts.length >= maxLearnts) {
        _reduceDb();
      }

      // Assumptions first, one per decision level.
      Lit? next;
      while (_decisionLevel() < _assumptions.length) {
        final a = _assumptions[_decisionLevel()];
        switch (_value(a)) {
          case LBool.True:
            _newDecisionLevel(); // already holds: empty level
          case LBool.False:
            _analyzeFinal(a);
            return LBool.False;
          case LBool.Undef:
            next = a;
        }
        if (next != null) {
          break;
        }
      }
      final Lit decision;
      if (next != null) {
        decision = next;
      } else {
        final branch = _pickBranchLit();
        if (branch == null) {
          return LBool.True; // everything assigned, no conflict
        }
        decision = branch;
      }
      _stats.decisions += 1;
      _newDecisionLevel();
      _enqueue(decision, _noReason);
    }
  }

  /// Solves the clauses added so far.
  SolveResult solve() => solveWithAssumptions(const []);

  /// Solves the clauses added so far, with the given literals
  /// assumed true for this call only. Learned clauses are kept for
  /// later calls. As with [addClause], assumptions on new variables
  /// create every variable up to the largest index.
  SolveResult solveWithAssumptions(List<Lit> assumptions) {
    _model = [];
    _failed = [];
    if (!_ok) {
      return SolveResult.Unsat;
    }
    var max = -1;
    for (final l in assumptions) {
      final i = l.variable.index;
      if (i > max) max = i;
    }
    if (max >= 0) {
      reserveVars(max + 1);
    }
    _assumptions = List<Lit>.of(assumptions);
    if (maxLearnts <= _minLearntLimit) {
      final grown = numOriginal / 3.0;
      maxLearnts = grown > _minLearntLimit ? grown : _minLearntLimit;
    }

    var status = LBool.Undef;
    var restart = 0;
    while (status == LBool.Undef) {
      if (_outOfBudget()) {
        break;
      }
      final l = luby(restart);
      final limit =
          l > _maxInt64 ~/ _restartUnit ? _maxInt64 : _restartUnit * l;
      status = _search(limit);
      if (status == LBool.Undef) {
        restart += 1;
        _stats.restarts += 1;
      }
    }

    final SolveResult result;
    switch (status) {
      case LBool.True:
        _model = [for (final v in _assigns) v == LBool.True];
        result = SolveResult.Sat;
      case LBool.False:
        result = SolveResult.Unsat;
      case LBool.Undef:
        result = SolveResult.Unknown;
    }
    _cancelUntil(0);
    _assumptions = [];
    return result;
  }

  // ---------------------------------------------------------------------
  // Results
  // ---------------------------------------------------------------------

  /// The model from the last `Sat` answer: one value per variable.
  /// Empty after any other answer.
  List<bool> model() => UnmodifiableListView(_model);

  /// The model's value for [v], or null if there is no model or [v]
  /// was created after it.
  bool? modelValue(Var v) => v.index < _model.length ? _model[v.index] : null;

  /// After an `Unsat` answer under assumptions: the assumptions that
  /// were enough to make it UNSAT, sorted. The clause made of their
  /// negations is implied by the clauses. Empty if the clauses are
  /// UNSAT on their own.
  List<Lit> failedAssumptions() => UnmodifiableListView(_failed);

  /// Variables assigned at level 0: facts that hold in every model.
  List<Lit> fixedLiterals() {
    final end = _trailLim.isNotEmpty ? _trailLim.first : _trail.length;
    return _trail.sublist(0, end);
  }
}

int _saturatingAdd(int a, int b) => a > _maxInt64 - b ? _maxInt64 : a + b;
