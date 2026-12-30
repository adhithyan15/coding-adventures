/// Predicate — the LANG23 predicate vocabulary.
///
/// The Dart lane of the reference `predicate` module.
///
/// A LANG23 [Predicate] is the *what-values-are-valid* part of a refined
/// type. Integer bounds use [BigInt] (the reference's `i128`); like the
/// sibling `constraint-core` lane's `PInt`, values are not range-checked
/// on construction.
library;

import 'package:coding_adventures_constraint_core/constraint_core.dart' as core;

// ---------------------------------------------------------------------------
// VarId — a named variable reference for LinearCmp
// ---------------------------------------------------------------------------

/// A variable identifier used in [LinearCmp] constraints.
class VarId implements Comparable<VarId> {
  /// Construct a `VarId`.
  const VarId(this.name);

  /// The inner name (also serves as the reference's `name()` accessor).
  final String name;

  @override
  int compareTo(VarId other) => name.compareTo(other.name);

  @override
  bool operator ==(Object other) => other is VarId && other.name == name;

  @override
  int get hashCode => name.hashCode;

  @override
  String toString() => name;
}

// ---------------------------------------------------------------------------
// CmpOp — comparison operator for LinearCmp
// ---------------------------------------------------------------------------

/// Comparison operator for [LinearCmp].
enum CmpOp {
  /// `<`
  Lt,

  /// `≤`
  Le,

  /// `=`
  Eq,

  /// `≥`
  Ge,

  /// `>`
  Gt;

  @override
  String toString() {
    switch (this) {
      case CmpOp.Lt:
        return '<';
      case CmpOp.Le:
        return '≤';
      case CmpOp.Eq:
        return '=';
      case CmpOp.Ge:
        return '≥';
      case CmpOp.Gt:
        return '>';
    }
  }
}

// ---------------------------------------------------------------------------
// Predicate
// ---------------------------------------------------------------------------

/// A LANG23 refinement predicate.
///
/// Prefer the smart constructors ([Predicate.and], [Predicate.or],
/// [Predicate.not]) over constructing [And], [Or], [Not] directly.
sealed class Predicate implements Comparable<Predicate> {
  const Predicate();

  /// Build a conjunction, simplifying on construction.
  static Predicate and(List<Predicate> parts) {
    final out = <Predicate>[];
    for (final p in parts) {
      if (p is Range && p.lo == null && p.hi == null) {
        // Skip tautological ranges (always true).
        continue;
      } else if (p is And) {
        // Flatten nested And.
        out.addAll(p.parts);
      } else {
        out.add(p);
      }
    }
    if (out.isEmpty) {
      return const Range(lo: null, hi: null, inclusiveHi: true);
    } else if (out.length == 1) {
      return out[0];
    } else {
      return And(out);
    }
  }

  /// Build a disjunction, simplifying on construction.
  static Predicate or(List<Predicate> parts) {
    final out = <Predicate>[];
    for (final p in parts) {
      if (p is Membership && p.values.isEmpty) {
        // Skip empty membership (always false).
        continue;
      } else if (p is Or) {
        // Flatten nested Or.
        out.addAll(p.parts);
      } else {
        out.add(p);
      }
    }
    if (out.isEmpty) {
      return Membership(values: []);
    } else if (out.length == 1) {
      return out[0];
    } else {
      return Or(out);
    }
  }

  /// Build a negation, simplifying double-negation.
  static Predicate not(Predicate p) {
    if (p is Not) {
      return p.inner;
    }
    return Not(p);
  }

  /// Apply local algebraic simplifications. Idempotent.
  Predicate simplify() {
    final self = this;
    if (self is And) {
      final simplified = [for (final p in self.parts) p.simplify()];
      final deduped = _dedupPredicates(simplified);
      // Try range intersection: if all parts are `Range`, collapse.
      final merged = _mergeRanges(deduped);
      if (merged != null) {
        return merged;
      }
      return Predicate.and(deduped);
    } else if (self is Or) {
      final simplified = [for (final p in self.parts) p.simplify()];
      return Predicate.or(_dedupPredicates(simplified));
    } else if (self is Not) {
      return Predicate.not(self.inner.simplify());
    } else {
      return self;
    }
  }

  /// Produce a canonical form where `And` / `Or` operands are sorted
  /// and deduplicated. Used for the [hashCode] implementation.
  Predicate canonicalise() {
    final self = this;
    if (self is And) {
      final parts = [for (final p in self.parts) p.canonicalise()];
      parts.sort();
      return Predicate.and(_dedupAdjacent(parts));
    } else if (self is Or) {
      final parts = [for (final p in self.parts) p.canonicalise()];
      parts.sort();
      return Predicate.or(_dedupAdjacent(parts));
    } else if (self is Membership) {
      final values = List<BigInt>.of(self.values)..sort();
      return Membership(values: _dedupAdjacent(values));
    } else if (self is Not) {
      return Predicate.not(self.inner.canonicalise());
    } else {
      return self;
    }
  }

