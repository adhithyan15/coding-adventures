/// Function-scope refinement checker (LANG23 PR 23-D).
///
/// The Dart lane of the reference `function_checker` module.
library;

import 'package:coding_adventures_lang_refined_types/lang_refined_types.dart'
    as rlt;

import 'checker.dart';

// ---------------------------------------------------------------------------
// Safety budgets — guard against adversarially-crafted or pathological CFGs.
// ---------------------------------------------------------------------------

/// Maximum CFG branch nesting depth before the walker emits Unknown.
const int _maxCfgDepth = 64;

/// Maximum total number of return sites before the walker stops traversal.
const int _maxReturnSites = 1024;

/// Maximum predicate nesting depth before substituteVar gives up.
/// Returns an [rlt.Opaque] predicate which causes Unknown.
const int _maxPredicateDepth = 256;

// ---------------------------------------------------------------------------
// BranchGuard — a guard condition on a named variable
// ---------------------------------------------------------------------------

/// A guard condition on a named function parameter, as seen in an `if`/`cond`.
class BranchGuard {
  const BranchGuard({required this.varName, required this.predicate});

  /// Name of the variable being tested (e.g., `"x"`).
  final String varName;

  /// The predicate that holds when the `then`-branch is taken.
  final rlt.Predicate predicate;
}

// ---------------------------------------------------------------------------
// ReturnValue — what a return statement produces
// ---------------------------------------------------------------------------

/// The value produced by a `return` statement in the simplified CFG.
sealed class ReturnValue {
  const ReturnValue();
}

/// A compile-time integer constant (e.g., the literal `0` or `255`).
final class Literal extends ReturnValue {
  const Literal(this.value);

  final BigInt value;
}

/// A function-scope variable returned directly.
///
/// The checker uses all predicates accumulated for [name] along the
/// current CFG path as the evidence. If no predicates are accumulated,
/// the evidence is [Unconstrained] and the outcome is [Unknown].
final class Variable extends ReturnValue {
  const Variable(this.name);

  final String name;
}

// ---------------------------------------------------------------------------
// CfgNode — the tree-structured CFG
// ---------------------------------------------------------------------------

/// A node in the simplified function body CFG.
sealed class CfgNode {
  const CfgNode();
}

/// A conditional branch splitting the path-predicate set into two.
final class Branch extends CfgNode {
  const Branch(
      {required this.guard, required this.thenNode, required this.elseNode});

  /// The guard condition.
  final BranchGuard guard;

  /// Taken when `guard.predicate` holds.
  final CfgNode thenNode;

  /// Taken when `Not(guard.predicate)` holds.
  final CfgNode elseNode;
}

/// A function return.
final class Return extends CfgNode {
  const Return(this.returnValue);

  final ReturnValue returnValue;
}

// ---------------------------------------------------------------------------
// FunctionSignature — parameter annotations + return type
// ---------------------------------------------------------------------------

/// The annotated signature of the function being checked.
class FunctionSignature {
  FunctionSignature(
      {required List<(String, rlt.RefinedType)> params,
      required this.returnType})
      : params = List.of(params);

  /// Named parameters with their declared types.
  final List<(String, rlt.RefinedType)> params;

  /// Declared return type.
  final rlt.RefinedType returnType;
}

// ---------------------------------------------------------------------------
// FunctionCheckResult — per-return-site and aggregate outcomes
// ---------------------------------------------------------------------------

/// The outcome for a single return site in the function.
class ReturnSiteOutcome {
  const ReturnSiteOutcome({required this.label, required this.outcome});

  /// Human-readable label for this return site.
  ///
  /// Examples: `"return 0"`, `"return 255"`, `"return var x"`.
  final String label;

  /// The checker outcome for this site.
  final CheckOutcome outcome;
}

/// The aggregate outcome of checking an entire function body.
class FunctionCheckResult {
  FunctionCheckResult({required List<ReturnSiteOutcome> returnSites})
      : returnSites = List.of(returnSites);

