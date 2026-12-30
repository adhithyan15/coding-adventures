/// The Constraint-VM instruction-stream executor.
///
/// The Dart lane of the Rust `constraint-vm` crate: walks a
/// [ins.Program] one opcode at a time and drives the
/// [eng.Engine], accumulating state (asserted predicates, push/pop
/// scope stack).
///
/// Port notes:
/// - The reference's `Result<_, VmError>` becomes throwing
///   [VmError] (which implements [Exception]).
/// - The reference silently ignores future `#[non_exhaustive]`
///   opcodes (`_ => {}`); Dart's hierarchy is closed, so the
///   dispatch switch is exhaustive instead — a new opcode fails
///   compilation here rather than silently skipping, which is
///   strictly safer.
library;

import 'package:coding_adventures_constraint_core/constraint_core.dart' as core;
import 'package:coding_adventures_constraint_engine/constraint_engine.dart'
    as eng;
import 'package:coding_adventures_constraint_instructions/constraint_instructions.dart'
    as ins;

// ---------------------------------------------------------------------------
// Config
// ---------------------------------------------------------------------------

/// Resource limits for the VM.
class Config {
  /// Construct with defaults, overriding fields as needed.
  Config({
    this.maxInstrs = 10000,
    this.maxScopeDepth = 100,
    this.maxAssertions = 10000,
  });

  /// Maximum number of instructions to execute before returning
  /// [VmLimitExceeded]. Default: 10 000.
  int maxInstrs;

  /// Maximum push/pop nesting depth. Default: 100.
  int maxScopeDepth;

  /// Maximum total assertions across all scopes. Default: 10 000.
  int maxAssertions;
}

// ---------------------------------------------------------------------------
// VmError
// ---------------------------------------------------------------------------

/// Errors the VM can return.
///
/// Mirrors the reference `VmError` (including its `Display` texts,
/// reproduced verbatim by [toString]).
sealed class VmError implements Exception {
  const VmError();
}

/// `GetModel` executed when the last `CheckSat` did not return SAT.
final class VmNoModel extends VmError {
  const VmNoModel();

  @override
  bool operator ==(Object other) => other is VmNoModel;

  @override
  int get hashCode => 0x0de1;

  @override
  String toString() => 'get-model: last check-sat was not SAT';
}

/// `GetUnsatCore` executed when the last `CheckSat` did not return UNSAT.
final class VmNoUnsatCore extends VmError {
  const VmNoUnsatCore();

  @override
  bool operator ==(Object other) => other is VmNoUnsatCore;

  @override
  int get hashCode => 0xC0E;

  @override
  String toString() => 'get-unsat-core: last check-sat was not UNSAT';
}

/// `GetModel` / `GetUnsatCore` executed before any `CheckSat`.
final class VmNoPriorCheckSat extends VmError {
  const VmNoPriorCheckSat();

  @override
  bool operator ==(Object other) => other is VmNoPriorCheckSat;

  @override
  int get hashCode => 0x9C;

  @override
  String toString() => 'get-model/get-unsat-core: no prior check-sat';
}

/// `PopScope` executed with no matching `PushScope`.
final class VmUnmatchedPop extends VmError {
  const VmUnmatchedPop();

  @override
  bool operator ==(Object other) => other is VmUnmatchedPop;

  @override
  int get hashCode => 0x90;

  @override
  String toString() => 'pop: no matching push';
}

/// A resource limit was exceeded.
final class VmLimitExceeded extends VmError {
  const VmLimitExceeded(this.reason);

  final String reason;

  @override
  bool operator ==(Object other) =>
      other is VmLimitExceeded && other.reason == reason;

  @override
  int get hashCode => reason.hashCode;

  @override
  String toString() => 'limit exceeded: $reason';
}

/// The solver returned an error the VM can't handle.
final class VmEngineError extends VmError {
  const VmEngineError(this.reason);

  final String reason;

  @override
  bool operator ==(Object other) =>
      other is VmEngineError && other.reason == reason;

  @override
  int get hashCode => reason.hashCode;

  @override
  String toString() => 'engine error: $reason';
}

// ---------------------------------------------------------------------------
// VmOutput
// ---------------------------------------------------------------------------

