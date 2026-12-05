/// Per-binding refinement checker (LANG23 PR 23-C).
///
/// The Dart lane of the reference top-level module.
library;

import 'package:coding_adventures_constraint_core/constraint_core.dart' as core;
import 'package:coding_adventures_constraint_engine/constraint_engine.dart'
    as eng;
import 'package:coding_adventures_constraint_instructions/constraint_instructions.dart'
    as ins;
import 'package:coding_adventures_constraint_vm/constraint_vm.dart' as vm;
import 'package:coding_adventures_lang_refined_types/lang_refined_types.dart'
    as rlt;

// ---------------------------------------------------------------------------
// Evidence — what we know about the value being checked
// ---------------------------------------------------------------------------

/// What the checker knows about the value of the binding being annotated.
sealed class Evidence {
  const Evidence();
}

/// The value is a compile-time integer constant (literal, enum member, …).
final class Concrete extends Evidence {
  const Concrete(this.value);

  final BigInt value;
}

/// A set of predicates holds over the value at this program point.
///
/// Each predicate is expressed over the variable `"__v"` — the same
/// sentinel the checker uses internally.
final class Predicated extends Evidence {
  Predicated(List<rlt.Predicate> preds) : preds = List.of(preds);

  final List<rlt.Predicate> preds;
}

/// Nothing is known about the value at compile time.
final class Unconstrained extends Evidence {
  const Unconstrained();
}

// ---------------------------------------------------------------------------
// CheckOutcome — the three LANG23 outcomes
// ---------------------------------------------------------------------------

/// A counter-example produced when the solver finds a concrete violation.
class CounterExample {
  const CounterExample({required this.value, required this.description});

  /// The integer value that violates the annotation predicate.
  final BigInt value;

  /// Human-readable description of the violation.
  final String description;

  @override
  bool operator ==(Object other) =>
      other is CounterExample &&
      other.value == value &&
      other.description == description;

  @override
  int get hashCode => Object.hash(value, description);
}

/// The outcome of a single refinement proof obligation.
sealed class CheckOutcome {
  const CheckOutcome();

  /// Return `true` if this outcome is [ProvenSafe].
  bool isSafe() => this is ProvenSafe;

  /// Return `true` if this outcome is [ProvenUnsafe].
  bool isUnsafe() => this is ProvenUnsafe;

  /// Return `true` if this outcome is [Unknown].
  bool isUnknown() => this is Unknown;

  /// Extract the counter-example if [ProvenUnsafe], otherwise null.
  CounterExample? counterExample() => null;
}

/// The annotation predicate holds for every value consistent with the
/// evidence.
final class ProvenSafe extends CheckOutcome {
  const ProvenSafe();

  @override
  bool operator ==(Object other) => other is ProvenSafe;

  @override
  int get hashCode => 0x5afe;
}

/// The solver found a concrete value consistent with the evidence that
/// violates the annotation predicate.
final class ProvenUnsafe extends CheckOutcome {
  const ProvenUnsafe(CounterExample counterExample)
      : _counterExample = counterExample;

  final CounterExample _counterExample;

  @override
  CounterExample? counterExample() => _counterExample;

  @override
  bool operator ==(Object other) =>
      other is ProvenUnsafe && other._counterExample == _counterExample;

  @override
  int get hashCode => _counterExample.hashCode;
}

/// The solver could not determine the outcome.
final class Unknown extends CheckOutcome {
  const Unknown(this.reason);

  final String reason;

  @override
  bool operator ==(Object other) => other is Unknown && other.reason == reason;

  @override
  int get hashCode => reason.hashCode;
}

// ---------------------------------------------------------------------------
// Checker — the main entry point
// ---------------------------------------------------------------------------

/// The refinement obligation checker.
///
/// Construct once and call [check] for each proof obligation. The
/// checker is stateless between calls.
class Checker {
  /// Construct a new checker.
  Checker();

