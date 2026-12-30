/// Predicate AST + sort/logic/theory enums + normalisation.
///
/// The data-crate foundation for the generic Constraint-VM: pure
/// data and algorithms, no solver state, no I/O.
library;

import 'dart:collection';

// ---------------------------------------------------------------------------
// Resource limits
// ---------------------------------------------------------------------------

/// Maximum number of CNF clauses [Predicate.toCnf] may produce before
/// aborting. Prevents unbounded memory allocation from exponential
/// distribution of deeply nested Or-over-And predicates.
const int maxCnfClauses = 10000;

/// Maximum predicate-AST depth that [depthOf] considers "safe" for
/// recursive passes (`toNnf`, `simplify`, `freeVars`, `inferSort`,
/// …). Callers must reject predicates deeper than this before
/// invoking those passes.
const int maxPredicateDepth = 500;

const int _maxInt64 = 0x7FFFFFFFFFFFFFFF;

/// i128::MIN, which no [Rational] operand may equal.
final BigInt minI128 = -(BigInt.one << 127);

// ---------------------------------------------------------------------------
// Sort
// ---------------------------------------------------------------------------

/// Sorts (types) for variables, function results, and predicate
/// sub-expressions.
sealed class Sort {
  const Sort();
}

/// Boolean — `true` or `false`.
final class SortBool extends Sort {
  const SortBool();

  @override
  bool operator ==(Object other) => other is SortBool;

  @override
  int get hashCode => 0xb001;

  @override
  String toString() => 'Bool';
}

/// Integer (arbitrary range; the reference engine uses i128 internally).
/// Dart carries values as [BigInt] (Dart `int` is 64-bit), so values
/// outside the i128 range are representable here with Dart-defined
/// semantics; the reference cannot express them. Port behavior on
/// in-i128 values is byte-identical to the reference by differential test.
final class SortInt extends Sort {
  const SortInt();

  @override
  bool operator ==(Object other) => other is SortInt;

  @override
  int get hashCode => 0x1f7;

  @override
  String toString() => 'Int';
}

/// Real number — represented by an arbitrary-precision rational.
final class SortReal extends Sort {
  const SortReal();

  @override
  bool operator ==(Object other) => other is SortReal;

  @override
  int get hashCode => 0xbea1;

  @override
  String toString() => 'Real';
}

/// Bit-vector of a fixed width, in bits.
final class SortBitVec extends Sort {
  const SortBitVec(this.width);

  final int width;

  @override
  bool operator ==(Object other) => other is SortBitVec && other.width == width;

  @override
  int get hashCode => width.hashCode;

  @override
  String toString() => '(_ BitVec $width)';
}

/// Array sort: "array indexed by [idx], holding [val]".
final class SortArray extends Sort {
  const SortArray({required this.idx, required this.val});

  /// Index sort.
  final Sort idx;

  /// Value sort.
  final Sort val;

  @override
  bool operator ==(Object other) =>
      other is SortArray && other.idx == idx && other.val == val;

  @override
  int get hashCode => Object.hash(idx, val);

  @override
  String toString() => '(Array $idx $val)';
}

/// User-declared uninterpreted sort. The string identifies it.
final class SortUninterpreted extends Sort {
  const SortUninterpreted(this.name);

  final String name;

  @override
  bool operator ==(Object other) =>
      other is SortUninterpreted && other.name == name;

  @override
  int get hashCode => name.hashCode;

  @override
  String toString() => name;
}

// ---------------------------------------------------------------------------
// Logic
// ---------------------------------------------------------------------------

/// Logic family — declares which theories a program uses. Names
/// match SMT-LIB's standard logic identifiers.
enum Logic {
  /// Boolean only — pure SAT.
  QF_Bool,

  /// Quantifier-free linear integer arithmetic.
  QF_LIA,

  /// Quantifier-free linear real arithmetic.
  QF_LRA,

  /// Quantifier-free bit-vectors.
  QF_BV,

  /// Quantifier-free arrays + uninterpreted functions + LIA.
  QF_AUFLIA,

  /// LIA with quantifiers (Presburger arithmetic).
  LIA,

  /// All theories; engine picks the heaviest tactic.
  ALL;

  @override
  String toString() => name;
}

// ---------------------------------------------------------------------------
// Theory
// ---------------------------------------------------------------------------

/// Theory enum — used by tactics to declare what they handle.
enum Theory {
  /// Pure boolean logic (SAT).
  Bool,

  /// Linear integer arithmetic.
  LIA,

  /// Linear real arithmetic.
  LRA,

  /// Theory of arrays (read/write).
  Arrays,

  /// Bit-vectors.
  BitVectors,

  /// Equality with uninterpreted functions.
  EUF,

  /// Strings (future).
  Strings,

  /// Non-linear real arithmetic (future).
  NRA,

  /// Floating-point (future).
  FP,
}

// ---------------------------------------------------------------------------
// Rational
// ---------------------------------------------------------------------------

/// Minimal rational number for the [Real] variant.
///
/// Stored as `num / den` with `den > 0` and `gcd(|num|, den) == 1`.
/// Construction normalises both invariants.
final class Rational {
  const Rational._({required this.num, required this.den});

  /// Numerator (any sign).
  final BigInt num;

  /// Denominator (always > 0 after normalisation).
  final BigInt den;