  /// Internal helper for hashing the canonical form.
  int get _hashRaw {
    // Discriminant first so different variants hash differently.
    switch (this) {
      case Range(:final lo, :final hi, :final inclusiveHi):
        return Object.hash(0, lo, hi, inclusiveHi);
      case Membership(:final values):
        return Object.hash(1, Object.hashAll(values));
      case And(:final parts):
        return Object.hash(
            2, Object.hashAll([for (final p in parts) p._hashRaw]));
      case Or(:final parts):
        return Object.hash(
            3, Object.hashAll([for (final p in parts) p._hashRaw]));
      case Not(:final inner):
        // Tag 4: the reference hashes the discriminant for every
        // variant including Not; omitting it would collide Not(x)
        // with x systematically.
        return Object.hash(4, inner._hashRaw);
      case LinearCmp(:final coefs, :final op, :final rhs):
        return Object.hash(
            5,
            Object.hashAll([for (final (v, c) in coefs) Object.hash(v, c)]),
            op,
            rhs);
      case Opaque(:final display):
        return Object.hash(6, display);
    }
  }

  @override
  int get hashCode => canonicalise()._hashRaw;

  @override
  int compareTo(Predicate other) {
    // Compare by variant first for a stable total order.
    final tagOrd = _variantTag(this).compareTo(_variantTag(other));
    if (tagOrd != 0) {
      return tagOrd;
    }
    final a = this;
    final b = other;
    if (a is Range && b is Range) {
      return _compareOpt(a.lo, b.lo) ??
          _compareOpt(a.hi, b.hi) ??
          _compareBool(a.inclusiveHi, b.inclusiveHi);
    } else if (a is Membership && b is Membership) {
      return _compareLists(a.values, b.values);
    } else if (a is And && b is And) {
      return _compareLists(a.parts, b.parts);
    } else if (a is Or && b is Or) {
      return _compareLists(a.parts, b.parts);
    } else if (a is Not && b is Not) {
      return a.inner.compareTo(b.inner);
    } else if (a is LinearCmp && b is LinearCmp) {
      final cc = _compareCoefs(a.coefs, b.coefs);
      if (cc != null) {
        return cc;
      }
      final oc = a.op.index.compareTo(b.op.index);
      if (oc != 0) {
        return oc;
      }
      return a.rhs.compareTo(b.rhs);
    } else if (a is Opaque && b is Opaque) {
      return a.display.compareTo(b.display);
    }
    // Unreachable: the variant-tag check above guarantees same
    // variant (the reference carries the same dead arm for its
    // exhaustiveness checker).
    // coverage:ignore-start
    else {
      return 0;
    }
    // coverage:ignore-end
  }

  /// Lower this predicate to a [core.Predicate] for the solver.
  ///
  /// The target variable is identified by [varName]. Returns null for
  /// [Opaque] predicates — the caller must produce `Unknown` in that
  /// case and emit a runtime check.
  core.Predicate? toConstraintPredicate(String varName) {
    switch (this) {
      case Range(:final lo, :final hi, :final inclusiveHi):
        final x = core.PVar(varName);
        final parts = <core.Predicate>[];
        if (lo != null) {
          // x ≥ lo
          parts.add(core.PGe(x, core.PInt(lo)));
        }
        if (hi != null) {
          if (inclusiveHi) {
            // x ≤ hi
            parts.add(core.PLe(x, core.PInt(hi)));
          } else {
            // x < hi
            parts.add(core.PLt(x, core.PInt(hi)));
          }
        }
        if (parts.isEmpty) {
          // No bounds → tautology → Bool(true)
          return const core.PBool(true);
        } else if (parts.length == 1) {
          return parts[0];
        } else {
          return core.PAnd(parts);
        }
      case Membership(:final values):
        if (values.isEmpty) {
          return const core.PBool(false);
        }
        final x = core.PVar(varName);
        final equalities = [for (final v in values) core.PEq(x, core.PInt(v))];
        if (equalities.length == 1) {
          return equalities[0];
        }
        return core.POr(equalities);
      case And(:final parts):
        final lowered = <core.Predicate>[];
        for (final p in parts) {
          final l = p.toConstraintPredicate(varName);
          if (l == null) {
            return null;
          }
          lowered.add(l);
        }
        return core.PAnd(lowered);
      case Or(:final parts):
        final lowered = <core.Predicate>[];
        for (final p in parts) {
          final l = p.toConstraintPredicate(varName);
          if (l == null) {
            return null;
          }
          lowered.add(l);
        }
        return core.POr(lowered);
      case Not(:final inner):
        final lowered = inner.toConstraintPredicate(varName);
        if (lowered == null) {
          return null;
        }
        return core.PNot(lowered);
      case LinearCmp(:final coefs, :final op, :final rhs):
        // Build Σ aᵢ·xᵢ.
        final terms = <core.Predicate>[];
        for (final (vid, coef) in coefs) {
          if (coef == BigInt.one) {
            terms.add(core.PVar(vid.name));
          } else {
            terms.add(core.PMul(coef: coef, term: core.PVar(vid.name)));
          }
        }
        final core.Predicate lhs =
            terms.length == 1 ? terms[0] : core.PAdd(terms);
        final rhsPred = core.PInt(rhs);
        switch (op) {
          case CmpOp.Lt:
            return core.PLt(lhs, rhsPred);
          case CmpOp.Le:
            return core.PLe(lhs, rhsPred);
          case CmpOp.Eq:
            return core.PEq(lhs, rhsPred);
          case CmpOp.Ge:
            return core.PGe(lhs, rhsPred);
          case CmpOp.Gt:
            return core.PGt(lhs, rhsPred);
        }
      case Opaque():
        return null;
    }
  }