  /// Check a single refinement proof obligation.
  CheckOutcome check(rlt.RefinedType annotation, Evidence evidence) {
    // ── (1) Unrefined annotation → nothing to prove ──────────────────────
    final predicate = annotation.predicate;
    if (predicate == null) {
      return const ProvenSafe();
    }

    // ── (2) Kind must be solver-supported in v1 ───────────────────────────
    if (!annotation.kind.isSolverSupported()) {
      return Unknown(
          'kind `${annotation.kind}` is not supported by the solver in v1; '
          'predicate degrades to a runtime check');
    }

    // ── (3) Dispatch on evidence type ─────────────────────────────────────
    if (evidence is Concrete) {
      return _checkConcrete(evidence.value, annotation, predicate);
    } else if (evidence is Predicated) {
      return _checkPredicated(evidence.preds, annotation, predicate);
    } else {
      return const Unknown(
          'value is unconstrained at compile time; emitting runtime check');
    }
  }

  /// Concrete evidence: direct evaluation, solver fallback for
  /// multi-variable LinearCmp.
  CheckOutcome _checkConcrete(
      BigInt value, rlt.RefinedType annotation, rlt.Predicate predicate) {
    // Fast path: evaluate the predicate directly without the solver.
    final direct = _evalPredicateConcrete(predicate, value);
    if (direct == true) {
      return const ProvenSafe();
    } else if (direct == false) {
      return ProvenUnsafe(CounterExample(
          value: value,
          description:
              'value $value violates annotation `${annotation.kind}`'));
    } else {
      return _checkConcreteViaSolver(value, annotation, predicate);
    }
  }

  CheckOutcome _checkConcreteViaSolver(
      BigInt value, rlt.RefinedType annotation, rlt.Predicate predicate) {
    // Strategy: assert x = value AND ¬P(x), then check-sat.
    // UNSAT → value satisfies P → ProvenSafe.
    // SAT → value violates P → ProvenUnsafe.
    final lowered = predicate.toConstraintPredicate('__v');
    if (lowered == null) {
      return const Unknown(
          'predicate contains Opaque; cannot evaluate with solver');
    }
    final negP = _negate(lowered);

    final prog = _startProgramForKind(annotation.kind)
        .assertEqInt('__v', value)
        .assertPred(negP)
        .checkSat()
        .build();

    // Unreachable in practice: this fallback runs only when direct
    // evaluation gives up (opaque/multi-var/overflow), and each of
    // those makes the solver refuse (opaque lowering, undeclared
    // names, out-of-fragment literals) — so the answer below is
    // always Unknown. The arms stay for defense in depth (the
    // reference carries them too); the differential exercises
    // these paths comparatively.
    eng.SolverResult result;
    try {
      result = vm.checkSat(prog);
      // coverage:ignore-start
    } on vm.VmError catch (e) {
      return Unknown('VM error: $e');
    }
    // coverage:ignore-end
    // coverage:ignore-start
    if (result is eng.Unsat) {
      return const ProvenSafe();
    } else if (result is eng.Sat) {
      return ProvenUnsafe(CounterExample(
          value: value,
          description:
              'value $value violates annotation `${annotation.kind}`'));
    }
    // coverage:ignore-end
    else {
      return Unknown((result as eng.Unknown).reason);
    }
  }