  /// Outcomes for each return site, in path-traversal order (DFS, then
  /// before else at each branch).
  final List<ReturnSiteOutcome> returnSites;

  /// Returns `true` if **every** return site is `ProvenSafe`.
  bool allProvenSafe() =>
      returnSites.isNotEmpty && returnSites.every((r) => r.outcome.isSafe());

  /// Returns `true` if **any** return site is `ProvenUnsafe`.
  bool hasViolation() => returnSites.any((r) => r.outcome.isUnsafe());

  /// Returns the first counter-example found (if any).
  CounterExample? firstCounterExample() {
    for (final r in returnSites) {
      final cx = r.outcome.counterExample();
      if (cx != null) {
        return cx;
      }
    }
    return null;
  }

  /// Returns the number of return sites that require a runtime check
  /// (`Unknown` outcome).
  int runtimeCheckCount() =>
      returnSites.where((r) => r.outcome.isUnknown()).length;

  /// Returns `true` if no return sites exist — the CFG has no returns.
  bool isVacuous() => returnSites.isEmpty;
}

// ---------------------------------------------------------------------------
// FunctionChecker — the main entry point for function-scope checking
// ---------------------------------------------------------------------------

/// Function-scope refinement checker.
class FunctionChecker {
  /// Construct a new function-scope checker.
  FunctionChecker();

  final Checker _checker = Checker();

  /// Check all return sites of [cfg] against [sig]'s return type.
  FunctionCheckResult checkFunction(FunctionSignature sig, CfgNode cfg) {
    // Seed the initial predicate scope with parameter annotations.
    final initScope = <String, List<rlt.Predicate>>{};
    for (final (name, refinedTy) in sig.params) {
      final pred = refinedTy.predicate;
      if (pred != null) {
        (initScope[name] ??= []).add(pred);
      }
    }

    final returnSites = <ReturnSiteOutcome>[];
    _walkCfg(cfg, initScope, sig.returnType, returnSites, 0);
    return FunctionCheckResult(returnSites: returnSites);
  }

  void _walkCfg(CfgNode node, Map<String, List<rlt.Predicate>> scope,
      rlt.RefinedType returnType, List<ReturnSiteOutcome> out, int depth) {
    // ── Safety guard 1: CFG nesting depth ────────────────────────────────
    if (depth > _maxCfgDepth) {
      out.add(ReturnSiteOutcome(
          label: 'cfg-depth-limit',
          outcome: Unknown('CFG nesting depth exceeds $_maxCfgDepth; '
              'cannot prove return annotation — emitting runtime check')));
      return;
    }

    // ── Safety guard 2: total return-site count ───────────────────────────
    if (out.length >= _maxReturnSites) {
      out.add(ReturnSiteOutcome(
          label: 'return-site-limit',
          outcome: Unknown('return-site count exceeds $_maxReturnSites; '
              'stopping traversal — emitting runtime check for remaining sites')));
      return;
    }

    if (node is Branch) {
      // ── Branch: fork the scope, recurse both arms ─────────────────────
      // Then-arm: guard predicate holds.
      final thenScope = {
        for (final e in scope.entries) e.key: List.of(e.value)
      };
      (thenScope[node.guard.varName] ??= []).add(node.guard.predicate);
      _walkCfg(node.thenNode, thenScope, returnType, out, depth + 1);

      // Else-arm: negation of guard holds.
      //
      // `Predicate.not` double-negation-eliminates so the scope
      // doesn't accumulate gratuitous `Not(Not(...))` wrappers.
      final elseScope = {
        for (final e in scope.entries) e.key: List.of(e.value)
      };
      (elseScope[node.guard.varName] ??= [])
          .add(rlt.Predicate.not(node.guard.predicate));
      _walkCfg(node.elseNode, elseScope, returnType, out, depth + 1);
    } else if (node is Return) {
      // ── Return: build evidence, discharge the obligation ───────────────
      final (label, evidence) = buildEvidence(node.returnValue, scope);
      final outcome = _checker.check(returnType, evidence);
      out.add(ReturnSiteOutcome(label: label, outcome: outcome));
    }
  }
}

