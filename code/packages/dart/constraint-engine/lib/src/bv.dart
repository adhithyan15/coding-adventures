/// BV tactic: fixed-width bit-vectors by bit-blasting.
///
/// Every UNSAT this tactic reports has passed the trusted kernel.
library;

import 'package:coding_adventures_bit_blaster/bit_blaster.dart' as bb;
import 'package:coding_adventures_cdcl_sat/cdcl_sat.dart' as cdcl;
import 'package:coding_adventures_constraint_core/constraint_core.dart' as core;
import 'package:coding_adventures_drat_check/drat_check.dart' as kernel;

import 'engine.dart';

/// The widest bit-vector the tactic accepts.
const int maxBvWidth = 512;

/// The most AIG nodes one query may build.
const int maxAigNodes = 250000;

/// The most gate constructions ([`Aig.and_calls`]) one query may
/// make.
const int maxGateCalls = 2000000;

/// Conflicts the CDCL search may spend on one query.
const int bvConflictBudget = 1000000;

/// Propagation steps (watch-list visits) the search may spend on one
/// query.
const int bvWorkBudget = 1 << 30;

/// The bit-vector tactic.
class BvTactic {
  /// Decide the conjunction of [assertions] over the variables in
  /// [sortEnv], which must all be `Bool` or `BitVec`.
  static SolverResult solve(
      List<core.Predicate> assertions, core.SortEnv sortEnv) {
    Lowering l;
    try {
      l = Lowering(sortEnv);
    } on _LoweringError catch (e) {
      return Unknown(e.reason);
    }
    List<bb.Edge> edges;
    try {
      edges = l.lowerAll(assertions);
    } on _LoweringError catch (e) {
      return Unknown(e.reason);
    }
    return l.decide(edges, const kernel.Limits());
  }
}

/// Internal signal for lowering failures (the reference uses
/// `Err(String)`). The reason doubles as the display text so tests
/// can pin refusal messages without a public error type.
final class _LoweringError implements Exception {
  const _LoweringError(this.reason);

  final String reason;

  @override
  String toString() => reason;
}

/// A lowered term: a Boolean (one edge) or a bit-vector.
///
/// Public for the reference's white-box lowering tests.
sealed class Term {
  const Term();

  /// A copy (bit-vectors share no state with the original).
  Term copy() {
    if (this is TermBool) {
      return TermBool((this as TermBool).edge);
    }
    return TermBv((this as TermBv).bits.copy());
  }
}

/// A lowered Boolean.
final class TermBool extends Term {
  const TermBool(this.edge);

  final bb.Edge edge;
}

/// A lowered bit-vector.
final class TermBv extends Term {
  TermBv(this.bits);

  final bb.BitVec bits;
}

/// The circuit being built for one query.
///
/// Public for the reference's white-box lowering tests: construction
/// ([Lowering.new]), lowering ([term], [lowerAll]), deciding
/// ([decide]), and the circuit state ([aig], [vars], [index]).
class Lowering {
  /// Create inputs for every declared variable.
  factory Lowering(core.SortEnv sortEnv) {
    final names = sortEnv.keys.toList()..sort();
    final l = Lowering._();
    for (final name in names) {
      if (name.startsWith('#')) {
        throw _LoweringError('variable `$name` begins with `#`, '
            'which is reserved for bit-vector literals');
      }
      final sort = sortEnv[name]!;
      final Term term;
      if (sort is core.SortBool) {
        term = TermBool(l.aig.input());
      } else if (sort is core.SortBitVec) {
        final w = _width(BigInt.from(sort.width));
        term = TermBv(bb.BitVec.input(l.aig, w));
      } else {
        throw _LoweringError(
            'sort $sort of `$name` is not supported by the BV tactic');
      }
      l.index[name] = l.vars.length;
      l.vars.add((name, term));
      l.checkSize();
    }
    return l;
  }

  Lowering._();

  /// The AIG under construction.
  final bb.Aig aig = bb.Aig();

