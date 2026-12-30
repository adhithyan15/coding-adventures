/// Module-scope refinement checker (LANG23 PR 23-F).
///
/// The Dart lane of the reference `module_checker` module.
library;

import 'package:coding_adventures_lang_refined_types/lang_refined_types.dart'
    as rlt;

import 'checker.dart';
import 'function_checker.dart';

// ---------------------------------------------------------------------------
// Safety budgets — guard against adversarially-crafted or pathological CFGs.
// ---------------------------------------------------------------------------

/// Maximum CFG branch nesting depth. Beyond this the walker emits `Unknown`.
const int _maxModuleCfgDepth = 64;

/// Maximum total return sites. Beyond this further `Return` nodes are skipped.
const int _maxModuleReturnSites = 1024;

/// Maximum total call-site outcomes. Beyond this further `Call` args are skipped.
const int _maxModuleCallSites = 4096;

// ---------------------------------------------------------------------------
// CallArg — argument at a cross-function call site
// ---------------------------------------------------------------------------

/// An argument passed to a cross-function call.
sealed class CallArg {
  const CallArg();
}

/// A compile-time integer constant.
final class LiteralArg extends CallArg {
  const LiteralArg(this.value);

  final BigInt value;
}

/// A variable from the calling function's scope.
final class VariableArg extends CallArg {
  const VariableArg(this.name);

  final String name;
}

// ---------------------------------------------------------------------------
// ModuleCfgNode — extended CFG node with a Call variant
// ---------------------------------------------------------------------------

/// A node in the module-scope CFG.
sealed class ModuleCfgNode {
  const ModuleCfgNode();
}

/// A conditional branch: forks the predicate scope into two paths.
final class ModuleBranch extends ModuleCfgNode {
  const ModuleBranch(
      {required this.guard, required this.thenNode, required this.elseNode});

  /// The guard condition.
  final BranchGuard guard;

  /// Taken when `guard.predicate` holds.
  final ModuleCfgNode thenNode;

  /// Taken when `Not(guard.predicate)` holds.
  final ModuleCfgNode elseNode;
}

/// A cross-function call: check each argument against the callee's
/// parameter annotations (if the callee is in the [ModuleScope]).
///
/// Execution continues in [next] after the call regardless of outcome.
final class ModuleCall extends ModuleCfgNode {
  ModuleCall(
      {required this.callee, required List<CallArg> args, required this.next})
      : args = List<CallArg>.of(args);

  /// Name of the callee function.
  final String callee;

  /// Arguments passed to the callee, in parameter order.
  final List<CallArg> args;

  /// The rest of the CFG path after this call.
  final ModuleCfgNode next;
}

/// Function return — same semantics as [Return].
///
/// The return value is checked against the *caller* function's declared
/// return type, not the callee's.
final class ModuleReturn extends ModuleCfgNode {
  const ModuleReturn(this.returnValue);

  final ReturnValue returnValue;
}

// ---------------------------------------------------------------------------
// ModuleScope — registry of function signatures
// ---------------------------------------------------------------------------

/// Registry of function signatures for cross-function reasoning.
///
/// Functions absent from the scope are silently skipped
/// ("per-symbol opt-out via `: any`" in the LANG23 spec).
class ModuleScope {
  /// Construct an empty scope.
  ModuleScope();

  final Map<String, FunctionSignature> _functions = {};

  /// Register a function signature.
  ///
  /// If a signature for [name] already exists, it is replaced. Returns
  /// `this` for method chaining.
  ModuleScope register(String name, FunctionSignature sig) {
    _functions[name] = sig;
    return this;
  }

  /// Look up a function signature by name.
  ///
  /// Returns null if the function has not been registered (opt-out).
  FunctionSignature? getSignature(String name) => _functions[name];

  /// The number of registered functions.
  int get length => _functions.length;

  /// Returns `true` if no functions have been registered.
  bool get isEmpty => _functions.isEmpty;

  /// Iterate all registered `(name, signature)` pairs.
  ///
  /// Used by the program checker to audit the public surface of a
  /// module. Iteration order is insertion order (the reference uses a
  /// `HashMap` with per-run-consistent but otherwise unspecified
  /// order; insertion order is a valid refinement of that contract).
  Iterable<(String, FunctionSignature)> iter() sync* {
    for (final e in _functions.entries) {
      yield (e.key, e.value);
    }
  }
}

// ---------------------------------------------------------------------------
// CallSiteOutcome — outcome for one argument at one call site
// ---------------------------------------------------------------------------

/// The outcome for a single argument at a cross-function call site.
class CallSiteOutcome {
  const CallSiteOutcome(
      {required this.callee,
      required this.paramIndex,
      required this.label,
      required this.outcome});