  /// Constructs the rational `num / den` (the reference's
  /// `Rational::new`). Throws an [ArgumentError] if `den == 0`, or
  /// if either operand equals i128::MIN (whose magnitude `2^127`
  /// can't be represented as a positive i128). Otherwise normalises
  /// sign onto the numerator and reduces by the GCD.
  factory Rational.of(BigInt num, BigInt den) {
    if (den == BigInt.zero) {
      throw ArgumentError('Rational: division by zero');
    }
    if (num == minI128) {
      throw ArgumentError('Rational: numerator must not be i128::MIN');
    }
    if (den == minI128) {
      throw ArgumentError('Rational: denominator must not be i128::MIN');
    }
    var n = num;
    var d = den;
    if (d < BigInt.zero) {
      n = -n;
      d = -d;
    }
    final g = _gcd(n.abs(), d.abs());
    return Rational._(num: n ~/ g, den: d ~/ g);
  }

  /// The rational `n / 1`.
  ///
  /// Mirrors the reference `Rational::from_int`, which likewise bypasses
  /// the `i128::MIN` guard: only [Rational.of] enforces it. Callers with
  /// untrusted numerators must validate or use [Rational.of].
  factory Rational.fromInt(BigInt n) => Rational._(num: n, den: BigInt.one);

  @override
  bool operator ==(Object other) =>
      other is Rational && other.num == num && other.den == den;

  @override
  int get hashCode => Object.hash(num, den);

  @override
  String toString() => den == BigInt.one ? '$num' : '$num/$den';
}

BigInt _gcd(BigInt a, BigInt b) {
  // (The reference guards (0, 0) up front; the max() below already
  // maps it to 1, so the guard is folded away. The sole caller
  // rejects den == 0 first in any case.)
  while (b != BigInt.zero) {
    final t = b;
    b = a.remainder(b);
    a = t;
  }
  return a < BigInt.one ? BigInt.one : a;
}

// ---------------------------------------------------------------------------
// Predicate AST
// ---------------------------------------------------------------------------

/// The recursive constraint-language AST.
///
/// Variants cover the v1 vocabulary (SAT + LIA + boolean
/// combinators + ITE + quantifiers + arrays).
///
/// Equality is structural (the reference derives `PartialEq`);
/// [hashCode] exists only for Dart's `==` contract — the reference
/// does not hash predicates.
sealed class Predicate {
  const Predicate();

  /// Builds an `And` predicate: empty → `Bool(true)`; single →
  /// unwrapped; flattens nested `And` (one level); drops
  /// `Bool(true)`; any `Bool(false)` → `Bool(false)`.
  static Predicate and(List<Predicate> parts) {
    final out = <Predicate>[];
    for (final p in parts) {
      if (p is PBool) {
        if (p.value) {
          continue;
        }
        return const PBool(false);
      } else if (p is PAnd) {
        out.addAll(p.parts);
      } else {
        out.add(p);
      }
    }
    if (out.isEmpty) {
      return const PBool(true);
    }
    if (out.length == 1) {
      return out[0];
    }
    return PAnd(out);
  }

  /// Builds an `Or` predicate, mirroring [and].
  static Predicate or(List<Predicate> parts) {
    final out = <Predicate>[];
    for (final p in parts) {
      if (p is PBool) {
        if (!p.value) {
          continue;
        }
        return const PBool(true);
      } else if (p is POr) {
        out.addAll(p.parts);
      } else {
        out.add(p);
      }
    }
    if (out.isEmpty) {
      return const PBool(false);
    }
    if (out.length == 1) {
      return out[0];
    }
    return POr(out);
  }

  /// Builds a `Not` predicate: `Not(Bool(b))` → `Bool(!b)`;
  /// `Not(Not(p))` → `p`.
  static Predicate not(Predicate p) {
    if (p is PBool) {
      return PBool(!p.value);
    }
    if (p is PNot) {
      return p.inner;
    }
    return PNot(p);
  }
}

/// Boolean literal.
final class PBool extends Predicate {
  const PBool(this.value);

  final bool value;

  @override
  bool operator ==(Object other) => other is PBool && other.value == value;

  @override
  int get hashCode => value.hashCode;

  @override
  String toString() => value ? 'true' : 'false';
}

/// Variable reference.
final class PVar extends Predicate {
  const PVar(this.name);

  final String name;

  @override
  bool operator ==(Object other) => other is PVar && other.name == name;

  @override
  int get hashCode => name.hashCode;

  @override
  String toString() => name;
}

/// Integer literal.
final class PInt extends Predicate {
  PInt(this.value);

  final BigInt value;

  @override
  bool operator ==(Object other) => other is PInt && other.value == value;

  @override
  int get hashCode => value.hashCode;

  @override
  String toString() => '$value';
}

/// Real literal.
final class PReal extends Predicate {
  const PReal(this.value);

  final Rational value;

  @override
  bool operator ==(Object other) => other is PReal && other.value == value;

  @override
  int get hashCode => value.hashCode;

  @override
  String toString() => '$value';
}

/// Application of an uninterpreted function.
final class PApply extends Predicate {
  PApply({required this.f, required List<Predicate> args})
      : args = List<Predicate>.of(args);

  /// Function name (matches a prior DeclareFn).
  final String f;

  /// Arguments in declared-parameter order.
  final List<Predicate> args;

  @override
  bool operator ==(Object other) =>
      other is PApply && other.f == f && _predsEqual(other.args, args);

  @override
  int get hashCode => Object.hash(f, Object.hashAll(args));

