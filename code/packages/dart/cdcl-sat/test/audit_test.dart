/// Audit suite: the VER09 section 6.1 contracts, measured
/// (29 tests).
///
/// Untrusted search, trusted kernel. Nothing here asks the solver
/// whether its answer is right: SAT models are re-evaluated, UNSAT
/// proofs go to `drat-check`, cores go to brute force plus the
/// kernel, Unknown is re-checked with the budget lifted, small
/// domains are enumerated exhaustively, and determinism pins
/// answers, stats and proof text.
library;

import 'dart:io';

import 'package:coding_adventures_cdcl_sat/cdcl_sat.dart';
import 'package:coding_adventures_drat_check/drat_check.dart' as kernel;
import 'package:test/test.dart';

import 'common.dart';

// ---------------------------------------------------------------------------
// Oracles
// ---------------------------------------------------------------------------

/// Brute force over `n` variables using bit masks: clause `c` is
/// satisfied by the assignment `bits` iff `bits & pos != 0 ||
/// !bits & neg != 0`. `fixed` literals must also hold. Variables
/// beyond the formula's count are free (they are only constrained by
/// `fixed`).
bool brute(Cnf cnf, List<Lit> fixed) {
  var n = cnf.numVars;
  for (final l in fixed) {
    final need = l.variable.index + 1;
    if (need > n) n = need;
  }
  if (n > 24) {
    throw ArgumentError('brute force is for small n');
  }
  final masks = <(int, int)>[];
  for (final c in cnf.clauses) {
    var pos = 0, neg = 0;
    for (final l in c) {
      if (l.isNegated()) {
        neg |= 1 << l.variable.index;
      } else {
        pos |= 1 << l.variable.index;
      }
    }
    masks.add((pos, neg));
  }
  var fpos = 0, fneg = 0;
  for (final l in fixed) {
    if (l.isNegated()) {
      fneg |= 1 << l.variable.index;
    } else {
      fpos |= 1 << l.variable.index;
    }
  }
  for (var bits = 0; bits < (1 << n); bits++) {
    if (bits & fneg == 0 &&
        ~bits & fpos == 0 &&
        masks.every((m) => bits & m.$1 != 0 || ~bits & m.$2 != 0)) {
      return true;
    }
  }
  return false;
}

/// The proof without any deletion step.
String withoutDeletions(DratProof proof) {
  final p = DratProof(steps: [
    for (final s in proof.steps)
      if (s is ProofAdd) s
  ]);
  return p.toDratText();
}

/// Asks the kernel; fails with the formula if it refuses.
void certify(Cnf cnf, DratProof proof, String label) {
  final formula = writeDimacs(cnf);
  try {
    kernel.checkDrat(formula, proof.toDratText());
  } on kernel.Rejection catch (e) {
    fail('$label: drat-check rejected the solver\'s proof: $e\n'
        'formula:\n$formula\nproof:\n${proof.toDratText()}');
  }
  // Deletions are an optimisation, never load-bearing for soundness.
  try {
    kernel.checkDrat(formula, withoutDeletions(proof));
  } on kernel.Rejection catch (e) {
    fail('$label: proof without deletions rejected: $e\nformula:\n$formula');
  }
}

/// One fresh solve of [cnf] with proof logging, fully verified.
SolveResult verifyFormula(Cnf cnf, String label) {
  final s = Solver.fromCnfWithProof(cnf);
  final expected = brute(cnf, []);
  final r = s.solve();
  switch (r) {
    case SolveResult.Sat:
      expect(expected, isTrue,
          reason:
              '$label: solver SAT but formula is UNSAT\n${writeDimacs(cnf)}');
      expect(s.model().length, equals(s.numVars()),
          reason: '$label: model length');
      expect(cnf.isSatisfiedBy(s.model()), isTrue,
          reason: '$label: wrong model\n${writeDimacs(cnf)}');
      expect(s.failedAssumptions(), isEmpty);
    case SolveResult.Unsat:
      expect(expected, isFalse,
          reason:
              '$label: solver UNSAT but formula is SAT\n${writeDimacs(cnf)}');
      expect(s.model(), isEmpty, reason: '$label: model after Unsat');
      expect(s.failedAssumptions(), isEmpty,
          reason: '$label: core without assumptions');
      final p = s.proof()!;
      expect(p.derivesEmptyClause(), isTrue,
          reason: '$label: proof lacks the empty clause');
      certify(cnf, p, label);
    case SolveResult.Unknown:
      fail('$label: Unknown without a budget');
  }
  return r;
}

// ---------------------------------------------------------------------------
// 1. Exhaustive formula domains (C5, C1, C2)
// ---------------------------------------------------------------------------

/// Every literal sequence of length <= [maxWidth] over [vars]
/// variables, raw: duplicates, tautologies and the empty clause
/// included when [raw] is set; otherwise only sorted,
/// non-tautological, non-empty sets.
List<List<Lit>> clauseUniverse(int vars, int maxWidth, bool raw) {
  final lits = <Lit>[];
  for (var v = 0; v < vars; v++) {
    lits.add(Var.fromIndex(v).positive());
    lits.add(Var.fromIndex(v).negative());
  }
  final out = <List<Lit>>[];
  if (raw) {
    out.add([]);
    if (maxWidth >= 1) {
      for (final a in lits) {
        out.add([a]);
      }
    }
    if (maxWidth >= 2) {
      for (final a in lits) {
        for (final b in lits) {
          // Both orders of distinct literals are the same set; keep
          // a <= b, but keep the duplicate (a, a) and tautology.
          if (a.code() <= b.code()) {
            out.add([a, b]);
          }
        }
      }
    }
    if (maxWidth > 2) {
      throw ArgumentError('raw universe only for width <= 2');
    }
    return out;
  }
  // Sorted non-tautological sets by subset enumeration over literal
  // codes.
  for (var mask = 1; mask < (1 << lits.length); mask++) {
    var ones = 0;
    for (var b = 0; b < lits.length; b++) {
      if (mask >> b & 1 == 1) ones += 1;
    }
    if (ones > maxWidth) {
      continue;
    }
    final c = <Lit>[];
    for (var i = 0; i < lits.length; i++) {
      if (mask >> i & 1 == 1) c.add(lits[i]);
    }
    var taut = false;
    for (var i = 0; i + 1 < c.length; i++) {
      if (c[i].variable == c[i + 1].variable) taut = true;
    }
    if (taut) {
      continue; // tautology
    }
    out.add(c);
  }
  return out;
}