  /// Name of the callee function.
  final String callee;

  /// Zero-based index of the argument being checked.
  final int paramIndex;

  /// Human-readable label: `"call decode[arg 0]"`.
  final String label;

  /// The checker outcome for this argument against the callee's annotation.
  final CheckOutcome outcome;
}

// ---------------------------------------------------------------------------
// FunctionBodyCheckResult — aggregate outcome for a function body
// ---------------------------------------------------------------------------

/// Aggregate outcome of checking a function body at module scope.
///
/// ## Interpretation (mirrors the reference)
///
/// | Condition | Meaning |
/// |-----------|---------|
/// | `allProvenSafe()` | Every obligation is discharged; no runtime checks needed anywhere in this function. |
/// | `hasViolation()` | At least one definite bug (counter-example available). |
/// | `runtimeCheckCount() > 0` | Some obligations are `Unknown`; emit that many runtime checks in lenient mode. |
/// | `isVacuous()` | No obligations at all (diverging function, or no annotated calls/returns). |
///
/// The depth/call-site/return-site caps truncate the walk *without* a
/// sentinel (a sentinel would accumulate past the bounds). A truncated
/// walk is caller-observable: compare the collected site counts against
/// the expected path counts, or treat `isVacuous()` on a non-diverging
/// function as truncation. Callers must bound depth and breadth at the
/// boundary; see `trust_boundary_test.dart`.
class FunctionBodyCheckResult {
  FunctionBodyCheckResult(
      {required List<ReturnSiteOutcome> returnSites,
      required List<CallSiteOutcome> callSites})
      : returnSites = List.of(returnSites),
        callSites = List.of(callSites);

  /// Outcomes for each return site, in DFS path order (same as PR 23-D).
  final List<ReturnSiteOutcome> returnSites;

  /// Outcomes for each cross-function call argument, in traversal order.
  final List<CallSiteOutcome> callSites;

  /// Returns `true` if every return site AND every call-site argument is
  /// `ProvenSafe`.
  ///
  /// Vacuous results (no sites at all) return `false` — there is nothing
  /// proven.
  bool allProvenSafe() {
    // Vacuous: nothing proven.
    if (returnSites.isEmpty && callSites.isEmpty) {
      return false;
    }
    // Every return site safe (vacuous iter → true) and every call site safe.
    return returnSites.every((r) => r.outcome.isSafe()) &&
        callSites.every((c) => c.outcome.isSafe());
  }

  /// Returns `true` if every checked call-site argument is `ProvenSafe`.
  ///
  /// An empty `callSites` is trivially `true` (nothing to violate).
  bool allCallSitesProvenSafe() => callSites.every((c) => c.outcome.isSafe());

  /// Returns `true` if any return site or call-site argument is
  /// `ProvenUnsafe`.
  bool hasViolation() =>
      returnSites.any((r) => r.outcome.isUnsafe()) ||
      callSites.any((c) => c.outcome.isUnsafe());

  /// Returns the first counter-example found, scanning return sites then
  /// call sites in traversal order.
  CounterExample? firstCounterExample() {
    for (final r in returnSites) {
      final cx = r.outcome.counterExample();
      if (cx != null) {
        return cx;
      }
    }
    for (final c in callSites) {
      final cx = c.outcome.counterExample();
      if (cx != null) {
        return cx;
      }
    }
    return null;
  }

  /// Number of `Unknown` outcomes across both return sites and call sites.
  int runtimeCheckCount() =>
      returnSites.where((r) => r.outcome.isUnknown()).length +
      callSites.where((c) => c.outcome.isUnknown()).length;

  /// `true` if no return sites and no call sites were collected.
  bool isVacuous() => returnSites.isEmpty && callSites.isEmpty;
}

// ---------------------------------------------------------------------------
// ModuleChecker — the main entry point for module-scope checking
// ---------------------------------------------------------------------------

/// Module-scope refinement checker.
class ModuleChecker {
  /// Construct a module checker with the given scope.
  ModuleChecker(this.scope);

  final ModuleScope scope;
  final Checker _checker = Checker();

  /// Check the body of one function for both return-type obligations and
  /// cross-function call-site obligations.
  FunctionBodyCheckResult checkFunction(
      FunctionSignature sig, ModuleCfgNode cfg) {
    final result = FunctionBodyCheckResult(returnSites: [], callSites: []);

    // Seed the initial predicate scope from the caller's parameter
    // annotations.
    final initialScope = <String, List<rlt.Predicate>>{};
    for (final (name, rt) in sig.params) {
      final pred = rt.predicate;
      if (pred != null) {
        (initialScope[name] ??= []).add(pred);
      }
    }

    _walk(cfg, sig, initialScope, 0, result);
    return result;
  }

