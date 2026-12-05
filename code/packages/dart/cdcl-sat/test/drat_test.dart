/// Every UNSAT answer is certified by the trusted kernel
/// (5 tests).
///
/// Positive corpus: every UNSAT formula is solved with proof logging
/// on, and the kernel must accept. Negative corpus: each proof is
/// damaged (truncated, reordered, tampered, replayed against a
/// satisfiable weakening) and the kernel must reject. "Invalid" is
/// decided by construction or by the naive checker below, never by
/// the kernel itself.
library;

import 'dart:io';

import 'package:coding_adventures_cdcl_sat/cdcl_sat.dart';
import 'package:coding_adventures_drat_check/drat_check.dart' as kernel;
import 'package:test/test.dart';

import 'common.dart';

// ---------------------------------------------------------------------------
// A naive, independent DRAT checker over DIMACS integers.
// ---------------------------------------------------------------------------

/// Unit propagation by repeated full scans, from the literals in
/// [assumed].
bool naiveConflict(List<List<int>> db, List<int> assumed) {
  final truth = <int>[];
  for (final l in assumed) {
    if (truth.contains(-l)) {
      return true;
    }
    if (!truth.contains(l)) {
      truth.add(l);
    }
  }
  while (true) {
    var changed = false;
    for (final c in db) {
      if (c.any((l) => truth.contains(l))) {
        continue;
      }
      final open = [
        for (final l in c)
          if (!truth.contains(-l)) l
      ];
      if (open.isEmpty) {
        return true;
      }
      final u = open.first;
      if (open.every((x) => x == u)) {
        truth.add(u);
        changed = true;
      }
    }
    if (!changed) {
      return false;
    }
  }
}

bool naiveImplied(List<List<int>> db, List<int> lemma) {
  bool rup(List<int> c) => naiveConflict(db, [for (final l in c) -l]);
  if (rup(lemma)) {
    return true;
  }
  if (lemma.isEmpty) {
    return false;
  }
  final p = lemma.first;
  for (final d in db) {
    if (!d.contains(-p)) {
      continue;
    }
    final r = List<int>.of(lemma)
      ..addAll([
        for (final l in d)
          if (l != -p) l
      ]);
    if (!rup(r)) {
      return false;
    }
  }
  return true;
}

bool sameSet(List<int> a, List<int> b) {
  List<int> norm(List<int> c) {
    final v = List<int>.of(c)..sort();
    var j = 0;
    for (var i = 0; i < v.length; i++) {
      if (j == 0 || v[i] != v[j - 1]) {
        v[j] = v[i];
        j += 1;
      }
    }
    return v.sublist(0, j);
  }

  final na = norm(a), nb = norm(b);
  return na.length == nb.length &&
      [for (var i = 0; i < na.length; i++) na[i] == nb[i]].every((e) => e);
}

/// Whether the naive checker accepts [proof] for [formula].
bool naiveAccepts(List<List<int>> formula, List<(bool, List<int>)> proof) {
  final db = [for (final c in formula) List<int>.of(c)];
  for (final (delete, c) in proof) {
    if (delete) {
      final i = db.indexWhere((d) => sameSet(d, c));
      if (i < 0) {
        return false;
      }
      db.removeAt(i);
    } else {
      if (!naiveImplied(db, c)) {
        return false;
      }
      if (c.isEmpty) {
        return true;
      }
      db.add(List<int>.of(c));
    }
  }
  return false;
}

// ---------------------------------------------------------------------------
// Conversions
// ---------------------------------------------------------------------------

List<int> ints(List<Lit> c) => [for (final l in c) l.toDimacs()];

List<(bool, List<int>)> steps(DratProof proof) => [
      for (final s in proof.steps)
        switch (s) {
          ProofAdd(:final lits) => (false, ints(lits)),
          ProofDelete(:final lits) => (true, ints(lits)),
        }
    ];

String text(List<(bool, List<int>)> steps) {
  final out = StringBuffer();
  for (final (delete, c) in steps) {
    if (delete) {
      out.write('d ');
    }
    for (final l in c) {
      out.write('$l ');
    }
    out.write('0\n');
  }
  return out.toString();
}

List<(bool, List<int>)> cloneSteps(List<(bool, List<int>)> steps) =>
    [for (final s in steps) (s.$1, List<int>.of(s.$2))];

/// Solves with logging on; returns the proof steps if UNSAT.
List<(bool, List<int>)>? unsatProof(Cnf cnf) {
  final s = Solver.fromCnfWithProof(cnf);
  if (s.solve() != SolveResult.Unsat) {
    return null;
  }
  final p = s.proof()!;
  expect(p.derivesEmptyClause(), isTrue,
      reason: 'an UNSAT proof must end in the empty clause');
  return steps(p);
}