/// Visits every multiset of at most [maxClauses] clauses from
/// [universe].
void forEachMultiset(List<List<Lit>> universe, int maxClauses,
    void Function(List<List<Lit>>) f) {
  void rec(int start, int left, List<List<Lit>> cur) {
    f(cur);
    if (left == 0) {
      return;
    }
    for (var i = start; i < universe.length; i++) {
      cur.add(universe[i]);
      rec(i, left - 1, cur);
      cur.removeLast();
    }
  }

  rec(0, maxClauses, []);
}

Cnf cnfFrom(int vars, List<List<Lit>> clauses) {
  final cnf = Cnf.empty(vars);
  for (final c in clauses) {
    cnf.addClause(c);
  }
  return cnf;
}

(int, int, int) runDomain(
    int vars, int width, bool raw, int maxClauses, String name) {
  final universe = clauseUniverse(vars, width, raw);
  var total = 0, sat = 0, unsat = 0;
  final t = Stopwatch()..start();
  forEachMultiset(universe, maxClauses, (cs) {
    final cnf = cnfFrom(vars, cs);
    total += 1;
    switch (verifyFormula(cnf, name)) {
      case SolveResult.Sat:
        sat += 1;
      default:
        unsat += 1;
    }
  });
  t.stop();
  stderr.writeln('[audit] domain $name: universe ${universe.length} '
      'clauses, $total formulas ($sat SAT, $unsat UNSAT) in ${t.elapsed}');
  return (total, sat, unsat);
}

/// C3: the core is a sorted, duplicate-free subset of the
/// assumptions; formula AND core is UNSAT by brute force; and the
/// kernel certifies the core (formula + core units, solver proof,
/// final `0`). When the formula is UNSAT without assumptions the
/// core must be empty and the proof stand alone.
void checkCore(
    Cnf cnf, List<Lit> assumptions, Solver s, void Function() count) {
  final core = s.failedAssumptions();
  for (var i = 0; i + 1 < core.length; i++) {
    expect(core[i].compareTo(core[i + 1]) < 0, isTrue,
        reason: 'core not sorted/deduped: $core');
  }
  expect(core.every((c) => assumptions.contains(c)), isTrue,
      reason: 'core $core not within assumptions $assumptions');
  // Beyond brute-force size the kernel certification below is the
  // oracle.
  if (cnf.numVars <= 24) {
    expect(brute(cnf, core), isFalse,
        reason:
            'core $core is satisfiable with the formula\n${writeDimacs(cnf)}');
  }
  expect(s.model(), isEmpty);
  final proof = s.proof()!;
  if (core.isEmpty) {
    expect(proof.derivesEmptyClause(), isTrue);
    certify(cnf, proof, 'empty core');
  } else {
    final withCore = Cnf(
        numVars: cnf.numVars,
        clauses: [for (final c in cnf.clauses) List<Lit>.of(c)]);
    for (final c in core) {
      withCore.addClause([c]);
    }
    final steps = List<ProofStep>.of(proof.steps);
    if (!proof.derivesEmptyClause()) {
      steps.add(ProofAdd([]));
    }
    final p = DratProof(steps: steps);
    final formula = writeDimacs(withCore);
    try {
      kernel.checkDrat(formula, p.toDratText());
    } on kernel.Rejection catch (e) {
      fail('core $core not certifiable: $e\n$formula\n${p.toDratText()}');
    }
  }
  count();
}

Cnf random3sat(Rng rng, int n, int m) {
  final cnf = Cnf.empty(n);
  for (var i = 0; i < m; i++) {
    // Three distinct variables, random signs: classic uniform 3-SAT.
    late List<int> vs;
    while (true) {
      vs = [rng.below(n), rng.below(n), rng.below(n)];
      if (vs[0] != vs[1] && vs[1] != vs[2] && vs[0] != vs[2]) {
        break;
      }
    }
    cnf.addClause(
        [for (final v in vs) Var.fromIndex(v).lit(rng.next() & 1 == 1)]);
  }
  return cnf;
}