  void _walk(
      ModuleCfgNode node,
      FunctionSignature sig,
      Map<String, List<rlt.Predicate>> scope,
      int depth,
      FunctionBodyCheckResult out) {
    // ── depth guard ──────────────────────────────────────────────────────
    //
    // No sentinel is pushed here — the caller can inspect the result's
    // completeness via `isVacuous()` or by comparing against expected
    // path counts.
    if (depth > _maxModuleCfgDepth) {
      return;
    }

    if (node is ModuleBranch) {
      // ── Branch: fork the predicate scope ──────────────────────────────
      final thenScope = {
        for (final e in scope.entries) e.key: List.of(e.value)
      };
      (thenScope[node.guard.varName] ??= []).add(node.guard.predicate);
      _walk(node.thenNode, sig, thenScope, depth + 1, out);

      final elseScope = {
        for (final e in scope.entries) e.key: List.of(e.value)
      };
      (elseScope[node.guard.varName] ??= [])
          .add(rlt.Predicate.not(node.guard.predicate));
      _walk(node.elseNode, sig, elseScope, depth + 1, out);
    } else if (node is ModuleCall) {
      // ── Call: check each argument against the callee's annotations ────
      //
      // If the callee is not in the ModuleScope, the entire call is
      // skipped — this is the per-symbol opt-out.
      final calleeSig = this.scope.getSignature(node.callee);
      if (calleeSig != null) {
        for (var i = 0; i < node.args.length; i++) {
          // ── call-site count guard ────────────────────────────
          //
          // Guard fires BEFORE pushing a new entry so the list
          // size never exceeds the cap. No sentinel is pushed.
          if (out.callSites.length >= _maxModuleCallSites) {
            break;
          }

          final arg = node.args[i];
          // Callee's annotation for this parameter. Excess args
          // (arity mismatch) are treated as unrefined.
          rlt.RefinedType paramAnnotation;
          if (i < calleeSig.params.length) {
            paramAnnotation = calleeSig.params[i].$2;
          } else {
            paramAnnotation = rlt.RefinedType.unrefined(const rlt.KindInt());
          }

          final evidence = _buildArgEvidence(arg, scope);
          final outcome = _checker.check(paramAnnotation, evidence);

          out.callSites.add(CallSiteOutcome(
              callee: node.callee,
              paramIndex: i,
              label: 'call ${node.callee}[arg $i]',
              outcome: outcome));
        }
      }
      // Continue walking `next` regardless of call-site outcomes.
      _walk(node.next, sig, scope, depth + 1, out);
    } else if (node is ModuleReturn) {
      // ── Return: check the return value against the caller's return type
      //
      // Guard fires BEFORE pushing so the list size never exceeds the
      // cap. No sentinel is pushed.
      if (out.returnSites.length >= _maxModuleReturnSites) {
        return;
      }

      final evidence = _buildReturnEvidence(node.returnValue, scope);
      final outcome = _checker.check(sig.returnType, evidence);
      out.returnSites.add(ReturnSiteOutcome(
          label: _labelForReturn(node.returnValue), outcome: outcome));
    }
  }
}

/// Build [Evidence] for a call argument from the current predicate scope.
Evidence _buildArgEvidence(
    CallArg arg, Map<String, List<rlt.Predicate>> scope) {
  switch (arg) {
    case LiteralArg(:final value):
      return Concrete(value);
    case VariableArg(:final name):
      final preds = scope[name] ?? const [];
      if (preds.isEmpty) {
        // No predicates known for this variable → unconstrained.
        return const Unconstrained();
      } else {
        // Remap predicates from parameter name to "__v".
        final remapped = [for (final p in preds) substituteVar(p, name, '__v')];
        return Predicated(remapped);
      }
  }
}

/// Build [Evidence] for a return value from the current predicate scope.
///
/// Mirrors the logic in the function checker's [buildEvidence].
Evidence _buildReturnEvidence(
    ReturnValue retVal, Map<String, List<rlt.Predicate>> scope) {
  switch (retVal) {
    case Literal(:final value):
      return Concrete(value);
    case Variable(:final name):
      final preds = scope[name] ?? const [];
      if (preds.isEmpty) {
        return const Unconstrained();
      } else {
        final remapped = [for (final p in preds) substituteVar(p, name, '__v')];
        return Predicated(remapped);
      }
  }
}

/// Human-readable label for a return site.
String _labelForReturn(ReturnValue retVal) {
  switch (retVal) {
    case Literal(:final value):
      return 'return $value';
    case Variable(:final name):
      return 'return var $name';
  }
}