  @override
  String toString() {
    switch (this) {
      case Range(:final lo, :final hi, :final inclusiveHi):
        final out = StringBuffer('x ∈ ');
        if (lo != null) {
          out.write('[$lo');
        } else {
          out.write('(−∞');
        }
        out.write(', ');
        if (hi != null) {
          if (inclusiveHi) {
            out.write('$hi]');
          } else {
            out.write('$hi)');
          }
        } else {
          out.write('+∞)');
        }
        return out.toString();
      case Membership(:final values):
        return 'x ∈ {${values.join(', ')}}';
      case And(:final parts):
        return '(${parts.join(' ∧ ')})';
      case Or(:final parts):
        return '(${parts.join(' ∨ ')})';
      case Not(:final inner):
        return '¬($inner)';
      case LinearCmp(:final coefs, :final op, :final rhs):
        final terms = <String>[];
        for (final (vid, coef) in coefs) {
          if (coef == BigInt.one) {
            terms.add('$vid');
          } else {
            terms.add('$coef·$vid');
          }
        }
        return '${terms.join(' + ')} $op $rhs';
      case Opaque(:final display):
        return '<opaque: $display>';
    }
  }
}

/// `lo ≤ x` and/or `x ≤ hi` (or `x < hi` when [inclusiveHi] is false).
final class Range extends Predicate {
  const Range({this.lo, this.hi, required this.inclusiveHi});

  /// Inclusive lower bound. Null = unbounded.
  final BigInt? lo;

  /// Upper bound. Null = unbounded.
  final BigInt? hi;

  /// If true, `hi` is inclusive (`x ≤ hi`, as in Python's `range(0, 128)`
  /// when false: `x < hi`).
  final bool inclusiveHi;

  @override
  bool operator ==(Object other) =>
      other is Range &&
      other.lo == lo &&
      other.hi == hi &&
      other.inclusiveHi == inclusiveHi;
}

/// `x ∈ {v₁, v₂, …, vₙ}`.
final class Membership extends Predicate {
  Membership({required List<BigInt> values}) : values = List<BigInt>.of(values);

  /// The set of valid values.
  final List<BigInt> values;

  @override
  bool operator ==(Object other) =>
      other is Membership && _bigIntsEqual(other.values, values);
}

/// Conjunction of inner predicates.
final class And extends Predicate {
  And(List<Predicate> parts) : parts = List<Predicate>.of(parts);

  final List<Predicate> parts;

  @override
  bool operator ==(Object other) =>
      other is And && _predsEqual(other.parts, parts);
}

/// Disjunction of inner predicates.
final class Or extends Predicate {
  Or(List<Predicate> parts) : parts = List<Predicate>.of(parts);

  final List<Predicate> parts;

  @override
  bool operator ==(Object other) =>
      other is Or && _predsEqual(other.parts, parts);
}

/// Negation.
final class Not extends Predicate {
  const Not(this.inner);

  final Predicate inner;

  @override
  bool operator ==(Object other) => other is Not && other.inner == inner;
}

/// `Σ aᵢ·xᵢ ⊙ c` — a linear arithmetic constraint over named variables.
final class LinearCmp extends Predicate {
  LinearCmp(
      {required List<(VarId, BigInt)> coefs,
      required this.op,
      required this.rhs})
      : coefs = List<(VarId, BigInt)>.of(coefs);