void main() {
  test('exhaustive 3 vars 3 clauses width 2 raw', () {
    // Raw: includes the empty clause, repeated literals (x x) and
    // tautologies (x ¬x). 3 vars: 1 + 6 + 21 = 28 clauses.
    final (total, sat, unsat) = runDomain(3, 2, true, 3, '3v/3c/w2 raw');
    expect(total, equals(1 + 28 + 28 * 29 ~/ 2 + 28 * 29 * 30 ~/ 6));
    expect(sat > 1000 && unsat > 500, isTrue,
        reason: 'both answers exercised: $sat/$unsat');
  }, timeout: const Timeout(Duration(minutes: 10)));

  test('exhaustive 3 vars 4 clauses width 3 sets', () {
    // 26 non-empty non-tautological clauses of width <= 3.
    final (total, sat, unsat) = runDomain(3, 3, false, 4, '3v/4c/w3');
    const u = 26;
    expect(
        total,
        equals(1 +
            u +
            u * (u + 1) ~/ 2 +
            u * (u + 1) * (u + 2) ~/ 6 +
            u * (u + 1) * (u + 2) * (u + 3) ~/ 24));
    expect(sat > 1000 && unsat > 1000, isTrue,
        reason: 'both answers exercised: $sat/$unsat');
  }, timeout: const Timeout(Duration(minutes: 10)));

  test('exhaustive 4 vars 3 clauses width 2 sets', () {
    final (total, sat, unsat) = runDomain(4, 2, false, 3, '4v/3c/w2');
    const u = 8 + 24; // 8 units, 24 binary non-tautological sets
    expect(
        total, equals(1 + u + u * (u + 1) ~/ 2 + u * (u + 1) * (u + 2) ~/ 6));
    expect(sat > 1000 && unsat > 100, isTrue,
        reason: 'both answers exercised: $sat/$unsat');
  }, timeout: const Timeout(Duration(minutes: 10)));

  // Assumption API over a whole domain: every formula of <= 2 raw
  // clauses of width <= 2 over 3 variables, against every
  // assumption set of <= 3 literals (contradictory pairs and
  // repeats included). The assumptions may also name a 4th variable
  // that no clause mentions.
  test('exhaustive assumption domain', () {
    final universe = clauseUniverse(3, 2, true);
    final lits = <Lit>[];
    for (var v = 0; v < 4; v++) {
      lits.add(Var.fromIndex(v).positive());
      lits.add(Var.fromIndex(v).negative());
    }
    final assumptionSets = <List<Lit>>[[]];
    for (final a in lits) {
      assumptionSets.add([a]);
      for (final b in lits) {
        assumptionSets.add([a, b]);
        for (final c in lits) {
          assumptionSets.add([a, b, c]);
        }
      }
    }
    var solves = 0, cores = 0, sat = 0;
    final t = Stopwatch()..start();
    forEachMultiset(universe, 2, (cs) {
      final cnf = cnfFrom(3, cs);
      for (final a in assumptionSets) {
        solves += 1;
        final s = Solver.fromCnfWithProof(cnf);
        final expected = brute(cnf, a);
        switch (s.solveWithAssumptions(a)) {
          case SolveResult.Sat:
            sat += 1;
            expect(expected, isTrue,
                reason:
                    'SAT but formula+assumptions UNSAT: $a\n${writeDimacs(cnf)}');
            expect(cnf.isSatisfiedBy(s.model()), isTrue);
            for (final l in a) {
              expect(s.model()[l.variable.index], equals(!l.isNegated()),
                  reason: 'assumption $l not honoured');
            }
          case SolveResult.Unsat:
            expect(expected, isFalse,
                reason:
                    'UNSAT but formula+assumptions SAT: $a\n${writeDimacs(cnf)}');
            checkCore(cnf, a, s, () => cores += 1);
          case SolveResult.Unknown:
            fail('Unknown without budget');
        }
      }
    });
    t.stop();
    stderr.writeln('[audit] assumption domain: $solves solves ($sat SAT, '
        '$cores certified cores) in ${t.elapsed}');
    expect(sat > 1000 && cores > 1000, isTrue);
  }, timeout: const Timeout(Duration(minutes: 15)));

  test('seeded random 3sat near the phase transition', () {
    final t = Stopwatch()..start();
    var sat = 0, unsat = 0, total = 0;
    for (var n = 5; n <= 20; n++) {
      final rng = Rng(-4549198573597622272 ^ (n * 0x9E3779B9));
      // Fewer instances at larger n: brute force is 2^n.
      final instances = n <= 14 ? 150 : 25;
      for (var i = 0; i < instances; i++) {
        // Ratio sweep 3.8 .. 4.8 around 4.26.
        final ratio = 3.8 + (i % 11) * 0.1;
        final m = (n * ratio).round();
        final cnf = random3sat(rng, n, m);
        total += 1;
        switch (verifyFormula(cnf, '3sat n=$n i=$i')) {
          case SolveResult.Sat:
            sat += 1;
          default:
            unsat += 1;
        }
      }
    }
    t.stop();
    stderr.writeln('[audit] random 3-SAT n=5..20: $total formulas ($sat SAT, '
        '$unsat UNSAT) in ${t.elapsed}');
    expect(sat > 300 && unsat > 300, isTrue, reason: '$sat/$unsat');
  }, timeout: const Timeout(Duration(minutes: 15)));

  test('random assumption calls on one solver match brute force', () {
    final rng = Rng(-6530782409335220616); // 0xA55E000012345678
    var sat = 0, unsat = 0, cores = 0;
    for (var round = 0; round < 400; round++) {
      final vars = 3 + rng.below(10);
      final extra = rng.below(vars * 2);
      final cnf = random3sat(rng, vars, vars * 3 + extra);
      // One long-lived solver answers many assumption queries:
      // learned clauses persist between them.
      final s = Solver.fromCnfWithProof(cnf);
      final formulaSat = brute(cnf, []);
      for (var q = 0; q < 12; q++) {
        final k = rng.below(5);
        final a = [
          for (var i = 0; i < k; i++) rng.lit(vars + (q % 2))
        ]; // sometimes a fresh var
        final expected = brute(cnf, a);
        switch (s.solveWithAssumptions(a)) {
          case SolveResult.Sat:
            sat += 1;
            expect(expected, isTrue,
                reason: 'round $round q $q: SAT but UNSAT');
            expect(cnf.isSatisfiedBy(s.model()), isTrue);
            expect(a.every((l) => s.model()[l.variable.index] != l.isNegated()),
                isTrue);
          case SolveResult.Unsat:
            unsat += 1;
            expect(expected, isFalse,
                reason: 'round $round q $q: UNSAT but SAT');
            checkCore(cnf, a, s, () => cores += 1);
          case SolveResult.Unknown:
            fail('no budget');
        }
      }
      // After many assumption calls the plain answer is still right,
      // and an UNSAT answer still carries a full checkable proof.
      switch (s.solve()) {
        case SolveResult.Sat:
          expect(formulaSat, isTrue);
          expect(cnf.isSatisfiedBy(s.model()), isTrue);
        case SolveResult.Unsat:
          expect(formulaSat, isFalse);
          certify(cnf, s.proof()!, 'after assumption calls');
        case SolveResult.Unknown:
          throw StateError('unreachable');
      }
    }
    stderr.writeln(
        '[audit] assumption calls: $sat SAT, $unsat UNSAT, $cores certified cores');
    expect(sat > 500 && unsat > 500, isTrue);
  }, timeout: const Timeout(Duration(minutes: 15)));

  test('incremental batches keep proofs checkable', () {
    final rng = Rng(0x1AC3000000000042);
    var proofs = 0;
    for (var round = 0; round < 300; round++) {
      final vars = 4 + rng.below(8);
      final s = Solver();
      expect(s.enableProof(), isTrue);
      s.reserveVars(vars);
      final all = Cnf.empty(vars);
      for (var batch = 0; batch < 8; batch++) {
        for (var i = 0, n = 2 + rng.below(vars); i < n; i++) {
          final width = 1 + rng.below(3);
          final c = [for (var j = 0; j < width; j++) rng.lit(vars)];
          all.addClause(c);
          s.addClause(c);
        }
        final expected = brute(all, []);
        switch (s.solve()) {
          case SolveResult.Sat:
            expect(expected, isTrue, reason: 'round $round batch $batch');
            expect(all.isSatisfiedBy(s.model()), isTrue);
          case SolveResult.Unsat:
            expect(expected, isFalse);
            certify(all, s.proof()!, 'incremental round $round batch $batch');
            proofs += 1;
            break;
          case SolveResult.Unknown:
            fail('no budget');
        }
      }
    }
    stderr.writeln('[audit] incremental proofs certified: $proofs');
    expect(proofs > 100, isTrue);
  }, timeout: const Timeout(Duration(minutes: 15)));

  test('zero conflict budget is unknown and recovery is correct', () {
    final rng = Rng(-5704371878018154495); // 0xB0D6000000000001
    for (var round = 0; round < 300; round++) {
      final vars = 5 + rng.below(8);
      final extra = rng.below(vars);
      final cnf = random3sat(rng, vars, vars * 4 + extra);
      final s = Solver.fromCnfWithProof(cnf);
      final knownUnsat = !s.isOk();
      s.setConflictBudget(0);
      final r0 = s.solve();
      if (knownUnsat) {
        expect(r0, equals(SolveResult.Unsat));
      } else {
        expect(r0, equals(SolveResult.Unknown),
            reason: 'round $round: budget 0 must be Unknown');
        expect(s.model().isEmpty && s.failedAssumptions().isEmpty, isTrue);
      }
      // Lift the budget: the answer must now be the true one and any
      // proof recorded across the Unknown call must still check.
      s.setConflictBudget(null);
      final expected = brute(cnf, []);
      switch (s.solve()) {
        case SolveResult.Sat:
          expect(expected, isTrue);
          expect(cnf.isSatisfiedBy(s.model()), isTrue);
        case SolveResult.Unsat:
          expect(expected, isFalse);
          certify(cnf, s.proof()!, 'after Unknown');
        case SolveResult.Unknown:
          fail('Unknown without budget');
      }
    }
  }, timeout: const Timeout(Duration(minutes: 10)));

  test('tiny budgets never give a wrong answer', () {
    final rng = Rng(-5704371878018154494); // 0xB0D6000000000002
    var unknown = 0, decided = 0;
    for (var round = 0; round < 400; round++) {
      final vars = 8 + rng.below(8);
      final cnf = random3sat(rng, vars, (vars * 4.4).toInt());
      final expected = brute(cnf, []);
      for (final budget in [1, 2, 3, 5, 8]) {
        final s = Solver.fromCnfWithProof(cnf);
        s.setConflictBudget(budget);
        // Resume repeatedly with fresh small budgets: Unknown,
        // Unknown, ... answer.
        var calls = 0;
        resume:
        while (true) {
          calls += 1;
          expect(calls < 10000, isTrue,
              reason: 'no progress with budget $budget');
          switch (s.solve()) {
            case SolveResult.Unknown:
              unknown += 1;
              expect(s.model(), isEmpty);
              s.setConflictBudget(budget);
            case SolveResult.Sat:
              decided += 1;
              expect(expected, isTrue,
                  reason: 'round $round budget $budget: wrong SAT');
              expect(cnf.isSatisfiedBy(s.model()), isTrue);
              break resume;
            case SolveResult.Unsat:
              decided += 1;
              expect(expected, isFalse,
                  reason: 'round $round budget $budget: wrong UNSAT');
              certify(cnf, s.proof()!, 'tiny budget resume');
              break resume;
          }
        }
      }
    }
    stderr.writeln(
        '[audit] tiny budgets: $unknown Unknown answers, $decided decided');
    expect(unknown > 100, isTrue,
        reason: 'budgets must actually bite: $unknown');
  }, timeout: const Timeout(Duration(minutes: 15)));

  test('conflict budget counts down across calls', () {
    // PHP(5,4) takes well over 3 conflicts.
    final cnf = pigeonhole(4);
    final s = Solver.fromCnf(cnf);
    s.setConflictBudget(3);
    expect(s.solve(), equals(SolveResult.Unknown));
    final c1 = s.stats().conflicts;
    expect(c1 <= 3 + 1, isTrue, reason: 'overran a 3-conflict budget: $c1');
    // The budget is spent: later calls give Unknown immediately,
    // doing no work.
    expect(s.solve(), equals(SolveResult.Unknown));
    expect(s.stats().conflicts, equals(c1),
        reason: 'an exhausted budget must stop the search at once');
    s.setConflictBudget(null);
    expect(s.solve(), equals(SolveResult.Unsat));
  });

  test('work budget is honest', () {
    final rng = Rng(0x0B0D6E70);
    var unknown = 0;
    for (var i = 0; i < 200; i++) {
      final vars = 8 + rng.below(8);
      final cnf = random3sat(rng, vars, (vars * 4.4).toInt());
      final expected = brute(cnf, []);
      final s = Solver.fromCnfWithProof(cnf);
      // Each Unknown throws the partial assignment away (restart), so
      // a budget smaller than the work to reach one conflict can never
      // make progress. Callers that resume must therefore grow the
      // budget; this one doubles it, which is how an anytime caller
      // should behave.
      var budget = 1 + rng.below(8);
      s.setWorkBudget(budget);
      var guard = 0;
      resume:
      while (true) {
        guard += 1;
        expect(guard < 1000, isTrue,
            reason: 'doubling the work budget must terminate');
        switch (s.solve()) {
          case SolveResult.Unknown:
            unknown += 1;
            expect(s.model(), isEmpty);
            budget *= 2;
            s.setWorkBudget(budget);
          case SolveResult.Sat:
            expect(expected, isTrue);
            expect(cnf.isSatisfiedBy(s.model()), isTrue);
            break resume;
          case SolveResult.Unsat:
            expect(expected, isFalse);
            certify(cnf, s.proof()!, 'work budget resume');
            break resume;
        }
      }
    }
    expect(unknown > 50, isTrue, reason: 'work budget must bite: $unknown');
  }, timeout: const Timeout(Duration(minutes: 15)));

  test('same input same answer stats and proof', () {
    final rng = Rng(-2414492350224007165); // 0xDE7E000000000003
    final corpus = <Cnf>[
      for (var i = 0; i < 60; i++)
        random3sat(rng, 20 + i % 15, (4.3 * (20 + i % 15)).toInt()),
      pigeonhole(5),
      pigeonhole(6),
    ];
    for (var i = 0; i < corpus.length; i++) {
      final cnf = corpus[i];
      (List<SolveResult>, List<bool>, Stats, String) run(bool budgeted) {
        final s = Solver.fromCnfWithProof(cnf);
        if (budgeted) {
          s.setConflictBudget(7);
        }
        final answers = [s.solve()];
        while (answers.last == SolveResult.Unknown) {
          s.setConflictBudget(7);
          answers.add(s.solve());
        }
        final model = s.model().toList();
        return (answers, model, s.stats(), s.proof()!.toDratText());
      }

      bool runsEqual((List<SolveResult>, List<bool>, Stats, String) a,
          (List<SolveResult>, List<bool>, Stats, String) b) {
        if (a.$1.length != b.$1.length || a.$2.length != b.$2.length) {
          return false;
        }
        for (var k = 0; k < a.$1.length; k++) {
          if (a.$1[k] != b.$1[k]) {
            return false;
          }
        }
        for (var k = 0; k < a.$2.length; k++) {
          if (a.$2[k] != b.$2[k]) {
            return false;
          }
        }
        return a.$3 == b.$3 && a.$4 == b.$4;
      }

      for (final budgeted in [false, true]) {
        final (a, b) = (run(budgeted), run(budgeted));
        expect(runsEqual(a, b), isTrue,
            reason: 'formula $i budgeted=$budgeted: runs differ');
      }
      // Clause order is part of the input: a permuted formula may
      // legitimately differ, but must still be answered correctly
      // (checked elsewhere).
    }
  }, timeout: const Timeout(Duration(minutes: 15)));

  test('pigeonhole up to 6 is certified and learns', () {
    for (var n = 1; n <= 6; n++) {
      final cnf = pigeonhole(n);
      final s = Solver.fromCnfWithProof(cnf);
      expect(s.solve(), equals(SolveResult.Unsat), reason: 'PHP(${n + 1},$n)');
      final p = s.proof()!;
      certify(cnf, p, 'PHP(${n + 1},$n)');
      final adds = p.steps.where((s) => s is ProofAdd).length;
      stderr.writeln('[audit] PHP(${n + 1},$n): conflicts '
          '${s.stats().conflicts}, learned ${s.stats().learned}, '
          'proof steps ${p.steps.length}, adds $adds');
      if (n >= 3) {
        expect(s.stats().learned > 0, isTrue,
            reason: 'PHP(${n + 1},$n) must need learning');
      }
      // Every learned clause is logged, the empty clause ends the
      // proof.
      expect(adds > s.stats().learned, isTrue);
      final last = p.steps.last;
      expect(last is ProofAdd && last.lits.isEmpty, isTrue);
    }
  }, timeout: const Timeout(Duration(minutes: 10)));

  test('pigeonhole with a free hole is sat', () {
    // n pigeons, n holes: SAT. Drop the last pigeon's rows.
    for (var n = 2; n <= 7; n++) {
      final full = pigeonhole(n);
      final cnf = Cnf.empty(full.numVars);
      // pigeonhole(n) numbers pigeons 0..=n; remove every clause
      // mentioning pigeon n.
      for (final c in full.clauses) {
        if (c.every((l) => l.variable.index ~/ n < n)) {
          cnf.addClause(c);
        }
      }
      final s = Solver.fromCnf(cnf);
      expect(s.solve(), equals(SolveResult.Sat), reason: 'PHP-minus-one n=$n');
      expect(cnf.isSatisfiedBy(s.model()), isTrue);
    }
  }, timeout: const Timeout(Duration(minutes: 10)));

  test('parity and xor families', () {
    for (var n = 3; n <= 21; n++) {
      final cnf = xorCycle(n);
      final s = Solver.fromCnfWithProof(cnf);
      if (n % 2 == 1) {
        expect(s.solve(), equals(SolveResult.Unsat), reason: 'xor cycle $n');
        certify(cnf, s.proof()!, 'xor cycle $n');
      } else {
        expect(s.solve(), equals(SolveResult.Sat), reason: 'xor cycle $n');
        expect(cnf.isSatisfiedBy(s.model()), isTrue);
      }
    }
    for (var k = 2; k <= 14; k++) {
      final bad = xorChainPair(k, true);
      var s = Solver.fromCnfWithProof(bad);
      expect(s.solve(), equals(SolveResult.Unsat), reason: 'xor chain pair $k');
      certify(bad, s.proof()!, 'xor chain pair $k');
      final good = xorChainPair(k, false);
      s = Solver.fromCnf(good);
      expect(s.solve(), equals(SolveResult.Sat), reason: 'single xor chain $k');
      expect(good.isSatisfiedBy(s.model()), isTrue);
    }
    for (final n in [3, 4, 5, 6]) {
      final cnf = tseitinComplete(n);
      final s = Solver.fromCnfWithProof(cnf);
      expect(s.solve(), equals(SolveResult.Unsat), reason: 'Tseitin K$n');
      final p = s.proof()!;
      stderr.writeln('[audit] Tseitin K$n: ${cnf.numVars} vars, '
          '${cnf.clauses.length} clauses, conflicts ${s.stats().conflicts}, '
          'proof steps ${p.steps.length}');
      certify(cnf, p, 'Tseitin K$n');
    }
  }, timeout: const Timeout(Duration(minutes: 15)));

  test('medium instances exercise restarts and reduction with certified proofs',
      () {
    final rng = Rng(0x0ED1000000000007);
    var certified = 0, maxRestarts = 0, maxDeleted = 0;
    final t = Stopwatch()..start();
    for (var i = 0; i < 40; i++) {
      final n = 70 + (i % 5) * 5;
      final cnf = random3sat(rng, n, (n * 4.4).toInt());
      final s = Solver.fromCnfWithProof(cnf);
      switch (s.solve()) {
        case SolveResult.Sat:
          expect(cnf.isSatisfiedBy(s.model()), isTrue);
        case SolveResult.Unsat:
          certify(cnf, s.proof()!, 'medium $i');
          certified += 1;
        case SolveResult.Unknown:
          fail('unreachable');
      }
      if (s.stats().restarts > maxRestarts) {
        maxRestarts = s.stats().restarts;
      }
      if (s.stats().deleted > maxDeleted) {
        maxDeleted = s.stats().deleted;
      }
      final deletes = s.proof()!.steps.where((st) => st is ProofDelete).length;
      expect(deletes, equals(s.stats().deleted),
          reason: 'every deletion is logged exactly once');
    }
    t.stop();
    stderr.writeln('[audit] medium: certified $certified, '
        'max restarts $maxRestarts, max deleted $maxDeleted, ${t.elapsed}');
    expect(certified > 5, isTrue);
    expect(maxRestarts > 0, isTrue, reason: 'restarts never happened');
  }, timeout: const Timeout(Duration(minutes: 15)));

  test('clause database reduction keeps proofs and models sound', () {
    final rng = Rng(0x00DE1E7E00000001);
    var unsatDeleting = 0, satDeleting = 0;
    for (var i = 0; i < 4; i++) {
      final n = 175 + i * 3;
      final cnf = random3sat(rng, n, (n * 4.4).toInt());
      final s = Solver.fromCnfWithProof(cnf);
      final r = s.solve();
      final deletes = s.proof()!.steps.where((st) => st is ProofDelete).length;
      expect(deletes, equals(s.stats().deleted),
          reason: 'each deletion logged exactly once');
      for (final st in s.proof()!.steps) {
        if (st is ProofDelete) {
          expect(st.lits.length >= 3, isTrue,
              reason: 'binary/unit clauses are never deleted');
        }
      }
      switch (r) {
        case SolveResult.Sat:
          expect(cnf.isSatisfiedBy(s.model()), isTrue);
          if (s.stats().deleted > 0) {
            satDeleting += 1;
          }
        case SolveResult.Unsat:
          certify(cnf, s.proof()!, 'reduction $i');
          if (s.stats().deleted > 0) {
            unsatDeleting += 1;
          }
        case SolveResult.Unknown:
          throw StateError('unreachable');
      }
      // The same solver, reused under assumptions after the
      // reduction.
      final a = [Var.fromIndex(0).positive(), Var.fromIndex(1).negative()];
      var cores = 0;
      switch (s.solveWithAssumptions(a)) {
        case SolveResult.Sat:
          expect(cnf.isSatisfiedBy(s.model()), isTrue);
          expect(s.model()[0] && !s.model()[1], isTrue);
        case SolveResult.Unsat:
          checkCore(cnf, a, s, () => cores += 1);
        case SolveResult.Unknown:
          throw StateError('unreachable');
      }
    }
    stderr.writeln('[audit] reduction: $unsatDeleting UNSAT and '
        '$satDeleting SAT runs deleted clauses');
    expect(unsatDeleting + satDeleting >= 2, isTrue,
        reason: 'reduce_db must actually run');
    expect(unsatDeleting >= 1, isTrue);
  }, timeout: const Timeout(Duration(minutes: 20)));

  test('medium assumption fuzz is certified', () {
    final rng = Rng(0x0FA2000000000009);
    var sat = 0, cores = 0, finals = 0;
    for (var round = 0; round < 60; round++) {
      final n = 30 + rng.below(40);
      final ratio = 3.8 + rng.below(9) * 0.1;
      final cnf = random3sat(rng, n, (n * ratio).toInt());
      final s = Solver.fromCnfWithProof(cnf);
      for (var q = 0; q < 20; q++) {
        final k = 1 + rng.below(6);
        final a = [for (var i = 0; i < k; i++) rng.lit(n)];
        switch (s.solveWithAssumptions(a)) {
          case SolveResult.Sat:
            sat += 1;
            expect(cnf.isSatisfiedBy(s.model()), isTrue,
                reason: 'round $round q $q');
            expect(a.every((l) => s.model()[l.variable.index] != l.isNegated()),
                isTrue);
          case SolveResult.Unsat:
            checkCore(cnf, a, s, () => cores += 1);
          case SolveResult.Unknown:
            throw StateError('unreachable');
        }
        if (!s.isOk()) {
          break;
        }
      }
      switch (s.solve()) {
        case SolveResult.Sat:
          expect(cnf.isSatisfiedBy(s.model()), isTrue);
        case SolveResult.Unsat:
          certify(cnf, s.proof()!, 'medium fuzz $round');
          finals += 1;
        case SolveResult.Unknown:
          throw StateError('unreachable');
      }
    }
    stderr.writeln('[audit] medium assumption fuzz: $sat SAT answers, '
        '$cores certified cores, $finals certified final refutations');
    expect(sat > 100 && cores > 100 && finals > 5, isTrue);
  }, timeout: const Timeout(Duration(minutes: 20)));

  test('search statistics fingerprint pins the heuristics', () {
    final observed = <(String, int, int, int, int)>[];
    for (final n in [5, 6, 7]) {
      final s = Solver.fromCnf(pigeonhole(n));
      expect(s.solve(), equals(SolveResult.Unsat));
      final st = s.stats();
      observed.add((
        'PHP(${n + 1},$n)',
        st.conflicts,
        st.restarts,
        st.deleted,
        st.learned
      ));
    }
    final rng = Rng(0x00DE1E7E00000001);
    const n = 175;
    final cnf = random3sat(rng, n, (n * 4.4).toInt());
    final s = Solver.fromCnf(cnf);
    final r = s.solve();
    final st = s.stats();
    observed.add((
      'random n=175 ${r.name}',
      st.conflicts,
      st.restarts,
      st.deleted,
      st.learned
    ));
    for (final o in observed) {
      stderr.writeln('[audit] fingerprint $o');
    }
    const expected = [
      ('PHP(6,5)', 150, 1, 0, 149),
      ('PHP(7,6)', 788, 5, 0, 787),
      ('PHP(8,7)', 4719, 24, 3311, 4718),
      ('random n=175 Unsat', 4710, 24, 3310, 4709),
    ];
    expect(observed.length, equals(expected.length));
    for (var i = 0; i < expected.length; i++) {
      expect(observed[i].toString(), equals(expected[i].toString()),
          reason:
              'search heuristics changed; see the doc comment of this test');
    }
  }, timeout: const Timeout(Duration(minutes: 10)));

  test('malformed dimacs is always an error', () {
    const bad = [
      ('', 'missing header'),
      ('c only a comment\n', 'missing header'),
      ('1 2 0\n', 'clause before header'),
      ('p cnf 2 1\np cnf 2 1\n1 0\n', 'duplicate header'),
      ('p cnf 2\n1 0\n', 'short header'),
      ('p cnf 2 1 7\n1 0\n', 'long header'),
      ('p dnf 2 1\n1 0\n', 'wrong format word'),
      ('p cnf -2 1\n1 0\n', 'negative var count'),
      ('p cnf 2 -1\n1 0\n', 'negative clause count'),
      ('p cnf x 1\n1 0\n', 'non-numeric var count'),
      ('p cnf 2 1.5\n1 0\n', 'fractional clause count'),
      ('p cnf 2 1\n1 3 0\n', 'var out of range'),
      ('p cnf 2 1\n-3 0\n', 'negative var out of range'),
      ('p cnf 2 1\n1 2\n', 'unterminated clause'),
      ('p cnf 2 2\n1 0\n', 'too few clauses'),
      ('p cnf 2 1\n1 0\n2 0\n', 'too many clauses'),
      ('p cnf 2 1\n1 x 0\n', 'bad token'),
      ('p cnf 2 1\n1 2.0 0\n', 'float literal'),
      ('p cnf 2 1\n1 99999999999999999999 0\n', 'overflowing literal'),
      ('p cnf 2 1\n1 -9223372036854775808 0\n', 'i64 min literal'),
      ('p cnf 2 0\n1 0\n', 'clause with zero declared'),
      ('p cnf 0 1\n1 0\n', 'literal with zero vars'),
      ('p cnf 4294967296 0\n', 'var count beyond limit'),
    ];
    for (final (text, why) in bad) {
      try {
        final c = parseDimacs(text);
        fail('$why: accepted malformed input $text as $c');
      } on DimacsError {
        // Expected.
      } catch (e) {
        fail('$why: reader threw $e on $text');
      }
    }
  });

  test('dimacs edge cases that must parse', () {
    // Empty formula, empty clause, comments anywhere, CRLF, tabs,
    // spanning lines, SATLIB `%`.
    const ok = [
      ('p cnf 0 0\n', 0, 0),
      ('p cnf 5 0\n', 5, 0),
      ('p cnf 0 1\n0\n', 0, 1),
      ('p cnf 1 2\n1 0\n0\n', 1, 2),
      ('c hi\np cnf 2 1\nc mid\n1\nc inside clause\n2 0\n', 2, 1),
      ('p cnf 2 1\r\n1 -2 0\r\n', 2, 1),
      ('p cnf 2 1\n\t1\t-2\t0\n', 2, 1),
      ('p cnf 2 1\n1 0\n%\n0\ngarbage\n', 2, 1),
      ('p cnf 2 2\n1 0 2 0\n', 2, 2),
      ('  p cnf 2 1  \n 1 0 \n', 2, 1),
      ('p cnf 3 1\n1 -1 1 0\n', 3, 1), // duplicates/tautology are legal
    ];
    for (final (text, vars, clauses) in ok) {
      try {
        final c = parseDimacs(text);
        expect((c.numVars, c.clauses.length), equals((vars, clauses)),
            reason: text);
      } on DimacsError catch (e) {
        fail('$text: $e');
      }
    }
  });

  test('solver and kernel read dimacs identically', () {
    const texts = [
      '',
      'p cnf 2 1\n1 0\n',
      '1 2 0\n',
      'p cnf 2 1\np cnf 2 1\n1 0\n',
      'p cnf 2\n1 0\n',
      'p cnf 2 1\n1 3 0\n',
      'p cnf 2 1\n1 2\n',
      'p cnf 2 2\n1 0\n',
      'p cnf 2 1\n1 0\n2 0\n',
      'p cnf 2 1\n1 x 0\n',
      'p cnf 2 1\n+1 0\n',
      'p cnf 2 1\n1 -0\n',
      'p cnf 2 1\n1 00\n',
      'p cnf 2 1\n01 0\n',
      'p cnf 0 0\n',
      'p cnf 0 1\n0\n',
      'p cnf 2 1\n1 0\n%\n',
      'p cnf 2 1\r\n1 -2 0\r\n',
      'p cnf 2 1\n1 -1 0\n',
      'p cnf 2 1\ncnf stuff\n1 0\n',
      'c x\np cnf 2 1\nc y\n1\n2 0\n',
      'p cnf 2 1\n1 0 2\n',
      'p cnf 2 1\n1 0\nx 0\n',
      'p  cnf  2   1\n1 0\n',
      'p cnf 2 1\n1 99999999999999999999 0\n',
      'p cnf -2 1\n1 0\n',
      'p cnf 2 1 7\n1 0\n',
      'p cnf +2 1\n1 0\n',
      'p cnf 02 1\n1 0\n',
      'p cnf 2 01\n1 0\n',
      'p cnf 2 1\n-01 0\n',
      'p cnf 2 1\n-0 1 0\n',
      'p cnf 2 1\n+0\n',
      'p cnf 2 1\n1 0\n+',
    ];
    final disagreements = [];
    for (final t in texts) {
      var ours = false;
      try {
        parseDimacs(t);
        ours = true;
      } on DimacsError {
        ours = false;
      }
      var theirs = false;
      try {
        kernel.checkDrat(t, '0\n');
        theirs = true;
      } on kernel.ParseRejection {
        theirs = false;
      } on kernel.Rejection {
        theirs = true;
      }
      if (ours != theirs) {
        disagreements.add((t, ours, theirs));
      }
    }
    expect(disagreements, isEmpty,
        reason:
            'solver/kernel DIMACS disagreement (text, solver accepts, kernel accepts): $disagreements');
  });

  test('dimacs rejects non canonical integers', () {
    for (final tok in [
      '+1',
      '+0',
      '-0',
      '-00',
      '00',
      '01',
      '-01',
      '007',
      '1-',
      '--1',
      '+',
      '-'
    ]) {
      final text = 'p cnf 2 1\n$tok 1 0\n';
      try {
        parseDimacs(text);
        fail('$tok accepted');
      } on DimacsError catch (e) {
        expect(
            e.kind is BadLiteral && (e.kind as BadLiteral).token == tok, isTrue,
            reason: '$tok -> $e');
      }
    }
    // `-0` must not terminate a clause: it is an error, not two
    // clauses.
    expect(() => parseDimacs('p cnf 1 2\n1 -0 1 0\n'),
        throwsA(isA<DimacsError>()));
    for (final header in [
      'p cnf +2 1\n',
      'p cnf 2 +1\n',
      'p cnf 02 1\n',
      'p cnf 2 01\n',
      'p cnf 00 0\n',
      'p cnf -0 0\n'
    ]) {
      try {
        parseDimacs('${header}1 0\n');
        fail('$header accepted');
      } on DimacsError catch (e) {
        expect(e.kind, isA<BadHeader>(), reason: header);
      }
    }
    // The canonical forms still parse, including a bare `0` count.
    expect(parseDimacs('p cnf 0 0\n').numVars, equals(0));
    expect(parseDimacs('p cnf 10 1\n-10 9 0\n').numVars, equals(10));
  });

  test('dimacs limits', () {
    const big = 'p cnf 1048577 0\n';
    try {
      parseDimacs(big);
      fail('accepted over-limit header');
    } on DimacsError catch (e) {
      expect(e.kind, isA<TooManyVars>());
    }
    expect(parseDimacsWithLimit(big, 2000000).numVars, equals(1048577));
    expect(() => parseDimacsWithLimit('p cnf 10 0\n', 9),
        throwsA(isA<DimacsError>()));
    expect(parseDimacsWithLimit('p cnf 10 0\n', 10).numVars, equals(10));
    // Limits above the encoding ceiling are clamped, never wrapping.
    expect(
        () => parseDimacsWithLimit('p cnf 4294967297 0\n', 0x7FFFFFFFFFFFFFFF),
        throwsA(isA<DimacsError>()));
    // A header at exactly 2^31 vars parses (no clause allocation
    // depends on it).
    final c = parseDimacsWithLimit(
        'p cnf 2147483648 1\n2147483648 0\n', 0x7FFFFFFFFFFFFFFF);
    expect(c.clauses[0][0].variable.index, equals((1 << 31) - 1));
    // A hostile clause count in the header allocates nothing.
    expect(() => parseDimacs('p cnf 3 18446744073709551615\n1 0\n'),
        throwsA(isA<DimacsError>()));
    // Very long single clause and many clauses parse linearly.
    final long = StringBuffer('p cnf 5000 1\n');
    for (var v = 1; v <= 5000; v++) {
      long.write('$v ');
    }
    long.write('0\n');
    expect(parseDimacs(long.toString()).clauses[0].length, equals(5000));
  });

  test('dimacs round trip solves identically', () {
    final rng = Rng(-3338639569951129599); // 0xD1AAC50000000001
    for (var i = 0; i < 200; i++) {
      final vars = 2 + rng.below(8);
      final cnf = randomCnf(rng, vars, vars * 4);
      final back = parseDimacs(writeDimacs(cnf));
      expect(back, equals(cnf));
    }
  });

  test('proof enable rules', () {
    final s = Solver();
    s.reserveVars(3); // creating variables is not touching the set
    expect(s.enableProof(), isTrue);
    expect(s.enableProof(), isTrue,
        reason: 'idempotent before the first clause');
    s.addClause([Var.fromIndex(0).positive()]);
    expect(!s.enableProof() || s.proof() != null, isTrue);
    final late = Solver();
    late.addClause([Var.fromIndex(0).positive()]);
    expect(late.enableProof(), isFalse, reason: 'late enable must refuse');
    expect(late.proof(), isNull);
    expect(late.takeProof(), isNull);
  });

  test('add clause after unsat and degenerate clauses', () {
    final x = Var.fromIndex(0);
    final s = Solver();
    s.enableProof();
    expect(s.addClause([x.positive(), x.negative()]), isTrue,
        reason: 'tautology is accepted and ignored');
    expect(s.addClause([x.positive(), x.positive()]), isTrue,
        reason: 'duplicate literal collapses to a unit');
    expect(s.addClause([x.negative()]), isFalse, reason: 'contradicting unit');
    expect(s.addClause([x.positive()]), isFalse,
        reason: 'adding after UNSAT is a no-op');
    expect(s.isOk(), isFalse);
    expect(s.solve(), equals(SolveResult.Unsat));
    expect(s.solveWithAssumptions([x.positive()]), equals(SolveResult.Unsat));
    expect(s.failedAssumptions(), isEmpty);
    final cnf = Cnf.empty(1);
    cnf.addClause([x.positive(), x.negative()]);
    cnf.addClause([x.positive(), x.positive()]);
    cnf.addClause([x.negative()]);
    certify(cnf, s.proof()!, 'degenerate clauses');
  });

  test('sat model covers variables no clause mentions', () {
    final s = Solver();
    s.reserveVars(10);
    s.addClause([Var.fromIndex(2).positive()]);
    expect(s.solve(), equals(SolveResult.Sat));
    expect(s.model().length, equals(10));
    expect(s.model()[2], isTrue);
    // A variable created later is not in an older model.
    final v = s.newVar();
    expect(s.modelValue(v), isNull);
    expect(s.solve(), equals(SolveResult.Sat));
    expect(s.modelValue(v), isNotNull);
  });

  test('solver reusable after every kind of answer', () {
    final (a, b) = (Var.fromIndex(0), Var.fromIndex(1));
    final s = Solver();
    s.addClause([a.positive(), b.positive()]);
    expect(s.solveWithAssumptions([a.negative(), b.negative()]),
        equals(SolveResult.Unsat));
    expect(s.failedAssumptions().length, equals(2));
    expect(s.solve(), equals(SolveResult.Sat));
    expect(s.failedAssumptions(), isEmpty,
        reason: 'core must be cleared by the next call');
    s.setConflictBudget(0);
    expect(s.solve(), equals(SolveResult.Unknown));
    s.setConflictBudget(null);
    expect(s.solveWithAssumptions([a.negative()]), equals(SolveResult.Sat));
    expect(!s.model()[0] && s.model()[1], isTrue);
    s.addClause([a.negative()]);
    s.addClause([b.negative()]);
    expect(s.solve(), equals(SolveResult.Unsat));
  });
}

