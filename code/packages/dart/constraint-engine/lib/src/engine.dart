/// The top-level solver engine: models, values, results, dispatch.
///
/// Nelson-Oppen combination (v1 subset) over the SAT, LIA and BV
/// tactics, plus the three-valued evaluator the tactics share.
library;

import 'bv.dart' as bv;
import 'lia.dart' as lia;
import 'sat.dart' as sat;
import 'package:coding_adventures_constraint_core/constraint_core.dart' as core;

// ---------------------------------------------------------------------------
// Model
// ---------------------------------------------------------------------------

/// A satisfying model: a mapping from each free variable to its
/// value.
class Model {
  Model();

  final Map<String, Value> _assignments = {};

  /// Insert a variable assignment.
  void insert(String name, Value value) {
    _assignments[name] = value;
  }

  /// Retrieve the value for [name], or null if absent.
  Value? get(String name) => _assignments[name];

  /// Iterate over all assignments in the model.
  Iterable<(String, Value)> iter() =>
      _assignments.entries.map((e) => (e.key, e.value));

  /// Number of assignments in the model.
  int get length => _assignments.length;

  /// Whether the model is empty.
  bool get isEmpty => _assignments.isEmpty;

  @override
  bool operator ==(Object other) =>
      other is Model &&
      other._assignments.length == _assignments.length &&
      _assignments.entries.every((e) => other._assignments[e.key] == e.value);

  @override
  int get hashCode => Object.hashAllUnordered(
      _assignments.entries.map((e) => Object.hash(e.key, e.value)));
}

// ---------------------------------------------------------------------------
// Value
// ---------------------------------------------------------------------------

/// A concrete value that can appear in a satisfying model.
sealed class Value {
  const Value();

  /// Return the integer value, or null if this is not an Int.
  BigInt? asInt() => this is ValueInt ? (this as ValueInt).value : null;

  /// A bit-vector's value as an unsigned integer, or null if this is
  /// not a bit-vector or it is wider than 128 bits.
  BigInt? asBvU128() {
    if (this is! ValueBitVec) {
      return null;
    }
    final bits = (this as ValueBitVec).bits;
    if (bits.length > 128) {
      return null;
    }
    var sum = BigInt.zero;
    for (var i = 0; i < bits.length; i++) {
      if (bits[i]) {
        sum += BigInt.one << i;
      }
    }
    return sum;
  }

  /// Return the boolean value, or null if this is not a Bool.
  bool? asBool() => this is ValueBool ? (this as ValueBool).value : null;
}

/// Boolean assignment.
final class ValueBool extends Value {
  const ValueBool(this.value);

  final bool value;

  @override
  bool operator ==(Object other) => other is ValueBool && other.value == value;

  @override
  int get hashCode => value.hashCode;

  @override
  String toString() => '$value';
}

/// Integer assignment.
final class ValueInt extends Value {
  const ValueInt(this.value);

  final BigInt value;

  @override
  bool operator ==(Object other) => other is ValueInt && other.value == value;

  @override
  int get hashCode => value.hashCode;

  @override
  String toString() => '$value';
}

/// Rational assignment (for Real-sorted variables).
final class ValueReal extends Value {
  const ValueReal(this.num, this.den);

  final BigInt num;
  final BigInt den;

  @override
  bool operator ==(Object other) =>
      other is ValueReal && other.num == num && other.den == den;

  @override
  int get hashCode => Object.hash(num, den);

  @override
  String toString() => den == BigInt.one ? '$num' : '$num/$den';
}

/// Bit-vector assignment: `bits.length` bits, least significant
/// first.
final class ValueBitVec extends Value {
  ValueBitVec({required List<bool> bits}) : bits = List<bool>.of(bits);

  final List<bool> bits;

  @override
  bool operator ==(Object other) =>
      other is ValueBitVec && _boolsEqual(other.bits, bits);

  @override
  int get hashCode => Object.hashAll(bits);

  @override
  String toString() {
    final out = StringBuffer('#b');
    for (var i = bits.length - 1; i >= 0; i--) {
      out.write(bits[i] ? '1' : '0');
    }
    return out.toString();
  }
}

bool _boolsEqual(List<bool> a, List<bool> b) {
  if (a.length != b.length) {
    return false;
  }
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) {
      return false;
    }
  }
  return true;
}

// ---------------------------------------------------------------------------
// SolverResult
// ---------------------------------------------------------------------------

/// The outcome of a `CheckSat` query.
sealed class SolverResult {
  const SolverResult();