  @override
  String toString() {
    final out = StringBuffer('($f');
    for (final a in args) {
      out.write(' $a');
    }
    out.write(')');
    return out.toString();
  }
}

/// Conjunction. Empty `And` is `Bool(true)`; flattened by smart
/// constructors.
final class PAnd extends Predicate {
  PAnd(List<Predicate> parts) : parts = List<Predicate>.of(parts);

  final List<Predicate> parts;

  @override
  bool operator ==(Object other) =>
      other is PAnd && _predsEqual(other.parts, parts);

  @override
  int get hashCode => Object.hashAll(parts);

  @override
  String toString() => _writeNary('and', parts);
}

/// Disjunction. Empty `Or` is `Bool(false)`; flattened by smart
/// constructors.
final class POr extends Predicate {
  POr(List<Predicate> parts) : parts = List<Predicate>.of(parts);

  final List<Predicate> parts;

  @override
  bool operator ==(Object other) =>
      other is POr && _predsEqual(other.parts, parts);

  @override
  int get hashCode => Object.hashAll(parts);

  @override
  String toString() => _writeNary('or', parts);
}

/// Negation.
final class PNot extends Predicate {
  const PNot(this.inner);

  final Predicate inner;

  @override
  bool operator ==(Object other) => other is PNot && other.inner == inner;

  @override
  int get hashCode => inner.hashCode;

  @override
  String toString() => '(not $inner)';
}

/// `a ⇒ b`.
final class PImplies extends Predicate {
  const PImplies(this.a, this.b);

  final Predicate a;
  final Predicate b;

  @override
  bool operator ==(Object other) =>
      other is PImplies && other.a == a && other.b == b;

  @override
  int get hashCode => Object.hash(a, b);

  @override
  String toString() => '(=> $a $b)';
}

/// `a ⇔ b`.
final class PIff extends Predicate {
  const PIff(this.a, this.b);

  final Predicate a;
  final Predicate b;

  @override
  bool operator ==(Object other) =>
      other is PIff && other.a == a && other.b == b;

  @override
  int get hashCode => Object.hash(a, b);

  @override
  String toString() => '(= $a $b)';
}

/// Equality.
final class PEq extends Predicate {
  const PEq(this.a, this.b);

  final Predicate a;
  final Predicate b;

  @override
  bool operator ==(Object other) =>
      other is PEq && other.a == a && other.b == b;

  @override
  int get hashCode => Object.hash(a, b);

  @override
  String toString() => '(= $a $b)';
}

/// Disequality.
final class PNEq extends Predicate {
  const PNEq(this.a, this.b);

  final Predicate a;
  final Predicate b;

  @override
  bool operator ==(Object other) =>
      other is PNEq && other.a == a && other.b == b;

  @override
  int get hashCode => Object.hash(a, b);

  @override
  String toString() => '(distinct $a $b)';
}

/// `a + b + c + …`. Empty `Add` is `Int(0)`.
final class PAdd extends Predicate {
  PAdd(List<Predicate> parts) : parts = List<Predicate>.of(parts);

  final List<Predicate> parts;

  @override
  bool operator ==(Object other) =>
      other is PAdd && _predsEqual(other.parts, parts);

  @override
  int get hashCode => Object.hashAll(parts);

  @override
  String toString() => _writeNary('+', parts);
}

/// `a - b`.
final class PSub extends Predicate {
  const PSub(this.a, this.b);

  final Predicate a;
  final Predicate b;

  @override
  bool operator ==(Object other) =>
      other is PSub && other.a == a && other.b == b;

  @override
  int get hashCode => Object.hash(a, b);

  @override
  String toString() => '(- $a $b)';
}

/// Linear scaling: `coef * term`.
final class PMul extends Predicate {
  const PMul({required this.coef, required this.term});

  /// Integer coefficient.
  final BigInt coef;

  /// Sub-predicate being scaled.
  final Predicate term;

  @override
  bool operator ==(Object other) =>
      other is PMul && other.coef == coef && other.term == term;

  @override
  int get hashCode => Object.hash(coef, term);

  @override
  String toString() => '(* $coef $term)';
}

/// `a ≤ b`.
final class PLe extends Predicate {
  const PLe(this.a, this.b);

  final Predicate a;
  final Predicate b;

  @override
  bool operator ==(Object other) =>
      other is PLe && other.a == a && other.b == b;

  @override
  int get hashCode => Object.hash(a, b);

  @override
  String toString() => '(<= $a $b)';
}

/// `a < b`.
final class PLt extends Predicate {
  const PLt(this.a, this.b);

  final Predicate a;
  final Predicate b;

  @override
  bool operator ==(Object other) =>
      other is PLt && other.a == a && other.b == b;

  @override
  int get hashCode => Object.hash(a, b);

  @override
  String toString() => '(< $a $b)';
}

/// `a ≥ b`.
final class PGe extends Predicate {
  const PGe(this.a, this.b);

  final Predicate a;
  final Predicate b;

  @override
  bool operator ==(Object other) =>
      other is PGe && other.a == a && other.b == b;

  @override
  int get hashCode => Object.hash(a, b);

  @override
  String toString() => '(>= $a $b)';
}

/// `a > b`.
final class PGt extends Predicate {
  const PGt(this.a, this.b);

  final Predicate a;
  final Predicate b;

  @override
  bool operator ==(Object other) =>
      other is PGt && other.a == a && other.b == b;

  @override
  int get hashCode => Object.hash(a, b);

  @override
  String toString() => '(> $a $b)';
}