  /// Predicated evidence: refutation query `evidence ∧ ¬annotation`.
  CheckOutcome _checkPredicated(List<rlt.Predicate> evidencePreds,
      rlt.RefinedType annotation, rlt.Predicate annotationPred) {
    // Lower annotation predicate to its negation in core form.
    final loweredAnn = annotationPred.toConstraintPredicate('__v');
    if (loweredAnn == null) {
      return const Unknown(
          'annotation predicate is Opaque; cannot reason with solver');
    }
    final negP = _negate(loweredAnn);

    // Lower evidence predicates.
    final evidenceCore = <core.Predicate>[];
    for (final ep in evidencePreds) {
      final lowered = ep.toConstraintPredicate('__v');
      if (lowered == null) {
        return const Unknown(
            'evidence contains Opaque predicate; cannot reason fully');
      }
      evidenceCore.add(lowered);
    }

    // ── Pass 1: check-sat only (no get-model) ─────────────────────────────
    //
    // We deliberately separate the SAT check from model extraction so that
    // an UNSAT result (which forbids get-model) doesn't produce a VmError.
    final checkProg = _startProgramWithBounds(annotation, evidenceCore, negP,
        withModel: false);

    eng.SolverResult satResult;
    try {
      satResult = vm.checkSat(checkProg);
    } on vm.VmError catch (e) {
      return Unknown('VM error: $e');
    }

    if (satResult is eng.Unsat) {
      // ── UNSAT: evidence entails annotation → safe ──────────────────
      return const ProvenSafe();
    } else if (satResult is eng.Unknown) {
      // ── UNKNOWN: solver gave up → defer to runtime ─────────────────
      return Unknown(satResult.reason);
    } else {
      // ── SAT: there exists a witness violating the annotation ────────
      // Pass 2: re-run with get-model to extract the counter-example.
      final modelProg = _startProgramWithBounds(annotation, evidenceCore, negP,
          withModel: true);

      eng.Model? model;
      try {
        model = vm.getModel(modelProg);
      } on vm.VmError {
        model = null;
      }
      if (model != null) {
        final cxValue = _extractIntValue(model, '__v');
        return ProvenUnsafe(CounterExample(
            value: cxValue,
            description: 'counter-example $cxValue is consistent with evidence '
                'but violates annotation `${annotation.kind}`'));
      } else {
        // SAT but model not extractable — still unsafe, no specific value.
        return ProvenUnsafe(CounterExample(
            value: BigInt.zero,
            description: 'annotation `${annotation.kind}` is violated '
                '(no specific counter-example available)'));
      }
    }
  }

  /// Build the refutation program: kind bounds + evidence + ¬annotation,
  /// with an optional trailing `GetModel`.
  ins.Program _startProgramWithBounds(rlt.RefinedType annotation,
      List<core.Predicate> evidenceCore, core.Predicate negP,
      {required bool withModel}) {
    var b = _startProgramForKind(annotation.kind);
    final bounds = annotation.kind.integerBounds();
    if (bounds != null) {
      b = b.assertGeInt('__v', bounds.$1).assertLeInt('__v', bounds.$2);
    }
    for (final ep in evidenceCore) {
      b = b.assertPred(ep);
    }
    b = b.assertPred(negP).checkSat();
    if (withModel) {
      b = b.getModel();
    }
    return b.build();
  }
}

/// Try to evaluate [predicate] at a concrete integer [value].
///
/// Returns true/false if decidable, null if the predicate cannot be
/// evaluated without a solver.
bool? _evalPredicateConcrete(rlt.Predicate predicate, BigInt value) {
  if (predicate is rlt.Range) {
    if (predicate.lo != null && value < predicate.lo!) {
      return false;
    }
    if (predicate.hi != null) {
      final ok = predicate.inclusiveHi
          ? value <= predicate.hi!
          : value < predicate.hi!;
      if (!ok) {
        return false;
      }
    }
    return true;
  } else if (predicate is rlt.Membership) {
    return predicate.values.contains(value);
  } else if (predicate is rlt.And) {
    for (final p in predicate.parts) {
      final r = _evalPredicateConcrete(p, value);
      if (r == false) {
        return false;
      } else if (r == null) {
        return null;
      }
    }
    return true;
  } else if (predicate is rlt.Or) {
    for (final p in predicate.parts) {
      final r = _evalPredicateConcrete(p, value);
      if (r == true) {
        return true;
      } else if (r == null) {
        return null;
      }
    }
    return false;
  } else if (predicate is rlt.Not) {
    final r = _evalPredicateConcrete(predicate.inner, value);
    return r == null ? null : !r;
  } else if (predicate is rlt.LinearCmp) {
    // Evaluable iff all coefficients are over the same "__v" variable.
    if (!predicate.coefs.every((c) => c.$1.name == '__v')) {
      return null; // multi-variable: defer to solver
    }
    // Checked arithmetic: on i128 overflow return null so the solver
    // handles it instead.
    var acc = BigInt.zero;
    for (final (_, c) in predicate.coefs) {
      final term = _checkedMul(c, value);
      if (term == null) {
        return null;
      }
      final sum = _checkedAdd(acc, term);
      if (sum == null) {
        return null;
      }
      acc = sum;
    }
    switch (predicate.op) {
      case rlt.CmpOp.Lt:
        return acc < predicate.rhs;
      case rlt.CmpOp.Le:
        return acc <= predicate.rhs;
      case rlt.CmpOp.Eq:
        return acc == predicate.rhs;
      case rlt.CmpOp.Ge:
        return acc >= predicate.rhs;
      case rlt.CmpOp.Gt:
        return acc > predicate.rhs;
    }
  } else {
    return null;
  }
}

