/// Terms, logic variables, substitutions, and first-order unification.
/// The Dart lane of `logic-core`, over the in-lane `bignum-core` decimals.
library;

import 'package:coding_adventures_bignum_core/bignum_core.dart';
import 'package:coding_adventures_grammar_tools/grammar_tools.dart';

/// Renders [x] exactly like Rust's `{}` for `f64`: the shortest round-trip
/// digits in plain (never scientific) notation, `inf`/`-inf`/`NaN` for the
/// non-finite values. Dart's `toString` already finds the shortest digits;
/// this only moves the point and spells the specials.
String _rustFloatDisplay(double x) {
  if (x.isNaN) return 'NaN';
  if (x.isInfinite) return x.isNegative ? '-inf' : 'inf';
  var s = x.toString();
  var sign = '';
  if (s.startsWith('-')) {
    sign = '-';
    s = s.substring(1);
  }
  // Split mantissa and exponent.
  var mantissa = s;
  var exp = 0;
  final eIndex = s.indexOf('e');
  if (eIndex >= 0) {
    mantissa = s.substring(0, eIndex);
    exp = int.parse(s.substring(eIndex + 1));
  }
  final dot = mantissa.indexOf('.');
  final String digits;
  final int fracLen;
  if (dot >= 0) {
    digits = mantissa.substring(0, dot) + mantissa.substring(dot + 1);
    fracLen = mantissa.length - dot - 1;
  } else {
    digits = mantissa;
    fracLen = 0;
  }
  if (digits.codeUnits.every((c) => c == 0x30)) return '${sign}0';
  // Value = digits * 10^(exp - fracLen).
  final shift = exp - fracLen;
  if (shift >= 0) return '$sign$digits${'0' * shift}';
  final point = digits.length + shift;
  if (point > 0) {
    // Shortest form never keeps a fractional tail of zeros ("1.0" -> "1").
    var frac = digits.substring(point);
    while (frac.endsWith('0')) {
      frac = frac.substring(0, frac.length - 1);
    }
    if (frac.isEmpty) return '$sign${digits.substring(0, point)}';
    return '$sign${digits.substring(0, point)}.$frac';
  }
  return '${sign}0.${'0' * -point}$digits';
}

/// A numeric logic term: machine integers, lossy floats, and exact decimals
/// kept as three distinct variants (Prolog tradition: `1`, `1.0`, `Exact`
/// never unify with each other).
sealed class LogicNumber {
  const LogicNumber();

  /// The labeled lossy `f64` export — the only sanctioned way to obtain an
  /// `f64` from a number.
  double toDoubleLossy();
}

/// A small machine integer.
final class IntNumber extends LogicNumber {
  const IntNumber(this.value);

  final int value;

  @override
  double toDoubleLossy() => value.toDouble();

  @override
  bool operator ==(Object other) => other is IntNumber && other.value == value;

  @override
  int get hashCode => Object.hash(0x117, value);

  @override
  String toString() => '$value';
}

/// A labeled lossy `f64`.
final class FloatNumber extends LogicNumber {
  const FloatNumber(this.value);

  final double value;

  @override
  double toDoubleLossy() => value;

  @override
  bool operator ==(Object other) =>
      other is FloatNumber && other.value == value;

  @override
  int get hashCode => Object.hash(0xf10a7, value);

  @override
  String toString() => _rustFloatDisplay(value);
}

/// An unbounded exact decimal: somewhere lossless for written decimals.
final class ExactNumber extends LogicNumber {
  const ExactNumber(this.value);

  final BigDecimal value;

  @override
  double toDoubleLossy() => value.toDouble();

  @override
  bool operator ==(Object other) =>
      other is ExactNumber && other.value == value;

  @override
  int get hashCode => Object.hash(0xeac7, value);

  @override
  String toString() => value.significantDigits() <= 17
      ? _rustFloatDisplay(value.toDouble())
      : value.toString();
}

/// Process-wide fresh-variable counter (mirrors the reference atomic).
int _nextVarId = 0;