  /// Each declared variable's signals, in name order (deterministic).
  final List<(String, Term)> vars = [];

  /// Variable name → index in [vars].
  final Map<String, int> index = {};

  List<bb.Edge> lowerAll(List<core.Predicate> assertions) {
    final edges = <bb.Edge>[];
    for (final p in assertions) {
      if (core.depthOf(p) > core.maxPredicateDepth) {
        throw _LoweringError('predicate deeper than MAX_PREDICATE_DEPTH '
            '(${core.maxPredicateDepth})');
      }
      edges.add(boolean(p));
    }
    return edges;
  }

  /// The work counterpart of [reserve]: refuse before building when
  /// [estimate] more gate constructions would pass [maxGateCalls].
  void reserveWork(int estimate) {
    if (aig.numAndCalls() + estimate > maxGateCalls) {
      throw _LoweringError(
          'bit-blasting work exceeds MAX_GATE_CALLS ($maxGateCalls)');
    }
  }

  void checkSize() {
    if (aig.numNodes() > maxAigNodes) {
      throw _LoweringError(
          'bit-blasted circuit exceeds MAX_AIG_NODES ($maxAigNodes)');
    }
    if (aig.numAndCalls() > maxGateCalls) {
      throw _LoweringError(
          'bit-blasting work exceeds MAX_GATE_CALLS ($maxGateCalls)');
    }
  }

  /// Encode, solve, and either read back a model or certify the
  /// UNSAT.
  ///
  /// [dratLimits] bounds the certificate check. [BvTactic.solve]
  /// always passes `drat-check`'s defaults; only tests pass a
  /// larger, documented work budget for a few wide miters, so the
  /// public tactic's limits are never raised.
  SolverResult decide(List<bb.Edge> asserted, kernel.Limits dratLimits) {
    final cnf = cdcl.Cnf.empty(0);
    final t = bb.Tseitin();
    final sink = bb.CnfSink(cnf);
    for (final e in asserted) {
      t.assertTrue(aig, e, sink);
    }
    // The node cap keeps the CNF inside the kernel's variable limit,
    // so every UNSAT can be checked. Should the caps ever drift
    // apart, refuse before spending a solve whose UNSAT could never
    // be certified.
    if (cnf.numVars > kernel.defaultMaxVars) {
      return Unknown('CNF has ${cnf.numVars} variables, above '
          "drat-check's limit of ${kernel.defaultMaxVars}");
    }
    final solver = cdcl.Solver.fromCnfWithProof(cnf);
    solver.setConflictBudget(bvConflictBudget);
    solver.setWorkBudget(bvWorkBudget);
    switch (solver.solve()) {
      case cdcl.SolveResult.Sat:
        final model = solver.model();
        // An input outside every asserted cone is unconstrained:
        // any value works, and false is as good as any.
        bool bit(bb.Edge e) {
          final node = aig.node(e.node());
          // Declared variables are AIG inputs (a downcast panics
          // like the reference's unreachable!, on impossible input).
          final i = (node as bb.NodeInput).index;
          return t.inputValue(aig, i, model) ?? false;
        }

        final m = Model();
        for (final (name, term) in vars) {
          switch (term) {
            case TermBool(:final edge):
              m.insert(name, ValueBool(bit(edge)));
            case TermBv(:final bits):
              m.insert(
                  name, ValueBitVec(bits: [for (final e in bits.bits) bit(e)]));
          }
        }
        return Sat(m);
      case cdcl.SolveResult.Unsat:
        final proof = solver.proof()!.toDratText();
        try {
          kernel.checkDratWithLimits(cdcl.writeDimacs(cnf), proof, dratLimits);
          return const Unsat();
        } on kernel.Rejection catch (why) {
          return Unknown(
              'UNSAT not certified: drat-check rejected the proof ($why)');
        }
      // Reachable only past the 1M-conflict / 2^30-step search
      // budget; the SAT-side probe shows budget exhaustion needs
      // minutes of solving, too slow for the committed suite.
      // coverage:ignore-start
      case cdcl.SolveResult.Unknown:
        return Unknown('BV search budget exhausted '
            '($bvConflictBudget conflicts / $bvWorkBudget propagation steps)');
      // coverage:ignore-end
    }
  }