  /// Whether this is [Sat].
  bool isSat() => this is Sat;

  /// Whether this is [Unsat].
  bool isUnsat() => this is Unsat;

  /// Whether this is [Unknown].
  bool isUnknown() => this is Unknown;

  /// Extract the model if [Sat], otherwise null.
  Model? model() => this is Sat ? (this as Sat).value : null;
}

/// Satisfiable. The model contains a witness assignment.
final class Sat extends SolverResult {
  const Sat(this.value);

  /// The witness assignment.
  final Model value;

  @override
  Model? model() => value;

  @override
  bool operator ==(Object other) => other is Sat && other.value == value;

  @override
  int get hashCode => value.hashCode;
}

/// Unsatisfiable. No assignment can satisfy the conjunction.
final class Unsat extends SolverResult {
  const Unsat();

  @override
  bool operator ==(Object other) => other is Unsat;

  @override
  int get hashCode => 0x005a7;
}

/// The engine could not determine satisfiability.
final class Unknown extends SolverResult {
  const Unknown(this.reason);

  /// Why (unsupported theory, quantifiers, timeout signalled by
  /// caller, etc.).
  final String reason;

  @override
  bool operator ==(Object other) => other is Unknown && other.reason == reason;

  @override
  int get hashCode => reason.hashCode;
}

// ---------------------------------------------------------------------------
// Engine
// ---------------------------------------------------------------------------

/// The top-level solver engine.
class Engine {
  Engine();

  /// Declared sorts for all variables in scope.
  final core.SortEnv sortEnv = {};

  /// Currently asserted predicates (conjunction).
  final List<core.Predicate> assertions = [];

  /// Active logic; drives tactic selection.
  core.Logic? logic;

  /// Declare a variable with the given sort.
  void declareVar(String name, core.Sort sort) {
    sortEnv[name] = sort;
  }

  /// Set the active logic (for tactic selection and early rejection).
  void setLogic(core.Logic logic) {
    this.logic = logic;
  }

  /// Add a predicate to the assertion set. (`assert` is a reserved
  /// word in Dart.)
  void assertPred(core.Predicate pred) {
    assertions.add(pred);
  }

  /// Remove all assertions (but keep variable declarations).
  void resetAssertions() {
    assertions.clear();
  }

  /// Remove all assertions *and* variable declarations.
  void resetAll() {
    assertions.clear();
    sortEnv.clear();
    logic = null;
  }

  /// Snapshot — clone for `PushScope`.
  Engine snapshot() {
    final e = Engine();
    e.sortEnv.addAll(sortEnv);
    e.assertions.addAll(assertions);
    e.logic = logic;
    return e;
  }

  /// Check whether the current assertion set is satisfiable.
  ///
  /// Callers must bound the input at the trust boundary: reject
  /// `core.depthOf(p) > core.maxPredicateDepth` per assertion and cap
  /// the declared-variable count before calling. The quantifier scan
  /// runs before those gates and recurses per AST level, and LIA
  /// elimination recurses per variable — mirroring the reference
  /// (`check_sat`/`has_quantifier`/`eliminate_all` with its call
  /// budget), which documents the same caller-side bound. Inputs past
  /// the host stack exhaust it (an [Error], never a wrong verdict).
  SolverResult checkSat() {
    // Fast path: empty conjunction is trivially SAT.
    if (assertions.isEmpty) {
      return Sat(_trivialModel());
    }

    // Reject unsupported logics up-front.
    final logic = this.logic;
    if (logic != null && !_isSupportedLogic(logic)) {
      return Unknown('logic $logic is not yet supported '
          '(supported: QF_Bool, QF_LIA, QF_BV)');
    }

    // Reject unsupported sorts.
    final bad = _unsupportedSortInEnv();
    if (bad != null) {
      return Unknown(
          'sort `$bad` is not yet supported (supported: Bool, Int, BitVec up to ${bv.maxBvWidth} bits)');
    }

    // Reject quantifiers in the assertions.
    if (assertions.any(hasQuantifier)) {
      return const Unknown(
          'quantified predicates are not supported in v1 (degrade to runtime check)');
    }

    // Classify the formula by sorts present.
    final hasInt = sortEnv.values.any((s) => s is core.SortInt);
    final hasBool = sortEnv.values.any((s) => s is core.SortBool);
    // Bit-vector *syntax* counts too: `(= #b01 #b01)` mentions no
    // BitVec variable but must never reach the LIA tactic.
    final hasBv = sortEnv.values.any((s) => s is core.SortBitVec) ||
        assertions.any(mentionsBvSyntax);

    if (hasBv && hasInt) {
      return const Unknown(
          'BitVec mixed with Int is not supported (no combination of BV and LIA yet)');
    }
    if (hasBv || logic == core.Logic.QF_BV) {
      // Bit-vectors (and any Booleans alongside them) go to the BV
      // tactic, which also handles pure-Bool QF_BV problems.
      return bv.BvTactic.solve(assertions, sortEnv);
    } else if (hasInt) {
      // LIA reads anything it cannot evaluate as `false`, so anything
      // outside its fragment must be refused before it gets there.
      for (final p in assertions) {
        final why = liaFragmentViolation(p, sortEnv);
        if (why != null) {
          return Unknown('outside the LIA fragment: $why');
        }
      }
      // LIA path. Booleans are handled via substitution in the LIA
      // tactic — we ground Bool variables to {0, 1} and let Cooper
      // reduce them.
      return _solveLia(hasBool);
    } else {
      // Pure boolean.
      return _solveSat();
    }
  }