final BigInt _minI128 = -(BigInt.one << 127);
final BigInt _maxI128 = (BigInt.one << 127) - BigInt.one;

/// Checked multiply in i128 range, or null on overflow.
BigInt? _checkedMul(BigInt a, BigInt b) {
  final m = a * b;
  if (m < _minI128 || m > _maxI128) {
    return null;
  }
  return m;
}

/// Checked add in i128 range, or null on overflow.
BigInt? _checkedAdd(BigInt a, BigInt b) {
  final s = a + b;
  if (s < _minI128 || s > _maxI128) {
    return null;
  }
  return s;
}

/// Return the [core.Sort] for the given [Kind].
core.Sort _kindToSort(rlt.Kind kind) {
  if (kind.isInteger()) {
    return const core.SortInt();
  } else if (kind is rlt.KindBool) {
    return const core.SortBool();
  }
  // Fallback (callers check isSolverSupported first, so this arm is
  // unreachable from check()).
  // coverage:ignore-start
  else {
    return core.SortUninterpreted(kind.toString());
  }
  // coverage:ignore-end
}

/// Return the tightest supported [core.Logic] for a given sort.
core.Logic _sortToLogic(core.Sort sort) {
  if (sort is core.SortBool) {
    return core.Logic.QF_Bool;
  } else if (sort is core.SortInt) {
    return core.Logic.QF_LIA;
  }
  // coverage:ignore-start
  else {
    return core.Logic.QF_LIA; // best-effort
  }
  // coverage:ignore-end
}

/// Negate a [core.Predicate] by wrapping in `Not`.
core.Predicate _negate(core.Predicate p) => core.PNot(p);

/// Create a [vm.ProgramBuilder] pre-configured for the given [Kind].
vm.ProgramBuilder _startProgramForKind(rlt.Kind kind) {
  final sort = _kindToSort(kind);
  final logic = _sortToLogic(sort);
  final builder = vm.ProgramBuilder().setLogic(logic);
  if (sort is core.SortBool) {
    return builder.declareBool('__v');
  }
  return builder.declareInt('__v');
}

/// Extract an integer value from a model (0 fallback).
BigInt _extractIntValue(eng.Model model, String varName) {
  final v = model.get(varName);
  if (v is eng.ValueInt) {
    return v.value;
  }
  return BigInt.zero;
}

// ---------------------------------------------------------------------------
// Obligation — higher-level API for the compiler pass
// ---------------------------------------------------------------------------

/// A single refinement proof obligation: one annotated binding at one use site.
class Obligation {
  /// Construct a new obligation.
  Obligation(
      {required this.label, required this.annotation, required this.evidence});

  /// A human-readable label for use in error messages.
  final String label;

  /// The declared annotation type.
  final rlt.RefinedType annotation;

  /// What is known about the value at the point of use.
  final Evidence evidence;

  /// Run this obligation through [checker] and return the outcome.
  CheckOutcome check(Checker checker) => checker.check(annotation, evidence);
}

/// Run a batch of obligations and collect their outcomes.
///
/// Returns `(label, outcome)` pairs in the same order as [obligations].
List<(String, CheckOutcome)> checkAll(List<Obligation> obligations) {
  final checker = Checker();
  return [for (final ob in obligations) (ob.label, ob.check(checker))];
}