  // -----------------------------------------------------------------------
  // Lowering predicates to circuits
  // -----------------------------------------------------------------------

  bb.Edge boolean(core.Predicate p) {
    final t = term(p);
    if (t is TermBool) {
      return t.edge;
    }
    throw const _LoweringError('bit-vector where a Boolean is required');
  }

  bb.BitVec bitvec(core.Predicate p) {
    final t = term(p);
    if (t is TermBv) {
      return t.bits;
    }
    throw const _LoweringError('Boolean where a bit-vector is required');
  }

  /// Two bit-vector operands of equal width.
  (bb.BitVec, bb.BitVec) pair(String op, List<core.Predicate> args) {
    if (args.length != 2) {
      throw _LoweringError('`$op` takes 2 arguments, got ${args.length}');
    }
    final a = bitvec(args[0]);
    final b = bitvec(args[1]);
    if (a.width() != b.width()) {
      throw _LoweringError('`$op` on widths ${a.width()} and ${b.width()}');
    }
    return (a, b);
  }

  Term term(core.Predicate p) {
    final Term t;
    if (p is core.PBool) {
      t = TermBool(bb.Edge.constant(p.value));
    } else if (p is core.PVar && p.name.startsWith('#')) {
      t = TermBv(literal(p.name));
    } else if (p is core.PVar) {
      final i = index[p.name];
      if (i == null) {
        throw _LoweringError('undeclared `${p.name}`');
      }
      t = vars[i].$2.copy();
    } else if (p is core.PNot) {
      t = TermBool(boolean(p.inner).negate());
    } else if (p is core.PAnd || p is core.POr) {
      final List<core.Predicate> parts =
          p is core.PAnd ? p.parts : (p as core.POr).parts;
      final edges = <bb.Edge>[];
      for (final q in parts) {
        edges.add(boolean(q));
      }
      t = TermBool(p is core.PAnd ? aig.andAll(edges) : aig.orAll(edges));
    } else if (p is core.PImplies) {
      t = TermBool(aig.implies(boolean(p.a), boolean(p.b)));
    } else if (p is core.PIff) {
      t = TermBool(aig.xnor(boolean(p.a), boolean(p.b)));
    } else if (p is core.PEq || p is core.PNEq) {
      final (core.Predicate, core.Predicate) ab;
      if (p is core.PEq) {
        ab = (p.a, p.b);
      } else {
        // ignore: unnecessary_cast
        final neq = p as core.PNEq;
        ab = (neq.a, neq.b);
      }
      final ea = term(ab.$1);
      final eb = term(ab.$2);
      final bb.Edge same;
      if (ea is TermBool && eb is TermBool) {
        same = aig.xnor(ea.edge, eb.edge);
      } else if (ea is TermBv && eb is TermBv) {
        if (ea.bits.width() != eb.bits.width()) {
          throw const _LoweringError(
              '`=` on operands of different sorts or widths');
        }
        same = bb.eq(aig, ea.bits, eb.bits);
      } else {
        throw const _LoweringError(
            '`=` on operands of different sorts or widths');
      }
      t = TermBool(p is core.PEq ? same : same.negate());
    } else if (p is core.PIte) {
      final c = boolean(p.c);
      final et = term(p.t);
      final ee = term(p.e);
      if (et is TermBool && ee is TermBool) {
        t = TermBool(aig.mux(c, et.edge, ee.edge));
      } else if (et is TermBv && ee is TermBv) {
        if (et.bits.width() != ee.bits.width()) {
          throw const _LoweringError('`ite` arms of different sorts or widths');
        }
        t = TermBv(bb.ite(aig, c, et.bits, ee.bits));
      } else {
        throw const _LoweringError('`ite` arms of different sorts or widths');
      }
    } else if (p is core.PApply) {
      t = apply(p.f, p.args);
    } else {
      throw _LoweringError(
          'term not supported by the BV tactic: ${debugPredicate(p)}');
    }
    checkSize();
    return t;
  }

