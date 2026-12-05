/// The public entry points: limits, acceptances, rejections, and
/// the three [`checkDrat`] flavors.
library;

import 'check.dart';
import 'parse.dart';

/// The default cap on variable indices, in the formula and in the
/// proof: 2^20. The checker spends about 60 bytes per variable (two
/// watch lists and a value), so a hostile input can make it allocate
/// at most about 60 MB before checking a single step. Callers with
/// bigger formulas raise the limit with [`checkDratWithLimit`].
///
/// Raising it is a memory trade-off: tables are sized by the largest
/// variable index either input mentions, so a limit of `n` lets a few
/// bytes of hostile proof cost about `60·n` bytes.
const int defaultMaxVars = 1 << 20;

/// The default work budget, in literal visits: 2^32. That is seconds
/// to a minute of checking, which covers every proof this
/// repository's tests produce many times over, while a hostile proof
/// designed to be slow (RAT steps with many partners, repeated over
/// a large database) is cut off instead of running for hours.
/// Running out only ever rejects.
const int defaultMaxWork = 1 << 32;

// `maxVarLimit`, the largest variable cap `checkDrat` honors, is declared
// in `parse.dart` (the unit that bounds literal codes) and re-exported.
// ─── Limits ─────────────────────────────────────────────────────────────────

/// Bounds on what a check may cost.
class Limits {
  /// Limits of [maxVars] variables and [maxWork] work units.
  const Limits({this.maxVars = defaultMaxVars, this.maxWork = defaultMaxWork});

  /// Highest variable index accepted (capped at [maxVarLimit]).
  final int maxVars;

  /// Most work, in literal visits, before the check gives up.
  final int maxWork;

  @override
  bool operator ==(Object other) =>
      other is Limits && other.maxVars == maxVars && other.maxWork == maxWork;

  @override
  int get hashCode => Object.hash(maxVars, maxWork);
}

// ─── Verdicts ───────────────────────────────────────────────────────────────

/// A proof that passed: the formula is unsatisfiable.
class Accepted {
  const Accepted({
    required this.lemmas,
    required this.ratLemmas,
    required this.deletions,
    required this.emptyClauseLine,
    required this.work,
  });

  /// Lemmas checked and added, the empty clause included.
  final int lemmas;

  /// How many of them needed the RAT check (were not RUP).
  final int ratLemmas;

  /// Deletions performed.
  final int deletions;

  /// Proof line of the empty clause.
  final int emptyClauseLine;

  /// Work spent, in literal visits (compare [Limits.maxWork]).
  final int work;

  @override
  bool operator ==(Object other) =>
      other is Accepted &&
      other.lemmas == lemmas &&
      other.ratLemmas == ratLemmas &&
      other.deletions == deletions &&
      other.emptyClauseLine == emptyClauseLine &&
      other.work == work;

  @override
  int get hashCode =>
      Object.hash(lemmas, ratLemmas, deletions, emptyClauseLine, work);
}

/// Why a formula/proof pair did not verify.
sealed class Rejection implements Exception {
  const Rejection();
}

/// The formula or the proof could not be read.
final class ParseRejection extends Rejection {
  const ParseRejection(this.error);

  /// The read failure.
  final ParseError error;

  @override
  bool operator ==(Object other) =>
      other is ParseRejection && other.error == error;

  @override
  int get hashCode => error.hashCode;

  @override
  String toString() => '$error';
}

/// A lemma is neither RUP nor RAT.
final class NotImplied extends Rejection {
  const NotImplied({required this.step, required this.line});

  /// 0-based step index.
  final int step;

  /// Proof line.
  final int line;

  @override
  bool operator ==(Object other) =>
      other is NotImplied && other.step == step && other.line == line;

  @override
  int get hashCode => Object.hash(step, line);

  @override
  String toString() =>
      'proof line $line: lemma (step $step) is neither RUP nor RAT';
}