  /// Build a trivial (all-zero/false) model from the sort env.
  Model _trivialModel() {
    final m = Model();
    for (final entry in sortEnv.entries) {
      final v = _defaultValueForSort(entry.value);
      if (v != null) {
        m.insert(entry.key, v);
      }
    }
    return m;
  }

  /// The name of the first variable whose sort isn't supported
  /// (`Bool`, `Int`, and `BitVec` of width 1..=`MAX_BV_WIDTH`).
  String? _unsupportedSortInEnv() {
    for (final entry in sortEnv.entries) {
      final sort = entry.value;
      final ok = sort is core.SortBool ||
          sort is core.SortInt ||
          (sort is core.SortBitVec &&
              sort.width >= 1 &&
              sort.width <= bv.maxBvWidth);
      if (!ok) {
        return entry.key;
      }
    }
    return null;
  }

  /// Solve a formula that has at least one Int variable via the LIA
  /// tactic.
  SolverResult _solveLia(bool hasBool) {
    // Sorted, so the search order (and so any Unknown) is reproducible
    // run to run rather than following HashMap iteration.
    final intVars = [
      for (final e in sortEnv.entries)
        if (e.value is core.SortInt) e.key
    ]..sort();
    final boolVars = [
      for (final e in sortEnv.entries)
        if (e.value is core.SortBool) e.key
    ]..sort();

    final result = lia.LiaTactic.solve(assertions, intVars, boolVars);

    if (result is Sat) {
      // Verify that all assertions hold under the proposed model.
      final ok = assertions.every((p) => evalBool(p, result.value));
      if (ok) {
        return result;
      }
      // Try again with more constraints (simplistic; works for
      // the small formulae we target in v1).
      return const Unknown(
          'model candidate failed verification — mixed LIA+Bool exhausted');
    }
    return result;
  }

  /// Solve a pure-Bool formula via the SAT tactic.
  SolverResult _solveSat() {
    final boolVars = [
      for (final e in sortEnv.entries)
        if (e.value is core.SortBool) e.key
    ];
    return sat.SatTactic.solve(assertions, boolVars);
  }
}

bool _isSupportedLogic(core.Logic logic) =>
    logic == core.Logic.QF_Bool ||
    logic == core.Logic.QF_LIA ||
    logic == core.Logic.QF_BV;