  /// Refuse before building a circuit whose estimated size would push
  /// the query past [maxAigNodes].
  void reserve(int estimate) {
    if (aig.numNodes() + estimate > maxAigNodes) {
      throw _LoweringError(
          'bit-blasted circuit exceeds MAX_AIG_NODES ($maxAigNodes)');
    }
  }

  /// Indexed identifiers, `(_ name i…)`, with the operands (if any)
  /// following the indices.
  bb.BitVec indexed(List<core.Predicate> args) {
    if (args.isEmpty || args[0] is! core.PVar) {
      throw const _LoweringError('indexed term other than `(_ bvN w)`');
    }
    final name = (args[0] as core.PVar).name;
    final rest = args.sublist(1);

    BigInt indexOf(core.Predicate p) {
      if (p is core.PInt && p.value >= BigInt.zero) {
        return p.value > _u64max ? _u64max : p.value;
      }
      throw _LoweringError(
          '`(_ $name …)`: index must be a non-negative integer');
    }

    if (name == 'extract' && rest.length == 3) {
      final hi = indexOf(rest[0]);
      final lo = indexOf(rest[1]);
      final a = bitvec(rest[2]);
      if (lo > hi || hi >= BigInt.from(a.width())) {
        throw _LoweringError('`(_ extract $hi $lo)` on a ${a.width()}-bit '
            'vector (needs lo <= hi < width)');
      }
      return bb.extract(a, hi.toInt(), lo.toInt());
    }
    if ((name == 'zero_extend' || name == 'sign_extend') && rest.length == 2) {
      final k = indexOf(rest[0]);
      final a = bitvec(rest[1]);
      _width(BigInt.from(a.width()) + k > _u64max
          ? _u64max
          : BigInt.from(a.width()) + k);
      final kk =
          k > BigInt.from(0x7FFFFFFFFFFFFFFF) ? 0x7FFFFFFFFFFFFFFF : k.toInt();
      return name == 'zero_extend' ? bb.zext(a, kk) : bb.sext(a, kk);
    }
    return indexedLiteral(args);
  }