/// If-then-else: `if c then t else e`. Both arms must have the same
/// sort.
final class PIte extends Predicate {
  const PIte(this.c, this.t, this.e);

  final Predicate c;
  final Predicate t;
  final Predicate e;

  @override
  bool operator ==(Object other) =>
      other is PIte && other.c == c && other.t == t && other.e == e;

  @override
  int get hashCode => Object.hash(c, t, e);

  @override
  String toString() => '(ite $c $t $e)';
}

/// `∀var: Sort. body`.
final class PForall extends Predicate {
  const PForall(
      {required this.variable, required this.sort, required this.body});

  /// Bound variable name.
  final String variable;

  /// Sort of the bound variable.
  final Sort sort;

  /// Body in which `var` is bound.
  final Predicate body;

  @override
  bool operator ==(Object other) =>
      other is PForall &&
      other.variable == variable &&
      other.sort == sort &&
      other.body == body;

  @override
  int get hashCode => Object.hash(variable, sort, body);

  @override
  String toString() => '(forall (($variable $sort)) $body)';
}

/// `∃var: Sort. body`.
final class PExists extends Predicate {
  const PExists(
      {required this.variable, required this.sort, required this.body});

  /// Bound variable name.
  final String variable;

  /// Sort of the bound variable.
  final Sort sort;

  /// Body in which `var` is bound.
  final Predicate body;

  @override
  bool operator ==(Object other) =>
      other is PExists &&
      other.variable == variable &&
      other.sort == sort &&
      other.body == body;

  @override
  int get hashCode => Object.hash(variable, sort, body);

  @override
  String toString() => '(exists (($variable $sort)) $body)';
}

/// Array select: `arr[idx]`.
final class PSelect extends Predicate {
  const PSelect({required this.arr, required this.idx});

  /// Array predicate.
  final Predicate arr;

  /// Index predicate.
  final Predicate idx;

  @override
  bool operator ==(Object other) =>
      other is PSelect && other.arr == arr && other.idx == idx;

  @override
  int get hashCode => Object.hash(arr, idx);

  @override
  String toString() => '(select $arr $idx)';
}

/// Array store: `arr[idx ↦ val]` — produces a new array.
final class PStore extends Predicate {
  const PStore({required this.arr, required this.idx, required this.val});

  /// Original array.
  final Predicate arr;

  /// Index to overwrite.
  final Predicate idx;

  /// New value at that index.
  final Predicate val;

  @override
  bool operator ==(Object other) =>
      other is PStore &&
      other.arr == arr &&
      other.idx == idx &&
      other.val == val;

  @override
  int get hashCode => Object.hash(arr, idx, val);

  @override
  String toString() => '(store $arr $idx $val)';
}

bool _predsEqual(List<Predicate> a, List<Predicate> b) {
  if (a.length != b.length) return false;
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) return false;
  }
  return true;
}

String _writeNary(String op, List<Predicate> parts) {
  final out = StringBuffer('($op');
  for (final p in parts) {
    out.write(' $p');
  }
  out.write(')');
  return out.toString();
}

// ---------------------------------------------------------------------------
// Normalisation passes
// ---------------------------------------------------------------------------

/// Normalisation and analysis passes over predicates.
extension PredicatePasses on Predicate {
  /// Converts to **negation normal form** (NNF): all `Not`s pushed
  /// down to atoms via De Morgan + double-negation elimination.
  /// Does NOT touch quantifier bodies' bound variables.
  Predicate toNnf() {
    final self = this;
    if (self is PBool || self is PVar || self is PInt || self is PReal) {
      return self;
    }
    if (self is PEq ||
        self is PNEq ||
        self is PLe ||
        self is PLt ||
        self is PGe ||
        self is PGt) {
      return self;
    }
    if (self is PAnd) {
      return Predicate.and([for (final p in self.parts) p.toNnf()]);
    }
    if (self is POr) {
      return Predicate.or([for (final p in self.parts) p.toNnf()]);
    }
    if (self is PNot) {
      final inner = self.inner;
      if (inner is PNot) {
        return inner.inner.toNnf(); // double negation
      }
      if (inner is PAnd) {
        return Predicate.or([
          for (final p in inner.parts) Predicate.not(p).toNnf(),
        ]);
      }
      if (inner is POr) {
        return Predicate.and([
          for (final p in inner.parts) Predicate.not(p).toNnf(),
        ]);
      }
      if (inner is PImplies) {
        return Predicate.and([inner.a.toNnf(), Predicate.not(inner.b).toNnf()]);
      }
      // ¬(a ⇔ b) is exclusive-or: (a ∨ b) ∧ (¬a ∨ ¬b).
      if (inner is PIff) {
        return Predicate.and([
          Predicate.or([inner.a.toNnf(), inner.b.toNnf()]),
          Predicate.or([
            Predicate.not(inner.a).toNnf(),
            Predicate.not(inner.b).toNnf(),
          ]),
        ]);
      }
      // Negated atomic comparisons (¬(a < b) ≡ a ≥ b, etc.)
      if (inner is PLt) {
        return PGe(inner.a, inner.b);
      }
      if (inner is PLe) {
        return PGt(inner.a, inner.b);
      }
      if (inner is PGt) {
        return PLe(inner.a, inner.b);
      }
      if (inner is PGe) {
        return PLt(inner.a, inner.b);
      }
      if (inner is PEq) {
        return PNEq(inner.a, inner.b);
      }
      if (inner is PNEq) {
        return PEq(inner.a, inner.b);
      }
      if (inner is PBool) {
        return PBool(!inner.value);
      }
      // Other unary cases keep a Not wrapper.
      return PNot(inner.toNnf());
    }
    if (self is PImplies) {
      return Predicate.or([Predicate.not(self.a).toNnf(), self.b.toNnf()]);
    }
    if (self is PIff) {
      final aNnf = self.a.toNnf();
      final bNnf = self.b.toNnf();
      return Predicate.and([
        Predicate.or([Predicate.not(aNnf).toNnf(), bNnf]),
        Predicate.or([Predicate.not(bNnf).toNnf(), aNnf]),
      ]);
    }
    if (self is PApply) {
      return PApply(f: self.f, args: [for (final a in self.args) a.toNnf()]);
    }
    if (self is PAdd) {
      return PAdd([for (final p in self.parts) p.toNnf()]);
    }
    if (self is PSub) {
      return PSub(self.a.toNnf(), self.b.toNnf());
    }
    if (self is PMul) {
      return PMul(coef: self.coef, term: self.term.toNnf());
    }
    if (self is PIte) {
      return PIte(self.c.toNnf(), self.t.toNnf(), self.e.toNnf());
    }
    if (self is PForall) {
      return PForall(
          variable: self.variable, sort: self.sort, body: self.body.toNnf());
    }
    if (self is PExists) {
      return PExists(
          variable: self.variable, sort: self.sort, body: self.body.toNnf());
    }
    if (self is PSelect) {
      return PSelect(arr: self.arr.toNnf(), idx: self.idx.toNnf());
    }
    // PStore.
    self as PStore;
    return PStore(
        arr: self.arr.toNnf(), idx: self.idx.toNnf(), val: self.val.toNnf());
  }