// ---------------------------------------------------------------------------
// build_evidence — construct Evidence from a ReturnValue + scope
// ---------------------------------------------------------------------------

/// Build the label and [Evidence] for a return site.
///
/// Public for the module checker, which shares the return-site logic
/// (the reference keeps a private copy there instead; sharing one
/// implementation is strictly more faithful — the two copies cannot
/// drift).
(String, Evidence) buildEvidence(
    ReturnValue retVal, Map<String, List<rlt.Predicate>> scope) {
  switch (retVal) {
    case Literal(:final value):
      // A compile-time constant needs no scope lookup.
      return ('return $value', Concrete(value));
    case Variable(:final name):
      final label = 'return var $name';
      final preds = scope[name] ?? const [];

      if (preds.isEmpty) {
        // Nothing known about this variable → unconstrained.
        return (label, const Unconstrained());
      } else {
        // Remap every LinearCmp reference to `name` → `"__v"` so the
        // underlying Checker can reason about them.
        final remapped = [for (final p in preds) substituteVar(p, name, '__v')];
        return (label, Predicated(remapped));
      }
  }
}

// ---------------------------------------------------------------------------
// substitute_var — remap variable names in predicates
// ---------------------------------------------------------------------------

/// Substitute all occurrences of the variable named [from] with [to] in
/// [pred].
///
/// | Variant | Action |
/// |---------|--------|
/// | `Range` | Clone unchanged — no variable reference. |
/// | `Membership` | Clone unchanged — no variable reference. |
/// | `Opaque` | Clone unchanged — opaque to the solver. |
/// | `And` / `Or` | Recurse into each part. |
/// | `Not` | Recurse into the inner predicate. |
/// | `LinearCmp` | Remap every `VarId` matching `from` to `to`. |
///
/// Predicates nested deeper than 256 become [rlt.Opaque] (safe: the
/// checker answers Unknown and the caller emits a runtime check).
rlt.Predicate substituteVar(rlt.Predicate pred, String from, String to) =>
    _substituteVarDepth(pred, from, to, 0);

/// Internal depth-tracked implementation of [substituteVar].
///
/// The depth limit is applied **only inside the recursive match arms**
/// (`And`, `Or`, `Not`), not at the top of the function. Leaf variants
/// carry no recursion and are returned unchanged even past the limit.
rlt.Predicate _substituteVarDepth(
    rlt.Predicate pred, String from, String to, int depth) {
  rlt.Predicate depthExceededOpaque() => rlt.Opaque(
      display: 'predicate nesting depth exceeds $_maxPredicateDepth in '
          'substitute_var; variable substitution skipped — '
          'runtime check emitted');

  // ── Leaf variants: no recursion, no depth check needed ────────────────
  switch (pred) {
    case rlt.Range():
    case rlt.Membership():
    case rlt.Opaque():
      return pred;
    case rlt.LinearCmp(:final coefs, :final op, :final rhs):
      // Remap variable names — still a leaf (no recursion).
      return rlt.LinearCmp(coefs: [
        for (final (vid, c) in coefs)
          (vid.name == from ? rlt.VarId(to) : vid, c)
      ], op: op, rhs: rhs);
    // ── Recursive variants: check depth before recursing ──────────────────
    case rlt.And(:final parts):
      if (depth > _maxPredicateDepth) {
        return depthExceededOpaque();
      }
      return rlt.Predicate.and(
          [for (final p in parts) _substituteVarDepth(p, from, to, depth + 1)]);
    case rlt.Or(:final parts):
      if (depth > _maxPredicateDepth) {
        return depthExceededOpaque();
      }
      return rlt.Predicate.or(
          [for (final p in parts) _substituteVarDepth(p, from, to, depth + 1)]);
    case rlt.Not(:final inner):
      if (depth > _maxPredicateDepth) {
        return depthExceededOpaque();
      }
      return rlt.Predicate.not(_substituteVarDepth(inner, from, to, depth + 1));
  }
}