  Term apply(String f, List<core.Predicate> args) {
    switch (f) {
      case '_':
        return TermBv(indexed(args));
      case 'concat':
        if (args.length != 2) {
          throw _LoweringError(
              '`concat` takes 2 arguments, got ${args.length}');
        }
        final hi = bitvec(args[0]);
        final lo = bitvec(args[1]);
        _width(BigInt.from(hi.width() + lo.width()));
        return TermBv(bb.concat(hi, lo));
      case 'bvudiv':
      case 'bvurem':
      case 'bvsdiv':
      case 'bvsrem':
      case 'bvsmod':
        final (a, b) = pair(f, args);
        reserve(divisionGateEstimate(a.width()));
        final g = aig;
        return TermBv(switch (f) {
          'bvudiv' => bb.udiv(g, a, b),
          'bvurem' => bb.urem(g, a, b),
          'bvsdiv' => bb.sdiv(g, a, b),
          'bvsrem' => bb.srem(g, a, b),
          _ => smod(g, a, b),
        });
      case 'bvnot':
      case 'bvneg':
        if (args.length != 1) {
          throw _LoweringError('`$f` takes 1 argument, got ${args.length}');
        }
        final a = bitvec(args[0]);
        return TermBv(f == 'bvnot' ? bb.not(a) : bb.neg(aig, a));
      case 'bvand':
      case 'bvor':
      case 'bvxor':
      case 'bvadd':
      case 'bvsub':
      case 'bvmul':
        // Left-associative n-ary operators (SMT-LIB 2.6 :left-assoc).
        if (args.length < 2) {
          throw _LoweringError('`$f` takes at least 2 arguments');
        }
        var acc = bitvec(args[0]);
        for (final q in args.sublist(1)) {
          final x = bitvec(q);
          if (x.width() != acc.width()) {
            throw _LoweringError(
                '`$f` on widths ${acc.width()} and ${x.width()}');
          }
          if (f == 'bvmul') {
            reserve(multiplicationGateEstimate(acc.width()));
            reserveWork(multiplicationAndCallEstimate(acc.width()));
          }
          final g = aig;
          acc = switch (f) {
            'bvand' => bb.and(g, acc, x),
            'bvor' => bb.or(g, acc, x),
            'bvxor' => bb.xor(g, acc, x),
            'bvadd' => bb.add(g, acc, x),
            'bvsub' => bb.sub(g, acc, x),
            _ => bb.mul(g, acc, x),
          };
          checkSize();
        }
        return TermBv(acc);
      case 'bvshl':
      case 'bvlshr':
      case 'bvashr':
        final (a, s) = pair(f, args);
        final g = aig;
        return TermBv(switch (f) {
          'bvshl' => bb.shl(g, a, s),
          'bvlshr' => bb.lshr(g, a, s),
          _ => bb.ashr(g, a, s),
        });
      case 'bvult':
      case 'bvule':
      case 'bvugt':
      case 'bvuge':
      case 'bvslt':
      case 'bvsle':
      case 'bvsgt':
      case 'bvsge':
        final (a, b) = pair(f, args);
        final g = aig;
        return TermBool(switch (f) {
          'bvult' => bb.ult(g, a, b),
          'bvule' => bb.ule(g, a, b),
          'bvugt' => bb.ugt(g, a, b),
          'bvuge' => bb.uge(g, a, b),
          'bvslt' => bb.slt(g, a, b),
          'bvsle' => bb.sle(g, a, b),
          'bvsgt' => bb.sgt(g, a, b),
          _ => bb.sge(g, a, b),
        });
      default:
        throw _LoweringError('function `$f` is not supported by the BV tactic');
    }
  }
}

/// Conservative gates per bit² of a restoring divider.
const int _divGatesPerBitSquared = 16;

/// The linear part.
const int _divGatesPerBit = 64;

/// Upper bound on the gates a division-family operation builds at
/// width [w].
///
/// Public for the reference's white-box estimate tests.
int divisionGateEstimate(int w) =>
    _divGatesPerBitSquared * w * w + _divGatesPerBit * w;

/// Upper bound on the gates one `bvmul` builds at width [w].
///
/// Public for the reference's white-box estimate tests.
int multiplicationGateEstimate(int w) {
  const squared = 4;
  const perBit = 2;
  return _satAdd(_satMul(_satMul(squared, w), w), _satMul(perBit, w));
}

/// Upper bound on the gate constructions one `bvmul` makes at width
/// [w].
///
/// Public for the reference's white-box estimate tests.
int multiplicationAndCallEstimate(int w) => _satMul(_satMul(w, w), 10);

int _satMul(int a, int b) {
  if (a == 0 || b == 0) {
    return 0;
  }
  if (a > 0x7FFFFFFFFFFFFFFF ~/ b) {
    return 0x7FFFFFFFFFFFFFFF;
  }
  return a * b;
}

int _satAdd(int a, int b) {
  final s = a + b;
  return s < 0 ? 0x7FFFFFFFFFFFFFFF : s;
}