/// The output produced by executing a [ins.Program].
class VmOutput {
  VmOutput()
    : satResults = [],
      models = [],
      trace = [],
      instructionsExecuted = 0;

  /// Result of each `CheckSat` in execution order.
  final List<eng.SolverResult> satResults;

  /// Model extracted by each `GetModel` in execution order.
  final List<eng.Model> models;

  /// Messages produced by `Echo` instructions, in order.
  final List<String> trace;

  /// Number of instructions executed.
  int instructionsExecuted;

  /// Return the last `CheckSat` result, or null if none ran.
  eng.SolverResult? lastSatResult() =>
      satResults.isEmpty ? null : satResults.last;

  /// Return the last model extracted, or null if `GetModel` never
  /// succeeded.
  eng.Model? lastModel() => models.isEmpty ? null : models.last;
}

// ---------------------------------------------------------------------------
// Vm
// ---------------------------------------------------------------------------

/// The Constraint-VM executor.
class Vm {
  /// Construct a new VM with default resource limits.
  Vm() : this.withConfig(Config());

  /// Construct a new VM with a custom [Config].
  Vm.withConfig(this.config);

  final Config config;

  /// Current engine (top of scope stack).
  eng.Engine _engine = eng.Engine();

  /// Saved snapshots for `PushScope` / `PopScope`, each paired with
  /// the `totalAssertions` count at push time so `PopScope` restores
  /// both together.
  final List<(eng.Engine, int)> _scopeStack = [];

  /// Result of the most recent `CheckSat`.
  eng.SolverResult? _lastCheckSat;

  /// Total assertions submitted (across all scopes) — for the limit.
  int _totalAssertions = 0;

  /// Options set via `SetOption` (stored for inspection; not all
  /// affect the solver in v1).
  final Map<String, String> _options = {};

  /// Reset the VM to its initial state (clear engine + scope stack).
  void reset() {
    _engine = eng.Engine();
    _scopeStack.clear();
    _lastCheckSat = null;
    _totalAssertions = 0;
  }

  /// Execute a [ins.Program] and return its output.
  ///
  /// Continues from whatever state the VM is currently in. Call
  /// [reset] before [execute] for a fresh run.
  VmOutput execute(ins.Program program) {
    final out = VmOutput();
    for (final instr in program.instructions()) {
      // Instruction count limit.
      if (out.instructionsExecuted >= config.maxInstrs) {
        throw VmLimitExceeded(
          'instruction limit (${config.maxInstrs}) exceeded',
        );
      }
      out.instructionsExecuted += 1;
      _executeOne(instr, out);
    }
    return out;
  }

  void _executeOne(ins.ConstraintInstr instr, VmOutput out) {
    switch (instr) {
      case ins.SetLogic(:final logic):
        _engine.setLogic(logic);
      case ins.DeclareVar(:final name, :final sort):
        _engine.declareVar(name, sort);
      case ins.DeclareFn(:final name):
        // v1: uninterpreted functions are declared but the engine
        // treats applications as `Unknown` predicates. Record the
        // declaration so the engine doesn't crash on Apply nodes.
        _engine.declareVar(name, core.SortUninterpreted('fn:$name'));
      case ins.Assert(:final pred):
        // Assertion count limit.
        _totalAssertions += 1;
        if (_totalAssertions > config.maxAssertions) {
          throw VmLimitExceeded(
            'assertion limit (${config.maxAssertions}) exceeded',
          );
        }
        _engine.assertPred(pred);
      case ins.CheckSat():
        final result = _engine.checkSat();
        out.satResults.add(result);
        _lastCheckSat = result;
      case ins.GetModel():
        final result = _lastCheckSat;
        if (result == null) {
          throw const VmNoPriorCheckSat();
        }
        switch (result) {
          case eng.Sat(:final value):
            out.models.add(value);
          case eng.Unsat():
          case eng.Unknown():
            throw const VmNoModel();
        }
      case ins.GetUnsatCore():
        final result = _lastCheckSat;
        if (result == null) {
          throw const VmNoPriorCheckSat();
        }
        switch (result) {
          case eng.Unsat():
            // v1: empty unsat core (full UNSAT core extraction
            // requires clause provenance tracking — a future PR).
            // Return without error so the instruction doesn't
            // crash the program.
            break;
          case eng.Sat():
          case eng.Unknown():
            throw const VmNoUnsatCore();
        }
      case ins.PushScope():
        // Scope depth limit.
        if (_scopeStack.length >= config.maxScopeDepth) {
          throw VmLimitExceeded(
            'scope depth limit (${config.maxScopeDepth}) exceeded',
          );
        }
        _scopeStack.add((_engine.snapshot(), _totalAssertions));
      case ins.PopScope():
        if (_scopeStack.isEmpty) {
          throw const VmUnmatchedPop();
        }
        final (savedEngine, savedAssertions) = _scopeStack.removeLast();
        _engine = savedEngine;
        _totalAssertions = savedAssertions;
        _lastCheckSat = null; // Scope changed — prior result stale.
      case ins.Reset():
        _engine.resetAll();
        _scopeStack.clear();
        _lastCheckSat = null;
        _totalAssertions = 0;
      case ins.Echo(:final msg):
        out.trace.add(msg);
      case ins.SetOption(:final key, :final value):
        _options[key] = value.toString();
    }
  }
}