/// A deletion names a clause that is not in the database.
final class DeleteAbsent extends Rejection {
  const DeleteAbsent({required this.step, required this.line});

  /// 0-based step index.
  final int step;

  /// Proof line.
  final int line;

  @override
  bool operator ==(Object other) =>
      other is DeleteAbsent && other.step == step && other.line == line;

  @override
  int get hashCode => Object.hash(step, line);

  @override
  String toString() =>
      'proof line $line: deletion (step $step) of a clause that is not present';
}

/// The proof never adds the empty clause.
final class NoEmptyClause extends Rejection {
  const NoEmptyClause();

  @override
  bool operator ==(Object other) => other is NoEmptyClause;

  @override
  int get hashCode => 0xE4C1;

  @override
  String toString() => 'the proof never derives the empty clause';
}

/// The work budget ran out while checking a step. The proof may be
/// valid; it was not shown to be within the budget.
final class ResourceLimit extends Rejection {
  const ResourceLimit({required this.step, required this.line});

  /// 0-based step index.
  final int step;

  /// Proof line.
  final int line;

  @override
  bool operator ==(Object other) =>
      other is ResourceLimit && other.step == step && other.line == line;

  @override
  int get hashCode => Object.hash(step, line);

  @override
  String toString() =>
      'proof line $line: work budget exhausted while checking step $step';
}

// ─── Entry points ─────────────────────────────────────────────────────────────
//
// Named `checkDrat*`: bare `check` collides with `package:test`.

/// Check a DRAT [proof] against a DIMACS [formula], with the default
/// [Limits].
///
/// Returns the acceptance on success; throws [Rejection] otherwise.
Accepted checkDrat(String formula, String proof) =>
    checkDratWithLimits(formula, proof, const Limits());

/// Check with a custom variable limit and the default work budget.
Accepted checkDratWithLimit(String formula, String proof, int maxVars) =>
    checkDratWithLimits(
        formula, proof, Limits(maxVars: maxVars, maxWork: defaultMaxWork));

/// Check a DRAT [proof] against a DIMACS [formula] within [limits]:
/// variable indices above `limits.maxVars` (itself capped at
/// [maxVarLimit]) are rejected, and so is a proof whose check needs
/// more than `limits.maxWork`.
Accepted checkDratWithLimits(
    String formulaText, String proofText, Limits limits) {
  final maxVars = limits.maxVars < maxVarLimit ? limits.maxVars : maxVarLimit;
  Formula formula;
  try {
    formula = parseFormula(formulaText, maxVars);
  } on ParseError catch (e) {
    throw ParseRejection(e);
  }
  List<Step> steps;
  try {
    steps = parseProof(proofText, maxVars);
  } on ParseError catch (e) {
    throw ParseRejection(e);
  }
  // Size the tables for every variable either input mentions.
  var numVars = formula.numVars;
  for (final step in steps) {
    for (final lit in step.lits) {
      final need = litVar(lit) + 1;
      if (need > numVars) {
        numVars = need;
      }
    }
  }

  final clauses = [for (final c in formula.clauses) List<int>.of(c)];
  switch (runCheck(numVars, clauses, steps, limits.maxWork)) {
    case OutcomeRefuted(
        :final step,
        :final lemmas,
        :final ratLemmas,
        :final deletions,
        :final work
      ):
      return Accepted(
        lemmas: lemmas,
        ratLemmas: ratLemmas,
        deletions: deletions,
        emptyClauseLine: steps[step].line,
        work: work,
      );
    case OutcomeResourceLimit(:final step):
      throw ResourceLimit(step: step, line: steps[step].line);
    case OutcomeNotImplied(:final step):
      throw NotImplied(step: step, line: steps[step].line);
    case OutcomeDeleteAbsent(:final step):
      throw DeleteAbsent(step: step, line: steps[step].line);
    case OutcomeNoEmptyClause():
      throw const NoEmptyClause();
  }
}