/// A bindable variable whose identity is its numeric id; the display name
/// is cosmetic and never affects semantics.
final class LogicVar {
  const LogicVar._(this.id, this.displayName);

  /// Allocates a brand-new variable with a fresh id.
  factory LogicVar.fresh([String? displayName]) =>
      LogicVar._(_nextVarId++, displayName);

  final int id;
  final String? displayName;

  @override
  bool operator ==(Object other) => other is LogicVar && other.id == id;

  @override
  int get hashCode => id.hashCode;

  @override
  String toString() => displayName ?? '_G$id';
}

/// A logic term: atom, number, string, variable, or compound.
sealed class Term {
  const Term();
}

/// A zero-arity symbolic constant such as `homer` or `[]`.
final class AtomTerm extends Term {
  const AtomTerm(this.name);

  final String name;

  @override
  bool operator ==(Object other) => other is AtomTerm && other.name == name;

  @override
  int get hashCode => Object.hash(0xa70, name);

  @override
  String toString() => name;
}

/// A numeric term (see [LogicNumber]).
final class NumTerm extends Term {
  const NumTerm(this.number);

  final LogicNumber number;

  @override
  bool operator ==(Object other) => other is NumTerm && other.number == number;

  @override
  int get hashCode => Object.hash(0xbe9, number);

  @override
  String toString() => number.toString();
}

/// A string term, distinct from an atom (quoted literals carry case).
final class StrTerm extends Term {
  const StrTerm(this.value);

  final String value;

  @override
  bool operator ==(Object other) => other is StrTerm && other.value == value;

  @override
  int get hashCode => Object.hash(0x57, value);

  @override
  String toString() => '"${escapeDebug(value)}"';
}

/// A logic variable occurrence.
final class VarTerm extends Term {
  const VarTerm(this.variable);

  final LogicVar variable;

  @override
  bool operator ==(Object other) =>
      other is VarTerm && other.variable == variable;

  @override
  int get hashCode => Object.hash(0x5a, variable);

  @override
  String toString() => variable.toString();
}

/// A functor applied to argument terms, e.g. `father(homer, bart)`.
final class CompoundTerm extends Term {
  const CompoundTerm(this.functor, this.args);

  final String functor;
  final List<Term> args;

  @override
  bool operator ==(Object other) =>
      other is CompoundTerm &&
      other.functor == functor &&
      _argsEqual(other.args, args);

  @override
  int get hashCode => Object.hash(0xc09d, functor, Object.hashAll(args));

  @override
  String toString() {
    final buf = StringBuffer(functor)..write('(');
    for (var i = 0; i < args.length; i++) {
      if (i > 0) buf.write(', ');
      buf.write(args[i]);
    }
    buf.write(')');
    return buf.toString();
  }
}

bool _argsEqual(List<Term> a, List<Term> b) {
  if (a.length != b.length) return false;
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) return false;
  }
  return true;
}

/// Builds an atom from [name].
Term atom(String name) => AtomTerm(name);

/// Builds an integer numeric term. (Named `intTerm`: `int` is taken.)
Term intTerm(int value) => NumTerm(IntNumber(value));

/// Builds a floating-point numeric term.
Term float(double value) => NumTerm(FloatNumber(value));

/// Builds an exact-decimal numeric term.
Term exact(BigDecimal value) => NumTerm(ExactNumber(value));

/// Builds a string term (distinct from an atom).
Term string(String value) => StrTerm(value);

/// Allocates a fresh logic variable wrapped in nothing (identity is the
/// id; the name is cosmetic). Named `freshVar`: `var` is reserved.
LogicVar freshVar(String displayName) => LogicVar.fresh(displayName);

/// Builds a compound term `functor(args...)`.
Term compound(String functor, List<Term> args) =>
    CompoundTerm(functor, List<Term>.of(args));