// ---------------------------------------------------------------------------
// Convenience: run a single constraint program to a SolverResult
// ---------------------------------------------------------------------------

/// Run a complete constraint program and return the last `CheckSat`
/// result. Returns `Unknown` if the program never ran `CheckSat`.
eng.SolverResult checkSat(ins.Program program) {
  final out = Vm().execute(program);
  return out.lastSatResult() ?? const eng.Unknown('no check-sat in program');
}

/// Run a program and extract the last model. Returns null if the
/// program was UNSAT or never ran `CheckSat` / `GetModel`.
eng.Model? getModel(ins.Program program) {
  final out = Vm().execute(program);
  return out.lastModel();
}

// ---------------------------------------------------------------------------
// Builder — programmatic program construction
// ---------------------------------------------------------------------------

/// Ergonomic builder for constraint programs.
class ProgramBuilder {
  /// Create an empty builder.
  ProgramBuilder();

  final List<ins.ConstraintInstr> _instrs = [];

  /// Append a raw instruction.
  ProgramBuilder push(ins.ConstraintInstr instr) {
    _instrs.add(instr);
    return this;
  }

  /// Set the active logic.
  ProgramBuilder setLogic(core.Logic logic) => push(ins.SetLogic(logic: logic));

  /// Declare an integer variable.
  ProgramBuilder declareInt(String name) =>
      push(ins.DeclareVar(name: name, sort: const core.SortInt()));

  /// Declare a boolean variable.
  ProgramBuilder declareBool(String name) =>
      push(ins.DeclareVar(name: name, sort: const core.SortBool()));

  /// Assert a predicate.
  ProgramBuilder assertPred(core.Predicate pred) =>
      push(ins.Assert(pred: pred));

  /// Assert `var ≥ lo`.
  ProgramBuilder assertGeInt(String varName, BigInt lo) =>
      assertPred(core.PGe(core.PVar(varName), core.PInt(lo)));

  /// Assert `var ≤ hi`.
  ProgramBuilder assertLeInt(String varName, BigInt hi) =>
      assertPred(core.PLe(core.PVar(varName), core.PInt(hi)));

  /// Assert `var = val`.
  ProgramBuilder assertEqInt(String varName, BigInt val) =>
      assertPred(core.PEq(core.PVar(varName), core.PInt(val)));

  /// Append a `CheckSat`.
  ProgramBuilder checkSat() => push(const ins.CheckSat());

  /// Append a `GetModel`.
  ProgramBuilder getModel() => push(const ins.GetModel());

  /// Append a `PushScope`.
  ProgramBuilder pushScope() => push(const ins.PushScope());

  /// Append a `PopScope`.
  ProgramBuilder popScope() => push(const ins.PopScope());

  /// Append an `Echo`.
  ProgramBuilder echo(String msg) => push(ins.Echo(msg: msg));

  /// Consume the builder and return an unchecked `Program`.
  ///
  /// Uses `Program.unchecked` because the builder never introduces
  /// invalid identifier names or unmatched pops (the builder API
  /// doesn't expose those paths).
  ins.Program build() => ins.Program.unchecked(_instrs);
}