/// SMT-LIB `bvsmod`: the remainder whose sign follows the
/// **divisor**.
bb.BitVec smod(bb.Aig aig, bb.BitVec s, bb.BitVec t) {
  final negS = s.msb();
  final negT = t.msb();
  final absS = (() {
    final n = bb.neg(aig, s);
    return bb.ite(aig, negS, n, s);
  })();
  final absT = (() {
    final n = bb.neg(aig, t);
    return bb.ite(aig, negT, n, t);
  })();
  final u = bb.urem(aig, absS, absT);
  final negU = bb.neg(aig, u);
  final tMinusU = bb.add(aig, negU, t); // (−u) + t
  final uPlusT = bb.add(aig, u, t);
  final zero = bb.BitVec.constant(s.width(), BigInt.zero);
  final uIsZero = bb.eq(aig, u, zero);
  // Fold the case split from the inside out.
  final sPosTNeg = bb.ite(aig, negT, uPlusT, u); // s ≥ 0
  final sNegT = bb.ite(aig, negT, negU, tMinusU); // s < 0
  final bySign = bb.ite(aig, negS, sNegT, sPosTNeg);
  return bb.ite(aig, uIsZero, zero, bySign);
}

/// Check a width against [maxBvWidth].
int _width(BigInt w) {
  if (w <= BigInt.zero || w > BigInt.from(maxBvWidth)) {
    throw _LoweringError('bit-vector width $w (allowed: 1..=$maxBvWidth)');
  }
  return w.toInt();
}

final BigInt _u64max = (BigInt.one << 64) - BigInt.one;

/// `#b0101` (binary, one bit per digit) or `#x1f` (hex, four bits
/// per digit). Digits are written most significant first.
///
/// Public for the reference's white-box literal tests.
bb.BitVec literal(String text) {
  String bad() => 'malformed bit-vector literal `$text`';
  final int radixBits;
  final String digits;
  if (text.startsWith('#b')) {
    radixBits = 1;
    digits = text.substring(2);
  } else if (text.startsWith('#x')) {
    radixBits = 4;
    digits = text.substring(2);
  } else {
    throw _LoweringError(bad());
  }
  if (digits.isEmpty) {
    throw _LoweringError(bad());
  }
  _width(BigInt.from(digits.length * radixBits));
  final bits = <bool>[];
  for (var i = digits.length - 1; i >= 0; i--) {
    final v = _toDigit(digits.codeUnitAt(i), 1 << radixBits);
    if (v == null) {
      throw _LoweringError(bad());
    }
    for (var k = 0; k < radixBits; k++) {
      bits.add((v >> k) & 1 == 1);
    }
  }
  return bb.BitVec.fromBools(bits);
}

int? _toDigit(int unit, int radix) {
  var v = -1;
  if (unit >= 0x30 && unit <= 0x39) {
    v = unit - 0x30;
  } else if (unit >= 0x61 && unit <= 0x66) {
    v = unit - 0x61 + 10;
  } else if (unit >= 0x41 && unit <= 0x46) {
    v = unit - 0x41 + 10;
  } else {
    return null;
  }
  return v < radix ? v : null;
}

/// `(_ bvN w)`: the decimal constant `N` in `w` bits. `N` must fit
/// in 128 bits and in `w` bits.
///
/// Public for the reference's white-box literal tests.
bb.BitVec indexedLiteral(List<core.Predicate> args) {
  String bad() => 'indexed term other than `(_ bvN w)`';
  if (args.length != 2 || args[0] is! core.PVar || args[1] is! core.PInt) {
    throw _LoweringError(bad());
  }
  final name = (args[0] as core.PVar).name;
  final w = (args[1] as core.PInt).value;
  if (!name.startsWith('bv')) {
    throw _LoweringError(bad());
  }
  final digits = name.substring(2);
  if (digits.isEmpty ||
      !digits.codeUnits.every((c) => c >= 0x30 && c <= 0x39)) {
    throw _LoweringError(bad());
  }
  final value = BigInt.parse(digits);
  if (value > (BigInt.one << 128) - BigInt.one) {
    throw _LoweringError('`(_ $name $w)`: constant beyond 128 bits');
  }
  if (w < BigInt.zero || w > _u64max) {
    throw _LoweringError('bit-vector width $w');
  }
  final width = _width(w);
  if (width < 128 && (value >> width) != BigInt.zero) {
    throw _LoweringError(
        '`(_ $name $width)`: $value does not fit in $width bits');
  }
  return bb.BitVec.constant(width, value);
}