/// The UNSAT part of the VER09 differential corpus, plus pigeonhole.
List<Cnf> unsatCorpus() {
  final rng = Rng(-7046029254386353131); // 0x9E3779B97F4A7C15
  final out = <Cnf>[];
  while (out.length < 600) {
    final vars = 3 + rng.below(10);
    final clauses = (vars * (4.0 + 3.0 * (rng.below(100) / 100.0))).toInt();
    final cnf = randomCnf(rng, vars, clauses);
    if (!bruteForceSat(cnf, [])) {
      out.add(cnf);
    }
  }
  for (var holes = 1; holes <= 6; holes++) {
    out.add(pigeonhole(holes));
  }
  return out;
}

/// Harder formulas: pure 3-CNF with 30–50 variables at five clauses
/// per variable, past the phase transition, so almost all are UNSAT
/// and their proofs are long enough to damage in many places. Too
/// big for brute force; the solver's UNSAT answers here are trusted
/// only because the kernel certifies them in the test that uses
/// them.
List<Cnf> hardUnsatCorpus() {
  final rng = Rng(0x0005EED500000003);
  final out = <Cnf>[];
  while (out.length < 60) {
    final vars = 30 + rng.below(21);
    final cnf = Cnf.empty(vars);
    for (var i = 0; i < 5 * vars; i++) {
      cnf.addClause([for (var j = 0; j < 3; j++) rng.lit(vars)]);
    }
    if (Solver.fromCnf(cnf).solve() == SolveResult.Unsat) {
      out.add(cnf);
    }
  }
  return out;
}