  /// Converts to **conjunctive normal form** (CNF) via NNF + naive
  /// distribution of `Or` over `And`.
  ///
  /// Throws a [FormatException] if the output would exceed
  /// [maxCnfClauses] — the caller should degrade to `Unknown` in
  /// that case rather than allocating unbounded memory.
  ///
  /// **Warning: exponential in the worst case.**
  Predicate toCnf() {
    final nnf = toNnf();
    final budget = _Budget(maxCnfClauses);
    return _cnfDistribute(nnf, budget);
  }

  /// Applies local simplifications — constant folding, identity
  /// elimination, dedup of And/Or operands. Idempotent.
  ///
  /// Doesn't change semantics; returns a smaller equivalent
  /// predicate (or an equal one if no rule fires).
  Predicate simplify() {
    final self = this;
    if (self is PAnd) {
      return Predicate.and(
          _dedupKeepingOrder([for (final p in self.parts) p.simplify()]));
    }
    if (self is POr) {
      return Predicate.or(
          _dedupKeepingOrder([for (final p in self.parts) p.simplify()]));
    }
    if (self is PNot) {
      return Predicate.not(self.inner.simplify());
    }
    if (self is PImplies) {
      return PImplies(self.a.simplify(), self.b.simplify());
    }
    if (self is PIff) {
      return PIff(self.a.simplify(), self.b.simplify());
    }
    if (self is PEq) {
      return PEq(self.a.simplify(), self.b.simplify());
    }
    if (self is PNEq) {
      return PNEq(self.a.simplify(), self.b.simplify());
    }
    if (self is PAdd) {
      return PAdd([for (final p in self.parts) p.simplify()]);
    }
    if (self is PSub) {
      return PSub(self.a.simplify(), self.b.simplify());
    }
    if (self is PMul) {
      return PMul(coef: self.coef, term: self.term.simplify());
    }
    if (self is PLe) {
      return PLe(self.a.simplify(), self.b.simplify());
    }
    if (self is PLt) {
      return PLt(self.a.simplify(), self.b.simplify());
    }
    if (self is PGe) {
      return PGe(self.a.simplify(), self.b.simplify());
    }
    if (self is PGt) {
      return PGt(self.a.simplify(), self.b.simplify());
    }
    if (self is PIte) {
      final c = self.c.simplify();
      if (c is PBool) {
        return c.value ? self.t.simplify() : self.e.simplify();
      }
      return PIte(c, self.t.simplify(), self.e.simplify());
    }
    if (self is PApply) {
      return PApply(f: self.f, args: [for (final a in self.args) a.simplify()]);
    }
    if (self is PForall) {
      return PForall(
          variable: self.variable, sort: self.sort, body: self.body.simplify());
    }
    if (self is PExists) {
      return PExists(
          variable: self.variable, sort: self.sort, body: self.body.simplify());
    }
    if (self is PSelect) {
      return PSelect(arr: self.arr.simplify(), idx: self.idx.simplify());
    }
    if (self is PStore) {
      return PStore(
          arr: self.arr.simplify(),
          idx: self.idx.simplify(),
          val: self.val.simplify());
    }
    return self;
  }

  /// Returns the set of free variable names referenced by this
  /// predicate (sorted). Variables bound by `Forall` / `Exists` are
  /// excluded.
  SplayTreeSet<String> freeVars() {
    final out = SplayTreeSet<String>();
    _freeVarsRec(this, out, SplayTreeSet<String>());
    return out;
  }
}