Value? _defaultValueForSort(core.Sort sort) {
  if (sort is core.SortBool) {
    return const ValueBool(false);
  }
  if (sort is core.SortInt) {
    return ValueInt(BigInt.zero);
  }
  if (sort is core.SortReal) {
    return ValueReal(BigInt.zero, BigInt.one);
  }
  // Capped: a declared-but-unused `(_ BitVec 4000000000)` must not
  // allocate four billion bits for a trivial model.
  if (sort is core.SortBitVec &&
      sort.width >= 1 &&
      sort.width <= bv.maxBvWidth) {
    return ValueBitVec(bits: List<bool>.filled(sort.width, false));
  }
  return null;
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

/// The direct sub-predicates of [p].
List<core.Predicate> _children(core.Predicate p) {
  if (p is core.PBool || p is core.PVar || p is core.PInt || p is core.PReal) {
    return const [];
  }
  if (p is core.PApply) {
    return p.args;
  }
  if (p is core.PAnd) {
    return p.parts;
  }
  if (p is core.POr) {
    return p.parts;
  }
  if (p is core.PAdd) {
    return p.parts;
  }
  if (p is core.PNot) {
    return [p.inner];
  }
  if (p is core.PMul) {
    return [p.term];
  }
  if (p is core.PForall) {
    return [p.body];
  }
  if (p is core.PExists) {
    return [p.body];
  }
  if (p is core.PImplies) {
    return [p.a, p.b];
  }
  if (p is core.PIff) {
    return [p.a, p.b];
  }
  if (p is core.PEq) {
    return [p.a, p.b];
  }
  if (p is core.PNEq) {
    return [p.a, p.b];
  }
  if (p is core.PSub) {
    return [p.a, p.b];
  }
  if (p is core.PLe) {
    return [p.a, p.b];
  }
  if (p is core.PLt) {
    return [p.a, p.b];
  }
  if (p is core.PGe) {
    return [p.a, p.b];
  }
  if (p is core.PGt) {
    return [p.a, p.b];
  }
  if (p is core.PSelect) {
    return [p.arr, p.idx];
  }
  if (p is core.PIte) {
    return [p.c, p.t, p.e];
  }
  // ignore: unnecessary_cast
  final store = p as core.PStore;
  return [store.arr, store.idx, store.val];
}

/// Does [p] contain bit-vector syntax: a `#b`/`#x` literal, an
/// indexed `(_ …)` term, or a `bv…` operator? Walks with an explicit
/// stack, so it is safe on predicates of any depth.
bool mentionsBvSyntax(core.Predicate p) {
  final stack = [p];
  while (stack.isNotEmpty) {
    final q = stack.removeLast();
    if (q is core.PVar && q.name.startsWith('#')) {
      return true;
    }
    if (q is core.PApply && (q.f == '_' || q.f.startsWith('bv'))) {
      return true;
    }
    stack.addAll(_children(q));
  }
  return false;
}

/// Why [p] is outside what the LIA tactic can evaluate, if it is.
String? liaFragmentViolation(core.Predicate p, core.SortEnv env) {
  if (core.depthOf(p) > core.maxPredicateDepth) {
    return 'deeper than MAX_PREDICATE_DEPTH (${core.maxPredicateDepth})';
  }
  // Integer literals and coefficients stay far from the i128 edge, so
  // the LIA search's bound arithmetic (`lo + width`, `hi − lo`,
  // `k ± 1`) cannot overflow.
  final maxLiaLiteral = BigInt.one << 62;
  final stack = [p];
  while (stack.isNotEmpty) {
    final q = stack.removeLast();
    if (q is core.PInt || q is core.PMul) {
      final BigInt n = q is core.PInt ? q.value : (q as core.PMul).coef;
      if (n.abs() > maxLiaLiteral) {
        return 'integer $n beyond ±2^62';
      }
    }
    // Arithmetic and comparisons take integers: `infer_sort` lets
    // `(+ p q)` over Booleans through, and the search would read it
    // as 0/1 arithmetic.
    if (q is core.PAdd ||
        q is core.PSub ||
        q is core.PMul ||
        q is core.PLe ||
        q is core.PLt ||
        q is core.PGe ||
        q is core.PGt) {
      for (final c in _children(q)) {
        try {
          final s = core.inferSort(c, env);
          if (s is! core.SortInt) {
            return 'arithmetic on a $s operand';
          }
        } on core.SortError catch (e) {
          return '$e';
        }
      }
    }
    final ok = q is core.PBool ||
        q is core.PInt ||
        q is core.PVar ||
        q is core.PAnd ||
        q is core.POr ||
        q is core.PNot ||
        q is core.PImplies ||
        q is core.PIff ||
        q is core.PEq ||
        q is core.PNEq ||
        q is core.PAdd ||
        q is core.PSub ||
        q is core.PMul ||
        q is core.PLe ||
        q is core.PLt ||
        q is core.PGe ||
        q is core.PGt ||
        q is core.PIte;
    if (!ok) {
      return 'unsupported term ${debugPredicate(q)}';
    }
    stack.addAll(_children(q));
  }
  try {
    final s = core.inferSort(p, env);
    if (s is core.SortBool) {
      return null;
    }
    return 'assertion has sort $s, not Bool';
  } on core.SortError catch (e) {
    return '$e';
  }
}

/// Return `true` if [p] contains a quantifier anywhere.
bool hasQuantifier(core.Predicate p) {
  if (p is core.PForall || p is core.PExists) {
    return true;
  }
  if (p is core.PAnd || p is core.POr || p is core.PAdd) {
    final List<core.Predicate> parts;
    if (p is core.PAnd) {
      parts = p.parts;
    } else if (p is core.POr) {
      parts = p.parts;
    } else {
      // ignore: unnecessary_cast
      parts = (p as core.PAdd).parts;
    }
    return parts.any(hasQuantifier);
  }
  if (p is core.PNot) {
    return hasQuantifier(p.inner);
  }
  if (p is core.PMul) {
    return hasQuantifier(p.term);
  }
  if (p is core.PImplies ||
      p is core.PIff ||
      p is core.PEq ||
      p is core.PNEq ||
      p is core.PSub ||
      p is core.PLe ||
      p is core.PLt ||
      p is core.PGe ||
      p is core.PGt) {
    final (core.Predicate, core.Predicate) ab = _ebPair(p);
    return hasQuantifier(ab.$1) || hasQuantifier(ab.$2);
  }
  if (p is core.PIte) {
    return hasQuantifier(p.c) || hasQuantifier(p.t) || hasQuantifier(p.e);
  }
  if (p is core.PApply) {
    return p.args.any(hasQuantifier);
  }
  if (p is core.PSelect) {
    return hasQuantifier(p.arr) || hasQuantifier(p.idx);
  }
  if (p is core.PStore) {
    return hasQuantifier(p.arr) || hasQuantifier(p.idx) || hasQuantifier(p.val);
  }
  // Atoms.
  return false;
}

(core.Predicate, core.Predicate) _ebPair(core.Predicate p) {
  if (p is core.PImplies) {
    return (p.a, p.b);
  }
  if (p is core.PIff) {
    return (p.a, p.b);
  }
  if (p is core.PEq) {
    return (p.a, p.b);
  }
  if (p is core.PNEq) {
    return (p.a, p.b);
  }
  if (p is core.PSub) {
    return (p.a, p.b);
  }
  if (p is core.PLe) {
    return (p.a, p.b);
  }
  if (p is core.PLt) {
    return (p.a, p.b);
  }
  if (p is core.PGe) {
    return (p.a, p.b);
  }
  // ignore: unnecessary_cast
  final gt = p as core.PGt;
  return (gt.a, gt.b);
}

/// Evaluate a predicate to a boolean under a model.
/// Returns `false` if the predicate is undecidable (e.g. unknown
/// variable).
///
/// Public for the reference's white-box evaluator tests.
bool evalBool(core.Predicate p, Model model) {
  switch (evalIntOrBool(p, model)) {
    case EvalBool(:final value):
      return value;
    case EvalInt(:final value):
      return value != BigInt.zero;
    case EvalUnknown():
      return false;
  }
}

/// Internal evaluation result.
///
/// Public for the reference's white-box evaluator tests.
sealed class EvalResult {
  const EvalResult();
}

/// A definite Boolean.
final class EvalBool extends EvalResult {
  const EvalBool(this.value);

  final bool value;

  @override
  bool operator ==(Object other) => other is EvalBool && other.value == value;

  @override
  int get hashCode => value.hashCode;
}

/// A definite integer.
final class EvalInt extends EvalResult {
  const EvalInt(this.value);

  final BigInt value;

  @override
  bool operator ==(Object other) => other is EvalInt && other.value == value;

  @override
  int get hashCode => value.hashCode;
}

/// Cannot be evaluated (overflow, unknown variable, unsupported
/// term).
final class EvalUnknown extends EvalResult {
  const EvalUnknown();

  @override
  bool operator ==(Object other) => other is EvalUnknown;

  @override
  int get hashCode => 0xE1A1;
}

final BigInt _minI128 = -(BigInt.one << 127);
final BigInt _maxI128 = (BigInt.one << 127) - BigInt.one;

BigInt? _checkedAdd(BigInt a, BigInt b) {
  final s = a + b;
  return (s < _minI128 || s > _maxI128) ? null : s;
}

BigInt? _checkedSub(BigInt a, BigInt b) {
  final d = a - b;
  return (d < _minI128 || d > _maxI128) ? null : d;
}

BigInt? _checkedMul(BigInt a, BigInt b) {
  final m = a * b;
  return (m < _minI128 || m > _maxI128) ? null : m;
}

/// Recursively evaluate [p] under [model].
///
/// Public for the reference's white-box evaluator tests.
EvalResult evalIntOrBool(core.Predicate p, Model model) {
  if (p is core.PBool) {
    return EvalBool(p.value);
  }
  if (p is core.PInt) {
    return EvalInt(p.value);
  }
  if (p is core.PReal) {
    return const EvalUnknown();
  }
  if (p is core.PVar) {
    final v = model.get(p.name);
    if (v is ValueBool) {
      return EvalBool(v.value);
    }
    if (v is ValueInt) {
      return EvalInt(v.value);
    }
    return const EvalUnknown();
  }
  // The connectives are three-valued (Kleene logic): an operand that
  // cannot be evaluated makes the result unknown unless another
  // operand already decides it. Unknown must never quietly become
  // `false`: under a `not` it would become `true`, and either way
  // the LIA search could report a wrong UNSAT or SAT.
  if (p is core.PAnd) {
    var unknown = false;
    for (final part in p.parts) {
      final t = truth(part, model);
      if (t == false) {
        return const EvalBool(false);
      }
      if (t == null) {
        unknown = true;
      }
    }
    return unknown ? const EvalUnknown() : const EvalBool(true);
  }
  if (p is core.POr) {
    var unknown = false;
    for (final part in p.parts) {
      final t = truth(part, model);
      if (t == true) {
        return const EvalBool(true);
      }
      if (t == null) {
        unknown = true;
      }
    }
    return unknown ? const EvalUnknown() : const EvalBool(false);
  }
  if (p is core.PNot) {
    final t = truth(p.inner, model);
    return t == null ? const EvalUnknown() : EvalBool(!t);
  }
  if (p is core.PImplies) {
    final a = truth(p.a, model);
    final b = truth(p.b, model);
    if (a == false || b == true) {
      return const EvalBool(true);
    }
    if (a == true && b == false) {
      return const EvalBool(false);
    }
    return const EvalUnknown();
  }
  if (p is core.PIff) {
    final a = truth(p.a, model);
    final b = truth(p.b, model);
    if (a != null && b != null) {
      return EvalBool(a == b);
    }
    return const EvalUnknown();
  }
  if (p is core.PEq || p is core.PNEq) {
    final (core.Predicate, core.Predicate) ab;
    if (p is core.PEq) {
      ab = (p.a, p.b);
    } else {
      // ignore: unnecessary_cast
      final neq = p as core.PNEq;
      ab = (neq.a, neq.b);
    }
    final ea = evalIntOrBool(ab.$1, model);
    final eb = evalIntOrBool(ab.$2, model);
    final bool? same;
    if (ea is EvalInt && eb is EvalInt) {
      same = ea.value == eb.value;
    } else if (ea is EvalBool && eb is EvalBool) {
      same = ea.value == eb.value;
    } else if (ea is EvalInt && eb is EvalBool) {
      // The LIA search grounds Bool variables as the integers 0
      // and 1, so a Bool variable meets a Boolean as an integer.
      same = (ea.value != BigInt.zero) == eb.value;
    } else if (ea is EvalBool && eb is EvalInt) {
      same = ea.value == (eb.value != BigInt.zero);
    } else {
      same = null;
    }
    if (same == null) {
      return const EvalUnknown();
    }
    return EvalBool(p is core.PEq ? same : !same);
  }
  // Arithmetic is exact: an overflow is unknown, never a clamped
  // value (saturation once made `n + MAX > n + MAX − 1` false).
  if (p is core.PAdd) {
    var sum = BigInt.zero;
    for (final part in p.parts) {
      final e = evalIntOrBool(part, model);
      if (e is! EvalInt) {
        return const EvalUnknown();
      }
      final s = _checkedAdd(sum, e.value);
      if (s == null) {
        return const EvalUnknown();
      }
      sum = s;
    }
    return EvalInt(sum);
  }
  if (p is core.PSub) {
    final ea = evalIntOrBool(p.a, model);
    final eb = evalIntOrBool(p.b, model);
    if (ea is EvalInt && eb is EvalInt) {
      final d = _checkedSub(ea.value, eb.value);
      return d == null ? const EvalUnknown() : EvalInt(d);
    }
    return const EvalUnknown();
  }
  if (p is core.PMul) {
    final e = evalIntOrBool(p.term, model);
    if (e is EvalInt) {
      final m = _checkedMul(p.coef, e.value);
      return m == null ? const EvalUnknown() : EvalInt(m);
    }
    return const EvalUnknown();
  }
  if (p is core.PLe) {
    return _cmpEval(p.a, p.b, model, (x, y) => x <= y);
  }
  if (p is core.PLt) {
    return _cmpEval(p.a, p.b, model, (x, y) => x < y);
  }
  if (p is core.PGe) {
    return _cmpEval(p.a, p.b, model, (x, y) => x >= y);
  }
  if (p is core.PGt) {
    return _cmpEval(p.a, p.b, model, (x, y) => x > y);
  }
  if (p is core.PIte) {
    final c = truth(p.c, model);
    if (c == true) {
      return evalIntOrBool(p.t, model);
    }
    if (c == false) {
      return evalIntOrBool(p.e, model);
    }
    return const EvalUnknown();
  }
  // Unsupported in evaluation: Apply, quantifiers, arrays.
  return const EvalUnknown();
}

/// The truth value of [p], or null if it cannot be evaluated. An
/// integer in Boolean position is a grounded Bool variable: true
/// iff non-zero.
///
/// Public for the reference's white-box evaluator tests.
bool? truth(core.Predicate p, Model model) {
  switch (evalIntOrBool(p, model)) {
    case EvalBool(:final value):
      return value;
    case EvalInt(:final value):
      return value != BigInt.zero;
    case EvalUnknown():
      return null;
  }
}

EvalResult _cmpEval(core.Predicate a, core.Predicate b, Model model,
    bool Function(BigInt, BigInt) op) {
  final ea = evalIntOrBool(a, model);
  final eb = evalIntOrBool(b, model);
  if (ea is EvalInt && eb is EvalInt) {
    return EvalBool(op(ea.value, eb.value));
  }
  return const EvalUnknown();
}

// ---------------------------------------------------------------------------
// Rust-Debug rendering (for Unknown diagnostics)
// ---------------------------------------------------------------------------
//
// Several `Unknown` reasons embed a predicate or sort with Rust's
// `{:?}` formatting. The strings below reproduce that format
// exactly, verified against the reference binary.

/// Renders [p] the way Rust's derived `Debug` does.
String debugPredicate(core.Predicate p) {
  if (p is core.PBool) {
    return 'Bool(${p.value})';
  }
  if (p is core.PVar) {
    return 'Var(${_debugStr(p.name)})';
  }
  if (p is core.PInt) {
    return 'Int(${p.value})';
  }
  if (p is core.PReal) {
    return 'Real(${debugRational(p.value)})';
  }
  if (p is core.PApply) {
    return 'Apply { f: ${_debugStr(p.f)}, args: [${p.args.map(debugPredicate).join(', ')}] }';
  }
  if (p is core.PAnd) {
    return 'And([${p.parts.map(debugPredicate).join(', ')}])';
  }
  if (p is core.POr) {
    return 'Or([${p.parts.map(debugPredicate).join(', ')}])';
  }
  if (p is core.PNot) {
    return 'Not(${debugPredicate(p.inner)})';
  }
  if (p is core.PImplies) {
    return 'Implies(${debugPredicate(p.a)}, ${debugPredicate(p.b)})';
  }
  if (p is core.PIff) {
    return 'Iff(${debugPredicate(p.a)}, ${debugPredicate(p.b)})';
  }
  if (p is core.PEq) {
    return 'Eq(${debugPredicate(p.a)}, ${debugPredicate(p.b)})';
  }
  if (p is core.PNEq) {
    return 'NEq(${debugPredicate(p.a)}, ${debugPredicate(p.b)})';
  }
  if (p is core.PAdd) {
    return 'Add([${p.parts.map(debugPredicate).join(', ')}])';
  }
  if (p is core.PSub) {
    return 'Sub(${debugPredicate(p.a)}, ${debugPredicate(p.b)})';
  }
  if (p is core.PMul) {
    return 'Mul { coef: ${p.coef}, term: ${debugPredicate(p.term)} }';
  }
  if (p is core.PLe) {
    return 'Le(${debugPredicate(p.a)}, ${debugPredicate(p.b)})';
  }
  if (p is core.PLt) {
    return 'Lt(${debugPredicate(p.a)}, ${debugPredicate(p.b)})';
  }
  if (p is core.PGe) {
    return 'Ge(${debugPredicate(p.a)}, ${debugPredicate(p.b)})';
  }
  if (p is core.PGt) {
    return 'Gt(${debugPredicate(p.a)}, ${debugPredicate(p.b)})';
  }
  if (p is core.PIte) {
    return 'Ite(${debugPredicate(p.c)}, ${debugPredicate(p.t)}, ${debugPredicate(p.e)})';
  }
  if (p is core.PForall) {
    return 'Forall { var: ${_debugStr(p.variable)}, sort: ${debugSort(p.sort)}, body: ${debugPredicate(p.body)} }';
  }
  if (p is core.PExists) {
    return 'Exists { var: ${_debugStr(p.variable)}, sort: ${debugSort(p.sort)}, body: ${debugPredicate(p.body)} }';
  }
  if (p is core.PSelect) {
    return 'Select { arr: ${debugPredicate(p.arr)}, idx: ${debugPredicate(p.idx)} }';
  }
  // ignore: unnecessary_cast
  final store = p as core.PStore;
  return 'Store { arr: ${debugPredicate(store.arr)}, idx: ${debugPredicate(store.idx)}, val: ${debugPredicate(store.val)} }';
}

/// Renders [s] the way Rust's derived `Debug` does.
String debugSort(core.Sort s) {
  if (s is core.SortBool) {
    return 'Bool';
  }
  if (s is core.SortInt) {
    return 'Int';
  }
  if (s is core.SortReal) {
    return 'Real';
  }
  if (s is core.SortBitVec) {
    return 'BitVec(${s.width})';
  }
  if (s is core.SortArray) {
    return 'Array { idx: ${debugSort(s.idx)}, val: ${debugSort(s.val)} }';
  }
  // ignore: unnecessary_cast
  return 'Uninterpreted(${_debugStr((s as core.SortUninterpreted).name)})';
}

/// Renders [r] the way Rust's derived `Debug` does.
String debugRational(core.Rational r) =>
    'Rational { num: ${r.num}, den: ${r.den} }';

/// Whether Rust's `escape_debug` escapes this scalar value: every
/// control, format, separator (except the space itself), line/para
/// separator, and private-use character. Table verified against the
/// reference binary; unassigned code points (which Rust also
/// escapes) render raw — Dart has no assignment table to consult,
/// and the difference is confined to diagnostic text on hostile
/// input.
bool _escapeRune(int rune) {
  // Cc: C0/C1 controls and DEL (inclusive of \t \r \n \0, which
  // get shorthands in the caller).
  if (rune < 0x20 || (rune >= 0x7F && rune <= 0x9F)) {
    return true;
  }
  // Zl, Zp.
  if (rune == 0x2028 || rune == 0x2029) {
    return true;
  }
  // Zs except the space itself.
  if (rune == 0xA0 ||
      rune == 0x1680 ||
      (rune >= 0x2000 && rune <= 0x200A) ||
      rune == 0x202F ||
      rune == 0x205F ||
      rune == 0x3000) {
    return true;
  }
  // Cf: format characters.
  if (rune == 0xAD ||
      (rune >= 0x600 && rune <= 0x605) ||
      rune == 0x61C ||
      rune == 0x6DD ||
      rune == 0x70F ||
      (rune >= 0x890 && rune <= 0x891) ||
      rune == 0x8E2 ||
      (rune >= 0x180B && rune <= 0x180F) ||
      (rune >= 0x200B && rune <= 0x200F) ||
      (rune >= 0x202A && rune <= 0x202E) ||
      (rune >= 0x2060 && rune <= 0x206F) ||
      (rune >= 0xFE00 && rune <= 0xFE0F) ||
      rune == 0xFEFF ||
      rune == 0x110BD ||
      rune == 0x110CD ||
      (rune >= 0x13430 && rune <= 0x13438) ||
      (rune >= 0x1BCA0 && rune <= 0x1BCA3) ||
      (rune >= 0x1D173 && rune <= 0x1D17A) ||
      (rune >= 0xE0000 && rune <= 0xE0FFF)) {
    return true;
  }
  // Co: private use.
  if ((rune >= 0xE000 && rune <= 0xF8FF) ||
      (rune >= 0xF0000 && rune <= 0xFFFFD) ||
      (rune >= 0x100000 && rune <= 0x10FFFD)) {
    return true;
  }
  return false;
}

/// Renders a string the way Rust's `{:?}` does.
String _debugStr(String s) {
  final out = StringBuffer('"');
  for (final rune in s.runes) {
    if (rune == 0x09) {
      out.write(r'\t');
    } else if (rune == 0x0D) {
      out.write(r'\r');
    } else if (rune == 0x0A) {
      out.write(r'\n');
    } else if (rune == 0x5C) {
      out.write(r'\\');
    } else if (rune == 0x22) {
      out.write(r'\"');
    } else if (rune == 0x00) {
      out.write(r'\0');
    } else if (_escapeRune(rune)) {
      out.write('\\u{${rune.toRadixString(16)}}');
    } else {
      out.writeCharCode(rune);
    }
  }
  out.write('"');
  return out.toString();
}