/// Cycle of n variables, each adjacent pair XOR = 1 (x_i !=
/// x_{i+1}): satisfiable iff n is even.
Cnf xorCycle(int n) {
  final cnf = Cnf.empty(n);
  for (var i = 0; i < n; i++) {
    final (a, b) = (Var.fromIndex(i), Var.fromIndex((i + 1) % n));
    cnf.addClause([a.positive(), b.positive()]);
    cnf.addClause([a.negative(), b.negative()]);
  }
  return cnf;
}

/// XOR of `k` variables via a Tseitin chain t_1 = x_1^x_2,
/// t_2 = t_1^x_3, ..., asserted to `parity`, over the same inputs
/// twice with opposite parity (so UNSAT), or once (SAT).
Cnf xorChainPair(int k, bool contradictory) {
  final cnf = Cnf.empty(k);
  var next = k;
  void chain(Cnf cnf, bool parity) {
    var acc = Var.fromIndex(0);
    for (var i = 1; i < k; i++) {
      final x = Var.fromIndex(i);
      final t = Var.fromIndex(next);
      next += 1;
      // t = acc XOR x
      for (final (a, b, _) in [
        (false, false, true),
        (false, true, false),
        (true, false, false),
        (true, true, true)
      ]) {
        final allowedT = a ^ b;
        // Forbid (acc=a, x=b, t=!allowed_t)
        cnf.addClause([acc.lit(a), x.lit(b), t.lit(allowedT)]);
      }
      acc = t;
    }
    cnf.addClause([acc.lit(!parity)]);
  }

  chain(cnf, false);
  if (contradictory) {
    chain(cnf, true);
  }
  return cnf;
}