void _freeVarsRec(Predicate p, SplayTreeSet<String> out, Set<String> bound) {
  if (p is PBool || p is PInt || p is PReal) {
    return;
  }
  if (p is PVar) {
    if (!bound.contains(p.name)) {
      out.add(p.name);
    }
    return;
  }
  if (p is PApply) {
    for (final a in p.args) {
      _freeVarsRec(a, out, bound);
    }
    return;
  }
  if (p is PAnd || p is POr || p is PAdd) {
    final List<Predicate> parts;
    if (p is PAnd) {
      parts = p.parts;
    } else if (p is POr) {
      parts = p.parts;
    } else {
      parts = (p as PAdd).parts;
    }
    for (final q in parts) {
      _freeVarsRec(q, out, bound);
    }
    return;
  }
  if (p is PNot) {
    _freeVarsRec(p.inner, out, bound);
    return;
  }
  if (p is PImplies ||
      p is PIff ||
      p is PEq ||
      p is PNEq ||
      p is PSub ||
      p is PLe ||
      p is PLt ||
      p is PGe ||
      p is PGt) {
    final (Predicate, Predicate) ab;
    if (p is PImplies) {
      ab = (p.a, p.b);
    } else if (p is PIff) {
      ab = (p.a, p.b);
    } else if (p is PEq) {
      ab = (p.a, p.b);
    } else if (p is PNEq) {
      ab = (p.a, p.b);
    } else if (p is PSub) {
      ab = (p.a, p.b);
    } else if (p is PLe) {
      ab = (p.a, p.b);
    } else if (p is PLt) {
      ab = (p.a, p.b);
    } else if (p is PGe) {
      ab = (p.a, p.b);
    } else {
      // ignore: unnecessary_cast
      ab = ((p as PGt).a, (p as PGt).b);
    }
    _freeVarsRec(ab.$1, out, bound);
    _freeVarsRec(ab.$2, out, bound);
    return;
  }
  if (p is PMul) {
    _freeVarsRec(p.term, out, bound);
    return;
  }
  if (p is PIte) {
    _freeVarsRec(p.c, out, bound);
    _freeVarsRec(p.t, out, bound);
    _freeVarsRec(p.e, out, bound);
    return;
  }
  if (p is PForall || p is PExists) {
    final String variable;
    final Predicate body;
    if (p is PForall) {
      variable = p.variable;
      body = p.body;
    } else {
      variable = (p as PExists).variable;
      body = p.body;
    }
    final inserted = bound.add(variable);
    _freeVarsRec(body, out, bound);
    if (inserted) {
      bound.remove(variable);
    }
    return;
  }
  if (p is PSelect) {
    _freeVarsRec(p.arr, out, bound);
    _freeVarsRec(p.idx, out, bound);
    return;
  }
  // PStore.
  p as PStore;
  _freeVarsRec(p.arr, out, bound);
  _freeVarsRec(p.idx, out, bound);
  _freeVarsRec(p.val, out, bound);
}

/// Returns the maximum AST nesting depth of [p].
///
/// The return value saturates at `maxPredicateDepth + 1` once the
/// tree is deeper than that — only precise within the accepted
/// range, but always a correct signal for the
/// `> maxPredicateDepth` guard check.
///
/// Recursion is capped to avoid stack overflow while measuring — a
/// tree deeper than the cap returns the int64 maximum (saturating
/// arithmetic).
int depthOf(Predicate p) {
  int go(Predicate q, int remaining) {
    if (remaining == 0) {
      return _maxInt64; // deeper than the cap — saturate
    }
    if (q is PBool || q is PVar || q is PInt || q is PReal) {
      return 0;
    }
    if (q is PAnd || q is POr || q is PAdd) {
      final List<Predicate> parts;
      if (q is PAnd) {
        parts = q.parts;
      } else if (q is POr) {
        parts = q.parts;
      } else {
        parts = (q as PAdd).parts;
      }
      var m = 0;
      for (final r in parts) {
        final d = go(r, remaining - 1);
        if (d > m) {
          m = d;
        }
      }
      return _saturatingAdd(1, m);
    }
    if (q is PNot) {
      return _saturatingAdd(1, go(q.inner, remaining - 1));
    }
    if (q is PMul) {
      return _saturatingAdd(1, go(q.term, remaining - 1));
    }
    if (q is PImplies ||
        q is PIff ||
        q is PEq ||
        q is PNEq ||
        q is PSub ||
        q is PLe ||
        q is PLt ||
        q is PGe ||
        q is PGt) {
      final (Predicate, Predicate) ab = _pairOf(q);
      final a = go(ab.$1, remaining - 1);
      final b = go(ab.$2, remaining - 1);
      return _saturatingAdd(1, a > b ? a : b);
    }
    if (q is PIte) {
      final c = go(q.c, remaining - 1);
      final t = go(q.t, remaining - 1);
      final e = go(q.e, remaining - 1);
      return _saturatingAdd(1, _max3(c, t, e));
    }
    if (q is PForall) {
      return _saturatingAdd(1, go(q.body, remaining - 1));
    }
    if (q is PExists) {
      return _saturatingAdd(1, go(q.body, remaining - 1));
    }
    if (q is PSelect) {
      final a = go(q.arr, remaining - 1);
      final b = go(q.idx, remaining - 1);
      return _saturatingAdd(1, a > b ? a : b);
    }
    if (q is PStore) {
      final a = go(q.arr, remaining - 1);
      final b = go(q.idx, remaining - 1);
      final c = go(q.val, remaining - 1);
      return _saturatingAdd(1, _max3(a, b, c));
    }
    // PApply.
    q as PApply;
    var m = 0;
    for (final r in q.args) {
      final d = go(r, remaining - 1);
      if (d > m) {
        m = d;
      }
    }
    return _saturatingAdd(1, m);
  }

  // Start with maxPredicateDepth + 2 so that trees of depth exactly
  // maxPredicateDepth compute their true depth (no saturation).
  return go(p, maxPredicateDepth + 2);
}