/// Builds a list term using the canonical Prolog `'.'/2` cons-cell encoding:
/// `logicList([a, b])` is `.(a, .(b, []))`.
Term logicList(List<Term> items) {
  var result = atom('[]');
  for (var i = items.length - 1; i >= 0; i--) {
    result = compound('.', [items[i], result]);
  }
  return result;
}

/// A substitution — a partial map from variable id to bound term. Extensions
/// return new values rather than mutating, so backtracking drops references
/// instead of undoing writes.
final class Substitution {
  Substitution._(this._bindings);

  final Map<int, Term> _bindings;

  /// The empty substitution.
  factory Substitution.empty() => Substitution._(<int, Term>{});

  /// Whether there are no bindings.
  bool get isEmpty => _bindings.isEmpty;

  /// The number of bindings.
  int get length => _bindings.length;

  /// Returns a copy (the reference clones substitutions on success paths).
  Substitution clone() => Substitution._(Map<int, Term>.of(_bindings));

  /// Extends with a new binding, returning a new substitution; this one is
  /// left unchanged.
  Substitution extend(int varId, Term term) {
    final next = Map<int, Term>.of(_bindings);
    next[varId] = term;
    return Substitution._(next);
  }

  /// Chases variable bindings to a non-variable term or an unbound variable.
  /// Does not rewrite the substitution itself.
  Term walk(Term term) {
    var current = term;
    while (current is VarTerm) {
      final bound = _bindings[current.variable.id];
      if (bound == null) break;
      current = bound;
    }
    return current;
  }

  /// Convenience: walks a variable.
  Term walkVar(LogicVar v) => walk(VarTerm(v));

  /// Whether [varId] occurs anywhere inside [term], after walking through
  /// bindings. Powers the occurs-check.
  bool _occurs(int varId, Term term) {
    final walked = walk(term);
    if (walked is VarTerm) return walked.variable.id == varId;
    if (walked is CompoundTerm) {
      return walked.args.any((a) => _occurs(varId, a));
    }
    return false;
  }

  @override
  bool operator ==(Object other) =>
      other is Substitution &&
      other._bindings.length == _bindings.length &&
      _bindings.entries.every((e) => other._bindings[e.key] == e.value);

  @override
  int get hashCode => Object.hashAllUnordered(
      _bindings.entries.map((e) => Object.hash(e.key, e.value)));

  @override
  String toString() => 'Substitution($_bindings)';
}

/// First-order unification with the occurs-check: returns the extended
/// substitution that makes [a] and [b] syntactically equal, or `null`.
/// Numbers never cross variants (`1` vs `1.0` fails, as in Prolog `=/2`).
Substitution? unify(Term a, Term b, Substitution subst) {
  final wa = subst.walk(a);
  final wb = subst.walk(b);

  // Same variable both sides — already equal.
  if (wa is VarTerm && wb is VarTerm && wa.variable.id == wb.variable.id) {
    return subst.clone();
  }
  // Variable on the left — bind it (after the occurs-check).
  if (wa is VarTerm) {
    if (subst._occurs(wa.variable.id, wb)) return null;
    return subst.extend(wa.variable.id, wb);
  }
  // Variable on the right — symmetric.
  if (wb is VarTerm) {
    if (subst._occurs(wb.variable.id, wa)) return null;
    return subst.extend(wb.variable.id, wa);
  }
  // Ground equalities.
  if (wa is AtomTerm && wb is AtomTerm && wa.name == wb.name) {
    return subst.clone();
  }
  if (wa is NumTerm && wb is NumTerm && wa.number == wb.number) {
    return subst.clone();
  }
  if (wa is StrTerm && wb is StrTerm && wa.value == wb.value) {
    return subst.clone();
  }
  // Compounds: same functor and arity, recurse left to right.
  if (wa is CompoundTerm && wb is CompoundTerm) {
    if (wa.functor == wb.functor && wa.args.length == wb.args.length) {
      var s = subst.clone();
      for (var i = 0; i < wa.args.length; i++) {
        final next = unify(wa.args[i], wb.args[i], s);
        if (next == null) return null;
        s = next;
      }
      return s;
    }
  }
  return null;
}
