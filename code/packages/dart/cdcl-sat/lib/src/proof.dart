/// DRAT proofs: the solver's certificate of UNSAT.
///
/// Every clause the solver learns is recorded, in order, with every
/// deletion and finally the empty clause, for `drat-check` to replay.
/// Original clauses are never logged: they are the formula.
library;

import 'lit.dart';

/// One step of a DRAT proof.
sealed class ProofStep {
  const ProofStep();
}

/// A lemma: a clause implied by the formula and the lemmas before
/// it. Empty means UNSAT.
final class ProofAdd extends ProofStep {
  ProofAdd(List<Lit> lits) : lits = List<Lit>.of(lits);

  final List<Lit> lits;

  @override
  bool operator ==(Object other) =>
      other is ProofAdd && _litsEqual(other.lits, lits);

  @override
  int get hashCode => Object.hashAll(lits);
}

/// A clause removed from the solver's database.
final class ProofDelete extends ProofStep {
  ProofDelete(List<Lit> lits) : lits = List<Lit>.of(lits);

  final List<Lit> lits;

  @override
  bool operator ==(Object other) =>
      other is ProofDelete && _litsEqual(other.lits, lits);

  @override
  int get hashCode => Object.hashAll(lits);
}

bool _stepsEqual(List<ProofStep> a, List<ProofStep> b) {
  if (a.length != b.length) return false;
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) return false;
  }
  return true;
}

bool _litsEqual(List<Lit> a, List<Lit> b) {
  if (a.length != b.length) return false;
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) return false;
  }
  return true;
}

/// A DRAT proof, in the order the solver produced it.
class DratProof {
  DratProof({List<ProofStep>? steps}) : steps = steps ?? [];

  /// The steps, oldest first.
  final List<ProofStep> steps;

  /// Whether the proof ends the way a refutation must: by adding
  /// the empty clause.
  bool derivesEmptyClause() =>
      steps.any((s) => s is ProofAdd && s.lits.isEmpty);

  /// The proof in DRAT text format, one step per line: literals in
  /// DIMACS numbering ended by `0`, deletions prefixed with `d`.
  String toDratText() {
    final out = StringBuffer();
    for (final step in steps) {
      final List<Lit> lits;
      if (step is ProofDelete) {
        out.write('d ');
        lits = step.lits;
      } else {
        lits = (step as ProofAdd).lits;
      }
      for (final l in lits) {
        out.write('$l ');
      }
      out.write('0\n');
    }
    return out.toString();
  }

  @override
  bool operator ==(Object other) =>
      other is DratProof && _stepsEqual(other.steps, steps);

  @override
  int get hashCode => Object.hashAll(steps);
}