(Predicate, Predicate) _pairOf(Predicate q) {
  if (q is PImplies) {
    return (q.a, q.b);
  }
  if (q is PIff) {
    return (q.a, q.b);
  }
  if (q is PEq) {
    return (q.a, q.b);
  }
  if (q is PNEq) {
    return (q.a, q.b);
  }
  if (q is PSub) {
    return (q.a, q.b);
  }
  if (q is PLe) {
    return (q.a, q.b);
  }
  if (q is PLt) {
    return (q.a, q.b);
  }
  if (q is PGe) {
    return (q.a, q.b);
  }
  // ignore: unnecessary_cast
  return ((q as PGt).a, (q as PGt).b);
}

int _max3(int a, int b, int c) => a > b ? (a > c ? a : c) : (b > c ? b : c);

int _saturatingAdd(int a, int b) => a > _maxInt64 - b ? _maxInt64 : a + b;

/// Mutable budget for CNF distribution.
class _Budget {
  _Budget(this.left);

  int left;
}

/// Budget-tracked CNF distribution. Decrements the budget on each
/// recursive call; throws when exhausted to prevent unbounded
/// allocation.
Predicate _cnfDistribute(Predicate p, _Budget budget) {
  if (budget.left == 0) {
    throw const FormatException(
        'CNF clause limit (10000) exceeded — predicate requires too '
        'many clauses for naive distribution; use Tseitin encoding or '
        'simplify before calling to_cnf');
  }
  budget.left -= 1;

  // Walk the NNF tree. At an Or node: distribute over any And
  // child. At an And node: just recurse and re-and the parts.
  if (p is PAnd) {
    final out = <Predicate>[];
    for (final part in p.parts) {
      out.add(_cnfDistribute(part, budget));
    }
    return Predicate.and(out);
  }
  if (p is POr) {
    // Fully distribute by repeatedly cross-producting And children.
    final distParts = <Predicate>[];
    for (final part in p.parts) {
      distParts.add(_cnfDistribute(part, budget));
    }
    // Find the first And in parts (if any). If none, this Or is
    // already in CNF (it's a clause).
    var andIdx = -1;
    for (var i = 0; i < distParts.length; i++) {
      if (distParts[i] is PAnd) {
        andIdx = i;
        break;
      }
    }
    if (andIdx >= 0) {
      final andParts = (distParts[andIdx] as PAnd).parts;
      final rest = <Predicate>[];
      for (var i = 0; i < distParts.length; i++) {
        if (i != andIdx) {
          rest.add(distParts[i]);
        }
      }
      // (a ∧ b) ∨ rest  →  (a ∨ rest) ∧ (b ∨ rest)
      final clauses = <Predicate>[];
      for (final a in andParts) {
        clauses.add(_cnfDistribute(Predicate.or([a, ...rest]), budget));
      }
      return Predicate.and(clauses);
    }
    return Predicate.or(distParts);
  }
  // Atoms and other constructors stay as-is.
  return p;
}

List<Predicate> _dedupKeepingOrder(List<Predicate> parts) {
  final seen = <Predicate>[];
  for (final p in parts) {
    if (!seen.any((q) => q == p)) {
      seen.add(p);
    }
  }
  return seen;
}

// ---------------------------------------------------------------------------
// Sort inference
// ---------------------------------------------------------------------------

/// Mapping from variable names to declared sorts. Built up by the
/// caller before invoking [inferSort].
typedef SortEnv = Map<String, Sort>;

/// Errors that sort inference can surface.
sealed class SortError implements Exception {
  const SortError();
}

/// Variable referenced but not present in the [SortEnv].
final class UnknownVar extends SortError {
  const UnknownVar(this.name);

  final String name;

  @override
  bool operator ==(Object other) => other is UnknownVar && other.name == name;

  @override
  int get hashCode => name.hashCode;

  @override
  String toString() => 'unknown variable: $name';
}

/// Sub-predicates have incompatible sorts.
final class SortMismatch extends SortError {
  const SortMismatch(
      {required this.expected, required this.got, required this.op});

  final Sort expected;
  final Sort got;
  final String op;

  @override
  bool operator ==(Object other) =>
      other is SortMismatch &&
      other.expected == expected &&
      other.got == got &&
      other.op == op;

  @override
  int get hashCode => Object.hash(expected, got, op);

  @override
  String toString() => '$op: expected $expected, got $got';
}

/// Sort cannot be inferred (e.g. polymorphic Apply with no declared
/// signature). Out of v1 scope.
final class Indeterminate extends SortError {
  const Indeterminate(this.reason);

  final String reason;

  @override
  bool operator ==(Object other) =>
      other is Indeterminate && other.reason == reason;

  @override
  int get hashCode => reason.hashCode;

  @override
  String toString() => 'indeterminate sort: $reason';
}