/// Tseitin formula on K_n: one boolean per edge, each vertex's
/// incident edges XOR to its charge; exactly one vertex is charged,
/// so the total parity is odd and the formula is UNSAT (every edge
/// is counted at two vertices).
Cnf tseitinComplete(int n) {
  // Edge {i, j} (i < j) gets the index of its position in
  // lexicographic order.
  int edge(int a, int b) {
    final (i, j) = (a < b ? a : b, a < b ? b : a);
    return i * n - i * (i + 1) ~/ 2 + (j - i - 1);
  }

  final m = n * (n - 1) ~/ 2;
  final cnf = Cnf.empty(m);
  for (var v = 0; v < n; v++) {
    final vars = <int>[];
    for (var u = 0; u < n; u++) {
      if (u != v) vars.add(edge(v, u));
    }
    final charge = v == 0;
    // Forbid every assignment of incident edges whose parity !=
    // charge.
    for (var bits = 0; bits < (1 << vars.length); bits++) {
      var ones = 0;
      for (var b = 0; b < vars.length; b++) {
        if (bits >> b & 1 == 1) ones += 1;
      }
      if ((ones % 2 == 1) != charge) {
        cnf.addClause([
          for (var i = 0; i < vars.length; i++)
            Var.fromIndex(vars[i]).lit(bits >> i & 1 == 1)
        ]);
      }
    }
  }
  return cnf;
}