void main() {
  test('every unsat answer is certified', () {
    var lemmas = 0;
    final corpus = unsatCorpus();
    for (var i = 0; i < corpus.length; i++) {
      final cnf = corpus[i];
      final proof = unsatProof(cnf);
      if (proof == null) {
        fail('formula $i is UNSAT by brute force');
      }
      try {
        final accepted = kernel.checkDrat(writeDimacs(cnf), text(proof));
        lemmas += accepted.lemmas;
      } on kernel.Rejection catch (e) {
        fail('formula $i: kernel rejected the solver\'s proof: $e');
      }
    }
    expect(lemmas > 2000, isTrue,
        reason: 'the corpus should make the solver learn: $lemmas');
  });

  test('the largest pigeonhole proof is certified', () {
    final cnf = pigeonhole(7);
    final proof = unsatProof(cnf);
    if (proof == null) {
      fail('PHP(8,7) is UNSAT');
    }
    kernel.checkDrat(writeDimacs(cnf), text(proof));
  });

  test('damaged proofs are all rejected', () {
    final rng = Rng(0x0BAD900F);
    final rejected = [0, 0, 0, 0, 0, 0];
    final base = unsatCorpus();
    final corpus = <Cnf>[
      for (var i = 0; i < base.length; i += 3) base[i],
      ...hardUnsatCorpus(),
    ];
    for (var i = 0; i < corpus.length; i++) {
      final cnf = corpus[i];
      final formulaText = writeDimacs(cnf);
      final formula = [for (final c in cnf.clauses) ints(c)];
      final proof = unsatProof(cnf);
      if (proof == null) {
        fail('formula $i is UNSAT');
      }
      try {
        kernel.checkDrat(formulaText, text(proof));
      } on kernel.Rejection catch (e) {
        fail('formula $i: valid proof rejected: $e');
      }
      final last = proof.length - 1;
      expect(proof[last].$1, isFalse);
      expect(proof[last].$2, isEmpty, reason: 'the empty clause comes last');
      final refutableByPropagation = naiveConflict(formula, []);

      // Truncated: drop the empty clause.
      kernel.Rejection? r;
      try {
        kernel.checkDrat(formulaText, text(proof.sublist(0, last)));
        fail('formula $i: truncated proof accepted');
      } on kernel.Rejection catch (e) {
        r = e;
      }
      expect(r, equals(const kernel.NoEmptyClause()), reason: 'formula $i');
      rejected[0] += 1;

      // Truncated: cut in the middle of a step (the last
      // non-empty step of any kind before the empty clause).
      List<int>? cutFrom;
      for (var k = last - 1; k >= 0; k--) {
        if (proof[k].$2.isNotEmpty) {
          cutFrom = proof[k].$2;
          break;
        }
      }
      if (cutFrom != null) {
        final t = StringBuffer(text(proof.sublist(0, last)));
        for (final l in cutFrom) {
          t.write('$l ');
        }
        kernel.Rejection? r2;
        try {
          kernel.checkDrat(formulaText, t.toString());
          fail('formula $i: mid-step cut accepted');
        } on kernel.Rejection catch (e) {
          r2 = e;
        }
        expect(r2 is kernel.ParseRejection && r2.error is kernel.TruncatedError,
            isTrue,
            reason: 'formula $i');
        rejected[1] += 1;
      }

      // Reordered: the empty clause first.
      if (!refutableByPropagation) {
        final moved = <(bool, List<int>)>[
          (false, <int>[]),
          ...proof.sublist(0, last),
        ];
        kernel.Rejection? r3;
        try {
          kernel.checkDrat(formulaText, text(moved));
          fail('formula $i: reordered proof accepted');
        } on kernel.Rejection catch (e) {
          r3 = e;
        }
        expect(r3, equals(const kernel.NotImplied(step: 0, line: 1)));
        rejected[2] += 1;
      }

      // Reordered: a lemma that does not follow from the formula
      // alone, moved ahead of the lemmas it was derived from.
      int? kMove;
      for (var k = 0; k < last; k++) {
        if (!proof[k].$1 && !naiveImplied(formula, proof[k].$2)) {
          kMove = k;
          break;
        }
      }
      if (kMove != null) {
        final moved = <(bool, List<int>)>[
          proof[kMove],
          for (var j = 0; j < proof.length; j++)
            if (j != kMove) proof[j],
        ];
        kernel.Rejection? r4;
        try {
          kernel.checkDrat(formulaText, text(moved));
          fail('formula $i: reordered proof accepted');
        } on kernel.Rejection catch (e) {
          r4 = e;
        }
        expect(r4, equals(const kernel.NotImplied(step: 0, line: 1)),
            reason: 'formula $i');
        rejected[3] += 1;
      }

      // Tampered: flip one literal of one lemma; counted when the
      // naive checker confirms the damage.
      for (var t = 0; t < 6; t++) {
        final adds = [
          for (var k = 0; k < last; k++)
            if (!proof[k].$1 && proof[k].$2.isNotEmpty) k
        ];
        if (adds.isEmpty) {
          break;
        }
        final k = adds[rng.below(adds.length)];
        final bad = cloneSteps(proof);
        final pos = rng.below(bad[k].$2.length);
        bad[k].$2[pos] = -bad[k].$2[pos];
        if (!naiveAccepts(formula, bad)) {
          try {
            kernel.checkDrat(formulaText, text(bad));
            fail('formula $i: tampered proof accepted');
          } on kernel.Rejection {
            // Expected.
          }
          rejected[4] += 1;
        }
      }

      // Tampered: delete a clause that is not there.
      final absent = List<int>.of(formula[0])..add(cnf.numVars + 1);
      final bad = <(bool, List<int>)>[
        (true, absent),
        ...proof,
      ];
      kernel.Rejection? r6;
      try {
        kernel.checkDrat(formulaText, text(bad));
        fail('formula $i: absent delete accepted');
      } on kernel.Rejection catch (e) {
        r6 = e;
      }
      expect(r6, equals(const kernel.DeleteAbsent(step: 0, line: 1)));
      rejected[5] += 1;
    }
    stderr.writeln('damaged proofs rejected, by kind: $rejected');
    // Every kind of damage was actually exercised, many times.
    expect(rejected.every((n) => n > 50), isTrue, reason: '$rejected');
  });

  test('proofs are rejected against satisfiable weakenings', () {
    var checked = 0;
    for (final cnf in unsatCorpus().where((c) => c.numVars <= 12)) {
      final proof = unsatProof(cnf);
      if (proof == null) {
        fail('UNSAT');
      }
      // Drop clauses from the end until the formula becomes
      // satisfiable.
      final weak = Cnf(
          numVars: cnf.numVars,
          clauses: [for (final c in cnf.clauses) List<Lit>.of(c)]);
      while (!bruteForceSat(weak, [])) {
        weak.clauses.removeLast();
      }
      try {
        kernel.checkDrat(writeDimacs(weak), text(proof));
        fail('a proof was accepted for a satisfiable formula');
      } on kernel.Rejection {
        // Expected.
      }
      checked += 1;
    }
    expect(checked > 500, isTrue);
  });

  test('unsat under assumptions is not a refutation', () {
    // (x1 → x2) with x1 and ¬x2 assumed is UNSAT, but the formula is
    // not: the proof has no empty clause and the kernel says so.
    final s = Solver();
    s.enableProof();
    final x1 = Lit.fromDimacs(1)!;
    final x2 = Lit.fromDimacs(2)!;
    s.addClause([x1.negate(), x2]);
    expect(
        s.solveWithAssumptions([x1, x2.negate()]), equals(SolveResult.Unsat));
    final p = s.proof()!;
    expect(p.derivesEmptyClause(), isFalse);
    kernel.Rejection? r;
    try {
      kernel.checkDrat('p cnf 2 1\n-1 2 0\n', p.toDratText());
      fail('assumption proof accepted as refutation');
    } on kernel.Rejection catch (e) {
      r = e;
    }
    expect(r, equals(const kernel.NoEmptyClause()));
  });
}