/// Infers the sort of [p] against [env]. Throws [SortError] on
/// failure.
Sort inferSort(Predicate p, SortEnv env) {
  if (p is PBool) {
    return const SortBool();
  }
  if (p is PInt) {
    return const SortInt();
  }
  if (p is PReal) {
    return const SortReal();
  }
  if (p is PVar) {
    final s = env[p.name];
    if (s == null) {
      throw UnknownVar(p.name);
    }
    return s;
  }
  // Boolean operators always return Bool; their sub-preds must also
  // be Bool.
  if (p is PAnd || p is POr) {
    final List<Predicate> parts = p is PAnd ? p.parts : (p as POr).parts;
    for (final sub in parts) {
      _expectSort(inferSort(sub, env), const SortBool(), 'and/or');
    }
    return const SortBool();
  }
  if (p is PNot) {
    _expectSort(inferSort(p.inner, env), const SortBool(), 'not');
    return const SortBool();
  }
  if (p is PImplies || p is PIff) {
    final (Predicate, Predicate) ab;
    if (p is PImplies) {
      ab = (p.a, p.b);
    } else {
      // ignore: unnecessary_cast
      ab = ((p as PIff).a, (p as PIff).b);
    }
    // Both arms are inferred before either is checked, so an error
    // deep in the second arm surfaces first (the reference's `?`
    // order).
    final sa = inferSort(ab.$1, env);
    final sb = inferSort(ab.$2, env);
    _expectSort(sa, const SortBool(), 'implies/iff');
    _expectSort(sb, const SortBool(), 'implies/iff');
    return const SortBool();
  }
  if (p is PEq || p is PNEq) {
    final (Predicate, Predicate) ab;
    if (p is PEq) {
      ab = (p.a, p.b);
    } else {
      // ignore: unnecessary_cast
      final neq = p as PNEq;
      ab = (neq.a, neq.b);
    }
    final sa = inferSort(ab.$1, env);
    final sb = inferSort(ab.$2, env);
    if (sa != sb) {
      throw SortMismatch(expected: sa, got: sb, op: 'eq/neq');
    }
    return const SortBool();
  }
  // Arithmetic: Int + Int → Int; Real + Real → Real; mixed → error.
  if (p is PAdd) {
    if (p.parts.isEmpty) {
      return const SortInt();
    }
    final first = inferSort(p.parts[0], env);
    for (var i = 1; i < p.parts.length; i++) {
      final s = inferSort(p.parts[i], env);
      if (s != first) {
        throw SortMismatch(expected: first, got: s, op: 'add');
      }
    }
    return first;
  }
  if (p is PSub) {
    final sa = inferSort(p.a, env);
    final sb = inferSort(p.b, env);
    if (sa != sb) {
      throw SortMismatch(expected: sa, got: sb, op: 'sub');
    }
    return sa;
  }
  if (p is PMul) {
    // The coef is an integer; result is the term's sort.
    return inferSort(p.term, env);
  }
  // Comparisons: take Int/Real, return Bool.
  if (p is PLe || p is PLt || p is PGe || p is PGt) {
    final (Predicate, Predicate) ab;
    if (p is PLe) {
      ab = (p.a, p.b);
    } else if (p is PLt) {
      ab = (p.a, p.b);
    } else if (p is PGe) {
      ab = (p.a, p.b);
    } else {
      // ignore: unnecessary_cast
      ab = ((p as PGt).a, (p as PGt).b);
    }
    final sa = inferSort(ab.$1, env);
    final sb = inferSort(ab.$2, env);
    if (sa != sb) {
      throw SortMismatch(expected: sa, got: sb, op: 'comparison');
    }
    if (sa is! SortInt && sa is! SortReal && sa is! SortBitVec) {
      throw SortMismatch(expected: const SortInt(), got: sa, op: 'comparison');
    }
    return const SortBool();
  }
  // ITE: condition is Bool; arms must agree.
  if (p is PIte) {
    _expectSort(inferSort(p.c, env), const SortBool(), 'ite-cond');
    final st = inferSort(p.t, env);
    final se = inferSort(p.e, env);
    if (st != se) {
      throw SortMismatch(expected: st, got: se, op: 'ite-arms');
    }
    return st;
  }
  // Quantifiers: extend env, infer body, return Bool.
  if (p is PForall || p is PExists) {
    final String variable;
    final Sort sort;
    final Predicate body;
    if (p is PForall) {
      variable = p.variable;
      sort = p.sort;
      body = p.body;
    } else {
      variable = (p as PExists).variable;
      sort = p.sort;
      body = p.body;
    }
    final newEnv = Map<String, Sort>.of(env);
    newEnv[variable] = sort;
    _expectSort(inferSort(body, newEnv), const SortBool(), 'quantifier-body');
    return const SortBool();
  }
  // Apply: indeterminate without a declared signature in v1.
  if (p is PApply) {
    throw const Indeterminate('Apply requires a function-signature env (v2)');
  }
  // Arrays: select returns the value sort; store returns the array
  // sort.
  if (p is PSelect) {
    final s = inferSort(p.arr, env);
    if (s is SortArray) {
      return s.val;
    }
    throw SortMismatch(
        expected: const SortArray(idx: SortInt(), val: SortInt()),
        got: s,
        op: 'select');
  }
  // PStore.
  p as PStore;
  final s = inferSort(p.arr, env);
  if (s is SortArray) {
    return s;
  }
  throw SortMismatch(
      expected: const SortArray(idx: SortInt(), val: SortInt()),
      got: s,
      op: 'store');
}

void _expectSort(Sort got, Sort want, String op) {
  if (got != want) {
    throw SortMismatch(expected: want, got: got, op: op);
  }
}