  /// Coefficients paired with variable names.
  final List<(VarId, BigInt)> coefs;

  /// Comparison operator.
  final CmpOp op;

  /// Right-hand side constant.
  final BigInt rhs;

  @override
  bool operator ==(Object other) =>
      other is LinearCmp &&
      _coefsEqual(other.coefs, coefs) &&
      other.op == op &&
      other.rhs == rhs;
}

/// An opaque user-supplied predicate the solver can't reason about.
final class Opaque extends Predicate {
  const Opaque({required this.display});

  /// A human-readable description (for diagnostics and errors).
  final String display;

  @override
  bool operator ==(Object other) => other is Opaque && other.display == display;
}

/// Numeric tag for each variant so different variants sort in a
/// stable, arbitrary-but-fixed order.
int _variantTag(Predicate p) {
  if (p is Range) {
    return 0;
  } else if (p is Membership) {
    return 1;
  } else if (p is And) {
    return 2;
  } else if (p is Or) {
    return 3;
  } else if (p is Not) {
    return 4;
  } else if (p is LinearCmp) {
    return 5;
  } else {
    return 6;
  }
}

/// Rust `Option<i128>` ordering (None < Some), or null if equal.
int? _compareOpt(BigInt? a, BigInt? b) {
  if (a == null && b == null) {
    return null;
  } else if (a == null) {
    return -1;
  } else if (b == null) {
    return 1;
  } else {
    final c = a.compareTo(b);
    return c == 0 ? null : c;
  }
}

/// Rust `bool` ordering, or null if equal.
int _compareBool(bool a, bool b) {
  if (a == b) {
    return 0;
  }
  return a ? 1 : -1;
}

int _compareLists<T extends Comparable<T>>(List<T> a, List<T> b) {
  for (var i = 0; i < a.length && i < b.length; i++) {
    final c = a[i].compareTo(b[i]);
    if (c != 0) {
      return c;
    }
  }
  return a.length.compareTo(b.length);
}

int? _compareCoefs(List<(VarId, BigInt)> a, List<(VarId, BigInt)> b) {
  for (var i = 0; i < a.length && i < b.length; i++) {
    final c = a[i].$1.compareTo(b[i].$1);
    if (c != 0) {
      return c;
    }
    final d = a[i].$2.compareTo(b[i].$2);
    if (d != 0) {
      return d;
    }
  }
  if (a.length == b.length) {
    return null;
  }
  return a.length.compareTo(b.length);
}

bool _bigIntsEqual(List<BigInt> a, List<BigInt> b) {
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

bool _predsEqual(List<Predicate> a, List<Predicate> b) {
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

bool _coefsEqual(List<(VarId, BigInt)> a, List<(VarId, BigInt)> b) {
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

/// Remove adjacent duplicates (used after sorting, like `Vec::dedup`).
List<T> _dedupAdjacent<T>(List<T> parts) {
  final out = <T>[];
  for (final p in parts) {
    if (out.isEmpty || out.last != p) {
      out.add(p);
    }
  }
  return out;
}

/// Deduplicate a list of predicates (keeps first occurrence).
List<Predicate> _dedupPredicates(List<Predicate> parts) {
  final seen = <Predicate>[];
  for (final p in parts) {
    if (!seen.contains(p)) {
      seen.add(p);
    }
  }
  return seen;
}

/// If all parts are [Range] predicates, merge them into a single tighter
/// [Range]. Returns null if any part is not a [Range].
Predicate? _mergeRanges(List<Predicate> parts) {
  if (parts.isEmpty) {
    return const Range(lo: null, hi: null, inclusiveHi: true);
  }

  BigInt? lo;
  BigInt? hi;
  var inclusiveHi = true;

  for (final p in parts) {
    if (p is Range) {
      final plo = p.lo;
      final phi = p.hi;
      // Tighten lower bound (take maximum).
      if (lo == null) {
        lo = plo;
      } else if (plo != null) {
        lo = lo > plo ? lo : plo;
      }
      // Tighten upper bound (take minimum, but respect inclusivity).
      if (hi == null) {
        hi = phi;
        if (phi != null) {
          inclusiveHi = p.inclusiveHi;
        }
      } else if (phi != null) {
        final a = hi;
        final b = phi;
        if (b < a || (b == a && !p.inclusiveHi)) {
          hi = b;
          inclusiveHi = p.inclusiveHi;
        }
      }
    } else {
      return null; // Can't merge — not all Range.
    }
  }

  return Range(lo: lo, hi: hi, inclusiveHi: inclusiveHi);
}
