/// Is the encoding faithful? 16 tests.
///
/// The whole pipeline the way a proof uses it: term → bit-blast →
/// AIG → Tseitin → CNF → cdcl-sat → model / UNSAT + DRAT, compared
/// against direct reference semantics. Value (SAT + model equals
/// reference), uniqueness (output-differs is UNSAT, certified on a
/// stride), and AIG simulation agreement.
library;

import 'dart:io';

import 'package:coding_adventures_bit_blaster/bit_blaster.dart';
import 'package:coding_adventures_cdcl_sat/cdcl_sat.dart' as sat;
import 'package:coding_adventures_drat_check/drat_check.dart' as kernel;
import 'package:test/test.dart';

import 'oracle.dart';

// ---------------------------------------------------------------------------
// Reference semantics (SMT-LIB QF_BV), written from the definitions.
// ---------------------------------------------------------------------------

BigInt shlRef(BigInt a, BigInt s, int w) =>
    s >= BigInt.from(w) ? BigInt.zero : (a << s.toInt()) & mask(w);

BigInt lshrRef(BigInt a, BigInt s, int w) =>
    s >= BigInt.from(w) ? BigInt.zero : a >> s.toInt();

BigInt ashrRef(BigInt a, BigInt s, int w) {
  // An arithmetic shift by ≥ w−1 is all sign bits.
  final k = s < BigInt.from(w - 1) ? s.toInt() : w - 1;
  return fromSigned(signed(a, w) >> k, w);
}

BigInt udivRef(BigInt a, BigInt b, int w) =>
    b == BigInt.zero ? mask(w) : a ~/ b; // SMT-LIB: a / 0 = all ones

BigInt uremRef(BigInt a, BigInt b) =>
    b == BigInt.zero ? a : a.remainder(b); // SMT-LIB: a mod 0 = a

BigInt sdivRef(BigInt a, BigInt b, int w) {
  final sa = signed(a, w), sb = signed(b, w);
  if (sb == BigInt.zero) {
    // SMT-LIB: bvsdiv s 0 = −1 if s ≥ 0, 1 if s < 0.
    return sa < BigInt.zero ? BigInt.one : mask(w);
  }
  return fromSigned(sa ~/ sb, w); // wraps: −2^(w−1) / −1 = −2^(w−1)
}

BigInt sremRef(BigInt a, BigInt b, int w) {
  final sa = signed(a, w), sb = signed(b, w);
  if (sb == BigInt.zero) {
    return a;
  }
  return fromSigned(sa.remainder(sb), w);
}

// ---------------------------------------------------------------------------
// The harness.
// ---------------------------------------------------------------------------

/// How hard to check one operator.
class Effort {
  const Effort(
      {required this.exhaustiveBits,
      required this.sample,
      required this.certifyStride});

  /// Checks every assignment when the input space has at most this
  /// many bits; otherwise a deterministic sample of [sample]
  /// assignments.
  final int exhaustiveBits;
  final int sample;

  /// Certifies uniqueness with a DRAT proof on every
  /// [certifyStride]-th assignment (1 = every one, 0 = none).
  final int certifyStride;
}

/// All assignments of variables with the given widths (mixed radix),
/// or a sample that always contains the corner values.
List<List<BigInt>> assignments(List<int> widths, Effort effort, Rng rng) {
  final totalBits = widths.reduce((x, y) => x + y);
  if (totalBits <= effort.exhaustiveBits) {
    final out = <List<BigInt>>[];
    for (var code = BigInt.zero;
        code < (BigInt.one << totalBits);
        code += BigInt.one) {
      var rest = code;
      final vals = <BigInt>[];
      for (final w in widths) {
        vals.add(rest & mask(w));
        rest >>= w;
      }
      out.add(vals);
    }
    return out;
  }
  List<BigInt> corners(int w) => [
        BigInt.zero,
        BigInt.one,
        BigInt.two,
        mask(w),
        mask(w) - BigInt.one,
        BigInt.one << (w - 1),
        (BigInt.one << (w - 1)) - BigInt.one,
        BigInt.from(w),
        BigInt.from(w) - BigInt.one,
      ];
  final out = <List<BigInt>>[];
  for (final c in corners(widths[0])) {
    for (final d in corners(widths.last)) {
      final vals = [for (final w in widths) rng.nextU128() & mask(w)];
      vals[0] = c & mask(widths[0]);
      vals[vals.length - 1] = d & mask(widths.last);
      out.add(vals);
    }
  }
  while (out.length < effort.sample) {
    out.add([
      for (final w in widths)
        ((rng.nextU128() << 64) | rng.nextU128()) & mask(w)
    ]);
  }
  return out;
}

/// Statistics a test run reports.
class AuditStats {
  int assignments = 0;
  int certified = 0;

  void add(AuditStats o) {
    assignments += o.assignments;
    certified += o.certified;
  }

  @override
  String toString() => 'Stats($assignments assignments, $certified certified)';
}

sat.Cnf cloneCnf(sat.Cnf cnf) => sat.Cnf(
    numVars: cnf.numVars,
    clauses: [for (final c in cnf.clauses) List<sat.Lit>.of(c)]);

/// Encodes [outs] (and every input bit, so unused inputs still get a
/// variable) and returns the CNF with the literals of outputs and
/// inputs.
(sat.Cnf, List<sat.Lit>, List<sat.Lit>) encode(Aig g, List<Edge> outs) {
  final cnf = sat.Cnf.empty(0);
  final t = Tseitin();
  final sink = CnfSink(cnf);
  final outLits = [for (final e in outs) t.lit(g, e, sink)];
  final inLits = [
    for (var i = 0; i < g.numInputs(); i++) t.lit(g, g.inputEdge(i)!, sink)
  ];
  return (cnf, outLits, inLits);
}

/// The input literals fixed to the bits of [vals].
List<sat.Lit> fixing(
    List<sat.Lit> inLits, List<int> widths, List<BigInt> vals) {
  final lits = <sat.Lit>[];
  var k = 0;
  for (var j = 0; j < widths.length; j++) {
    final w = widths[j], v = vals[j];
    for (var i = 0; i < w; i++) {
      final l = inLits[k];
      lits.add(((v >> i) & BigInt.one) == BigInt.one ? l : l.negate());
      k += 1;
    }
  }
  return lits;
}

bool litValue(List<bool> model, sat.Lit l) =>
    model[l.variable.index] != l.isNegated();

/// Checks one circuit against its reference on the chosen
/// assignments.
///
/// [build] receives the AIG and one fresh `BitVec` per entry of
/// [widths] and returns the output bits (a Boolean result is one
/// bit).
AuditStats checkOp(
    String name,
    List<int> widths,
    Effort effort,
    List<Edge> Function(Aig, List<BitVec>) build,
    BigInt Function(List<BigInt>) reference) {
  final g = Aig();
  final vars = [for (final w in widths) BitVec.input(g, w)];
  final outs = build(g, vars);
  final (cnf, outLits, inLits) = encode(g, outs);

  // One incremental solver for the assumption-based checks, with a
  // selector per assignment to switch on that assignment's "output
  // differs" clause.
  final solver = sat.Solver.fromCnf(cnf);
  final rng =
      Rng(0x5EED0000 ^ (name.length << 8) ^ widths.reduce((x, y) => x + y));
  final stats = AuditStats();

  final all = assignments(widths, effort, rng);
  for (var n = 0; n < all.length; n++) {
    final vals = all[n];
    final want = reference(vals);
    expect(outs.length >= 128 || (want >> outs.length) == BigInt.zero, isTrue,
        reason: '$name: reference wider than the circuit');
    final fixed = fixing(inLits, widths, vals);

    // 1. Value: SAT, outputs equal the reference.
    expect(solver.solveWithAssumptions(fixed), equals(sat.SolveResult.Sat),
        reason: '$name $widths $vals: not SAT');
    final model = solver.model();
    expect(cnf.isSatisfiedBy(model), isTrue,
        reason: '$name: model does not satisfy the CNF');
    var got = BigInt.zero;
    for (var i = 0; i < outLits.length; i++) {
      if (litValue(model, outLits[i])) {
        got += BigInt.one << i;
      }
    }
    expect(got, equals(want),
        reason:
            '$name $widths inputs $vals: CNF output $got != reference $want');
    // …and the AIG simulation agrees with the CNF (F1 ↔ F2).
    final bools = <bool>[];
    for (var j = 0; j < vals.length; j++) {
      for (var i = 0; i < widths[j]; i++) {
        bools.add(((vals[j] >> i) & BigInt.one) == BigInt.one);
      }
    }
    var sim = BigInt.zero;
    for (var i = 0; i < outs.length; i++) {
      if (g.eval(outs[i], bools)) {
        sim += BigInt.one << i;
      }
    }
    expect(sim, equals(want),
        reason: '$name $widths $vals: AIG simulation != reference');

    // 2. Uniqueness: "some output bit differs from the reference" is
    // UNSAT.
    final differs = <sat.Lit>[];
    for (var i = 0; i < outLits.length; i++) {
      final l = outLits[i];
      differs.add(((want >> i) & BigInt.one) == BigInt.one ? l.negate() : l);
    }
    final selector = solver.newVar();
    solver.addClause([selector.negative(), ...differs]);
    final assumptions = [...fixed, selector.positive()];
    expect(
        solver.solveWithAssumptions(assumptions), equals(sat.SolveResult.Unsat),
        reason: '$name $widths $vals: a second, different output is possible');
    solver.addClause([selector.negative()]); // retire the selector

    // Certified uniqueness: a fresh proof-logging solver, checked by
    // the kernel.
    if (effort.certifyStride != 0 && n % effort.certifyStride == 0) {
      final c = cloneCnf(cnf);
      for (final l in fixed) {
        c.addClause([l]);
      }
      c.addClause(differs);
      final s = sat.Solver.fromCnfWithProof(c);
      expect(s.solve(), equals(sat.SolveResult.Unsat),
          reason: '$name: certified run not UNSAT');
      final proof = s.proof()!.toDratText();
      try {
        kernel.checkDrat(sat.writeDimacs(c), proof);
      } on kernel.Rejection catch (e) {
        fail('$name $widths $vals: kernel rejected the proof: $e');
      }
      stats.certified += 1;
    }
    stats.assignments += 1;
  }
  return stats;
}

// ---------------------------------------------------------------------------
// The operator catalogue.
// ---------------------------------------------------------------------------

typedef Build = List<Edge> Function(Aig, List<BitVec>);
typedef Ref2 = BigInt Function(List<BigInt>, int);

List<Edge> bits(BitVec v) => v.bits;

List<Edge> one(Edge e) => [e];

/// Binary operators on two `w`-bit operands.
List<(String, Build, Ref2)> binaryOps() => [
      ('and', (g, v) => bits(and(g, v[0], v[1])), (x, _) => x[0] & x[1]),
      ('or', (g, v) => bits(or(g, v[0], v[1])), (x, _) => x[0] | x[1]),
      ('xor', (g, v) => bits(xor(g, v[0], v[1])), (x, _) => x[0] ^ x[1]),
      (
        'add',
        (g, v) => bits(add(g, v[0], v[1])),
        (x, w) => (x[0] + x[1]) & mask(w)
      ),
      (
        'sub',
        (g, v) => bits(sub(g, v[0], v[1])),
        (x, w) => (x[0] - x[1]) & mask(w)
      ),
      (
        'mul',
        (g, v) => bits(mul(g, v[0], v[1])),
        (x, w) => (x[0] * x[1]) & mask(w)
      ),
      (
        'shl',
        (g, v) => bits(shl(g, v[0], v[1])),
        (x, w) => shlRef(x[0], x[1], w)
      ),
      (
        'lshr',
        (g, v) => bits(lshr(g, v[0], v[1])),
        (x, w) => lshrRef(x[0], x[1], w)
      ),
      (
        'ashr',
        (g, v) => bits(ashr(g, v[0], v[1])),
        (x, w) => ashrRef(x[0], x[1], w)
      ),
      (
        'udiv',
        (g, v) => bits(udiv(g, v[0], v[1])),
        (x, w) => udivRef(x[0], x[1], w)
      ),
      (
        'urem',
        (g, v) => bits(urem(g, v[0], v[1])),
        (x, _) => uremRef(x[0], x[1])
      ),
      (
        'sdiv',
        (g, v) => bits(sdiv(g, v[0], v[1])),
        (x, w) => sdivRef(x[0], x[1], w)
      ),
      (
        'srem',
        (g, v) => bits(srem(g, v[0], v[1])),
        (x, w) => sremRef(x[0], x[1], w)
      ),
      (
        'eq',
        (g, v) => one(eq(g, v[0], v[1])),
        (x, _) => x[0] == x[1] ? BigInt.one : BigInt.zero
      ),
      (
        'ult',
        (g, v) => one(ult(g, v[0], v[1])),
        (x, _) => x[0] < x[1] ? BigInt.one : BigInt.zero
      ),
      (
        'ule',
        (g, v) => one(ule(g, v[0], v[1])),
        (x, _) => x[0] <= x[1] ? BigInt.one : BigInt.zero
      ),
      (
        'ugt',
        (g, v) => one(ugt(g, v[0], v[1])),
        (x, _) => x[0] > x[1] ? BigInt.one : BigInt.zero
      ),
      (
        'uge',
        (g, v) => one(uge(g, v[0], v[1])),
        (x, _) => x[0] >= x[1] ? BigInt.one : BigInt.zero
      ),
      (
        'slt',
        (g, v) => one(slt(g, v[0], v[1])),
        (x, w) => signed(x[0], w) < signed(x[1], w) ? BigInt.one : BigInt.zero
      ),
      (
        'sle',
        (g, v) => one(sle(g, v[0], v[1])),
        (x, w) => signed(x[0], w) <= signed(x[1], w) ? BigInt.one : BigInt.zero
      ),
      (
        'sgt',
        (g, v) => one(sgt(g, v[0], v[1])),
        (x, w) => signed(x[0], w) > signed(x[1], w) ? BigInt.one : BigInt.zero
      ),
      (
        'sge',
        (g, v) => one(sge(g, v[0], v[1])),
        (x, w) => signed(x[0], w) >= signed(x[1], w) ? BigInt.one : BigInt.zero
      ),
      (
        'concat',
        (g, v) => bits(concat(v[0], v[1])),
        (x, w) => (x[0] << w) | x[1]
      ),
    ];

/// Unary operators on one `w`-bit operand.
List<(String, Build, Ref2)> unaryOps() => [
      ('not', (g, v) => bits(not(v[0])), (x, w) => ~x[0] & mask(w)),
      ('neg', (g, v) => bits(neg(g, v[0])), (x, w) => (-x[0]) & mask(w)),
      ('zext3', (g, v) => bits(zext(v[0], 3)), (x, _) => x[0]),
      (
        'sext3',
        (g, v) => bits(sext(v[0], 3)),
        (x, w) => fromSigned(signed(x[0], w), w + 3)
      ),
      ('zext0', (g, v) => bits(zext(v[0], 0)), (x, _) => x[0]),
      ('sext0', (g, v) => bits(sext(v[0], 0)), (x, _) => x[0]),
    ];

Effort effortFor(int w) {
  switch (w) {
    case <= 3:
      return Effort(exhaustiveBits: 2 * w, sample: 0, certifyStride: 1);
    case 4:
      return const Effort(exhaustiveBits: 8, sample: 0, certifyStride: 3);
    case 5 || 6:
      return const Effort(exhaustiveBits: 12, sample: 0, certifyStride: 211);
    case 7:
      return const Effort(exhaustiveBits: 0, sample: 600, certifyStride: 40);
    default:
      return const Effort(exhaustiveBits: 0, sample: 600, certifyStride: 50);
  }
}

/// Runs a catalogue at the given widths; returns total stats.
AuditStats runCatalogue(int first, int last) {
  final total = AuditStats();
  for (var w = first; w <= last; w++) {
    for (final (name, build, reference) in binaryOps()) {
      total.add(
          checkOp(name, [w, w], effortFor(w), build, (x) => reference(x, w)));
      // concat of unequal widths too.
      if (name == 'concat' && w > 1) {
        total.add(checkOp('concat-uneven', [w - 1, w], effortFor(w), build,
            (x) => (x[0] << w) | x[1]));
      }
    }
    for (final (name, build, reference) in unaryOps()) {
      total
          .add(checkOp(name, [w], effortFor(w), build, (x) => reference(x, w)));
    }
  }
  return total;
}

void main() {
  test('every operator widths 1 to 4 exhaustively with certified uniqueness',
      () {
    final t = runCatalogue(1, 4);
    stderr.writeln('widths 1..=4: ${t.assignments} assignments solved, '
        '${t.certified} proofs certified');
    expect(t.assignments > 8000 && t.certified > 4000, isTrue, reason: '$t');
  }, timeout: const Timeout(Duration(minutes: 20)));

  test('every operator widths 5 to 6 exhaustively', () {
    final t = runCatalogue(5, 6);
    stderr.writeln('widths 5..=6: ${t.assignments} assignments solved, '
        '${t.certified} proofs certified');
    expect(t.assignments > 120000, isTrue, reason: '$t');
  }, timeout: const Timeout(Duration(minutes: 30)));

  test('every operator widths 7 and 8 on corners and samples', () {
    final t = runCatalogue(7, 8);
    stderr.writeln('widths 7..=8: ${t.assignments} assignments solved, '
        '${t.certified} proofs certified');
    expect(t.assignments > 36000 - 1 && t.certified > 800, isTrue,
        reason: '$t');
  }, timeout: const Timeout(Duration(minutes: 30)));

  test('ite every assignment', () {
    for (var w = 1; w <= 4; w++) {
      final e = Effort(
          exhaustiveBits: 1 + 2 * w, sample: 0, certifyStride: w <= 3 ? 1 : 5);
      checkOp('ite', [1, w, w], e, (g, v) {
        final c = v[0].bits[0];
        return bits(ite(g, c, v[1], v[2]));
      }, (x) => x[0] == BigInt.one ? x[1] : x[2]);
      // ite whose condition is itself computed (a < b).
      checkOp('ite(ult)', [w, w, w],
          Effort(exhaustiveBits: 3 * w, sample: 0, certifyStride: 0), (g, v) {
        final c = ult(g, v[0], v[1]);
        return bits(ite(g, c, v[1], v[2]));
      }, (x) => x[0] < x[1] ? x[1] : x[2]);
    }
  }, timeout: const Timeout(Duration(minutes: 20)));

  test('extract every slice', () {
    for (var w = 1; w <= 6; w++) {
      for (var lo = 0; lo < w; lo++) {
        for (var hi = lo; hi < w; hi++) {
          checkOp(
              'extract',
              [w],
              const Effort(exhaustiveBits: 6, sample: 0, certifyStride: 7),
              (g, v) => bits(extract(v[0], hi, lo)),
              (x) => (x[0] >> lo) & mask(hi - lo + 1));
        }
      }
    }
  }, timeout: const Timeout(Duration(minutes: 20)));

  test('constant shifts every amount', () {
    for (var w = 1; w <= 6; w++) {
      for (var k = 0; k <= w + 2; k++) {
        const e = Effort(exhaustiveBits: 6, sample: 0, certifyStride: 9);
        checkOp('shl_const', [w], e, (g, v) => bits(shlConst(v[0], k)),
            (x) => shlRef(x[0], BigInt.from(k), w));
        checkOp('lshr_const', [w], e, (g, v) => bits(lshrConst(v[0], k)),
            (x) => lshrRef(x[0], BigInt.from(k), w));
        checkOp('ashr_const', [w], e, (g, v) => bits(ashrConst(v[0], k)),
            (x) => ashrRef(x[0], BigInt.from(k), w));
      }
    }
  }, timeout: const Timeout(Duration(minutes: 20)));

  test('operations against constants', () {
    // A constant operand folds in the AIG; the folded circuit must
    // still be faithful (this is where simplification bugs would
    // show).
    for (var w = 2; w <= 4; w++) {
      for (var c = BigInt.zero; c < (BigInt.one << w); c += BigInt.one) {
        final e = Effort(exhaustiveBits: w, sample: 0, certifyStride: 0);
        checkOp(
            'add-const',
            [w],
            e,
            (g, v) => bits(add(g, v[0], BitVec.constant(w, c))),
            (x) => (x[0] + c) & mask(w));
        checkOp(
            'mul-const',
            [w],
            e,
            (g, v) => bits(mul(g, v[0], BitVec.constant(w, c))),
            (x) => (x[0] * c) & mask(w));
        checkOp(
            'shl-const-amount-bv',
            [w],
            e,
            (g, v) => bits(shl(g, v[0], BitVec.constant(w, c))),
            (x) => shlRef(x[0], c, w));
        checkOp(
            'shl-const-value',
            [w],
            e,
            (g, v) => bits(shl(g, BitVec.constant(w, c), v[0])),
            (x) => shlRef(c, x[0], w));
        checkOp(
            'udiv-const',
            [w],
            e,
            (g, v) => bits(udiv(g, v[0], BitVec.constant(w, c))),
            (x) => udivRef(x[0], c, w));
        checkOp(
            'sdiv-const',
            [w],
            e,
            (g, v) => bits(sdiv(g, BitVec.constant(w, c), v[0])),
            (x) => sdivRef(c, x[0], w));
        checkOp(
            'slt-const',
            [w],
            e,
            (g, v) => one(slt(g, v[0], BitVec.constant(w, c))),
            (x) => signed(x[0], w) < signed(c, w) ? BigInt.one : BigInt.zero);
      }
    }
  }, timeout: const Timeout(Duration(minutes: 20)));

  test('terms of depth two sampled', () {
    final (count, stats) = runDepthTwo(25);
    stderr.writeln('depth-2 sample: $count (term, width) pairs, '
        '${stats.assignments} assignments, ${stats.certified} proofs');
    expect(count > 3000 && stats.assignments > 100000, isTrue);
  }, timeout: const Timeout(Duration(minutes: 30)));

  test(
    'every term of depth two at widths two and three',
    () {
      final (count, stats) = runDepthTwo(1);
      stderr.writeln(
          'depth-2 trees: $count (term, width) pairs, ${stats.assignments} '
          'assignments, ${stats.certified} proofs certified');
      expect(count, equals(2 * depthTwo().length));
    },
    skip: 'exhaustive tier, ~5 minutes unoptimised in the reference',
    timeout: const Timeout(Duration(minutes: 120)),
  );

  test('comparison and ite trees', () {
    final cmps = <(
      String,
      Edge Function(Aig, BitVec, BitVec),
      bool Function(BigInt, BigInt, int)
    )>[
      ('eq', eq, (a, b, _) => a == b),
      ('ult', ult, (a, b, _) => a < b),
      ('ule', ule, (a, b, _) => a <= b),
      ('ugt', ugt, (a, b, _) => a > b),
      ('uge', uge, (a, b, _) => a >= b),
      ('slt', slt, (a, b, w) => signed(a, w) < signed(b, w)),
      ('sle', sle, (a, b, w) => signed(a, w) <= signed(b, w)),
      ('sgt', sgt, (a, b, w) => signed(a, w) > signed(b, w)),
      ('sge', sge, (a, b, w) => signed(a, w) >= signed(b, w)),
    ];
    final d1 = depthOne();
    const w = 3;
    const e = Effort(exhaustiveBits: 2 * w, sample: 0, certifyStride: 0);
    var n = 0;
    for (final (name, f, r) in cmps) {
      for (var i = 0; i < d1.length; i++) {
        for (var j = 0; j < d1.length; j++) {
          // Thin the 9 × 50 × 50 product on the second axis only so
          // the test stays quick while every comparison meets every
          // shape.
          if ((i + j) % 3 != 0) {
            continue;
          }
          final a2 = d1[i], b2 = d1[j];
          checkOp(name, [w, w], e, (g, v) {
            final (x, y) = (a2.build(g, v), b2.build(g, v));
            return one(f(g, x, y));
          },
              (x) => r(a2.eval(x, w), b2.eval(x, w), w)
                  ? BigInt.one
                  : BigInt.zero);
          n += 1;
        }
      }
      // ite(cmp(x, y), t1, t2) for a sample of branch pairs.
      for (var i = 0; i < d1.length; i += 3) {
        for (var j = 0; j < d1.length; j += 5) {
          final a2 = d1[i], b2 = d1[j];
          checkOp(name, [w, w], e, (g, v) {
            final c = f(g, v[0], v[1]);
            final (t, el) = (a2.build(g, v), b2.build(g, v));
            return bits(ite(g, c, t, el));
          }, (x) => r(x[0], x[1], w) ? a2.eval(x, w) : b2.eval(x, w));
          n += 1;
        }
      }
    }
    stderr.writeln('comparison/ite trees checked: $n');
    expect(n > 5000, isTrue);
  }, timeout: const Timeout(Duration(minutes: 30)));

  test('identities are proved with certified proofs', () {
    for (final w in [1, 2, 3, 4, 6, 8, 16]) {
      final all = [w, w];
      prove(all, (g, v) => (add(g, v[0], v[1]), add(g, v[1], v[0]))); // a+b
      prove(
          all, (g, v) => (xor(g, v[0], v[0]), BitVec.constant(w, BigInt.zero)));
      prove(all, (g, v) {
        final one = BitVec.constant(w, BigInt.one);
        return (shl(g, v[0], one), add(g, v[0], v[0])); // a<<1 = a+a
      });
      prove(all, (g, v) {
        final nb = neg(g, v[1]);
        return (sub(g, v[0], v[1]), add(g, v[0], nb)); // a−b = a+(−b)
      });
      prove(all, (g, v) {
        final (o, a) = (or(g, v[0], v[1]), and(g, v[0], v[1]));
        return (add(g, o, a), add(g, v[0], v[1])); // (a|b)+(a&b) = a+b
      });
      prove(all, (g, v) {
        final (o, a) = (or(g, v[0], v[1]), and(g, v[0], v[1]));
        return (xor(g, v[0], v[1]), sub(g, o, a));
      });
      prove(
          all,
          (g, v) => (
                not(and(g, v[0], v[1])),
                or(g, not(v[0]), not(v[1]))
              )); // De Morgan
      prove(all, (g, v) {
        final n = neg(g, v[0]);
        return (neg(g, n), v[0].copy()); // −(−a) = a
      });
      prove(all, (g, v) {
        final n = not(v[0]);
        final m = BitVec.constant(w, BigInt.one);
        return (neg(g, v[0]), add(g, n, m)); // −a = ¬a+1
      });
      prove(all, (g, v) {
        final o = or(g, v[0], v[1]);
        return (and(g, v[0], o), v[0].copy()); // absorption
      });
      // ite / comparison identities
      prove(all, (g, v) {
        final c = ult(g, v[0], v[1]);
        final m = ite(g, c, v[0], v[1]);
        final c2 = ule(g, v[0], v[1]);
        final m2 = ite(g, c2, v[0], v[1]);
        return (m, m2); // min via < equals min via ≤
      });
      prove(all, (g, v) {
        // slt(a,b) = ult(a ^ MSB, b ^ MSB)
        final msb = BitVec.constant(w, BigInt.one << (w - 1));
        final (x, y) = (xor(g, v[0], msb), xor(g, v[1], msb));
        final l = slt(g, v[0], v[1]);
        final r = ult(g, x, y);
        return (BitVec(bits: [l]), BitVec(bits: [r]));
      });
      prove(all, (g, v) {
        // ult(a,b) = ¬uge(a,b)
        final (l, r) = (ult(g, v[0], v[1]), uge(g, v[0], v[1]));
        return (BitVec(bits: [l]), BitVec(bits: [r.negate()]));
      });
      prove(all, (g, v) {
        // sext to 2w preserves signed order
        final (x, y) = (sext(v[0], w), sext(v[1], w));
        final (l, r) = (slt(g, v[0], v[1]), slt(g, x, y));
        return (BitVec(bits: [l]), BitVec(bits: [r]));
      });
      // extract/concat round trip (needs w ≥ 2 to split)
      if (w >= 2) {
        final k = w ~/ 2;
        prove(all, (g, v) {
          final hi = extract(v[0], w - 1, k);
          final lo = extract(v[0], k - 1, 0);
          return (concat(hi, lo), v[0].copy());
        });
      }
      // shifts: lshr(shl(a,1),1) = a & 0111…
      if (w >= 2) {
        prove(all, (g, v) {
          final one = BitVec.constant(w, BigInt.one);
          final s = shl(g, v[0], one);
          final l = lshr(g, s, one);
          final m = BitVec.constant(w, mask(w - 1));
          return (l, and(g, v[0], m));
        });
      }
      // ashr by w−1 is the sign smeared
      prove(all, (g, v) {
        final s = BitVec.constant(w, BigInt.from(w) - BigInt.one);
        final a = ashr(g, v[0], s);
        return (a, BitVec(bits: List.filled(w, v[0].msb())));
      });
    }
    // Multiplication identities, where the miters stay small.
    for (final w in [1, 2, 3, 4, 5]) {
      final all = [w, w];
      prove(all,
          (g, v) => (mul(g, v[0], v[1]), mul(g, v[1], v[0]))); // commutative
      prove(all, (g, v) {
        final two = BitVec.constant(w, BigInt.two);
        return (mul(g, v[0], two), add(g, v[0], v[0]));
      });
      if (w <= 3) {
        prove([w, w, w], (g, v) {
          // distributivity: a(b+c) = ab+ac
          final s = add(g, v[1], v[2]);
          final (ab, ac) = (mul(g, v[0], v[1]), mul(g, v[0], v[2]));
          return (mul(g, v[0], s), add(g, ab, ac));
        });
      }
    }
    // Division: a = (a/b)·b + a mod b, for every b (incl. 0).
    for (final w in [1, 2, 3, 4]) {
      prove([w, w], (g, v) {
        final (q, r) = (udiv(g, v[0], v[1]), urem(g, v[0], v[1]));
        final qb = mul(g, q, v[1]);
        return (add(g, qb, r), v[0].copy());
      });
      prove([w, w], (g, v) {
        final (q, r) = (sdiv(g, v[0], v[1]), srem(g, v[0], v[1]));
        final qb = mul(g, q, v[1]);
        return (add(g, qb, r), v[0].copy());
      });
      // a mod b < b for b ≠ 0, as a bit-vector identity on a flag.
      prove([w, w], (g, v) {
        final r = urem(g, v[0], v[1]);
        final lt = ult(g, r, v[1]);
        final zero = eq(g, v[1], BitVec.constant(w, BigInt.zero));
        final ok = g.or(lt, zero);
        return (BitVec(bits: [ok]), BitVec(bits: [Edge.True]));
      });
    }
  }, timeout: const Timeout(Duration(minutes: 30)));

  test('non identities yield real counterexamples', () {
    const w = 4;
    final two = [w, w];
    refute(two, (g, v) => (add(g, v[0], v[1]), sub(g, v[0], v[1])),
        (x) => (x[0] + x[1]) & mask(w), (x) => (x[0] - x[1]) & mask(w));
    refute(two, (g, v) => (sub(g, v[0], v[1]), sub(g, v[1], v[0])),
        (x) => (x[0] - x[1]) & mask(w), (x) => (x[1] - x[0]) & mask(w));
    refute(two, (g, v) => (mul(g, v[0], v[1]), add(g, v[0], v[1])),
        (x) => (x[0] * x[1]) & mask(w), (x) => (x[0] + x[1]) & mask(w));
    refute(two, (g, v) {
      final one = BitVec.constant(w, BigInt.one);
      return (shl(g, v[0], one), v[0].copy());
    }, (x) => (x[0] << 1) & mask(w), (x) => x[0]);
    refute(two, (g, v) {
      final q = udiv(g, v[0], v[1]);
      return (mul(g, q, v[1]), v[0].copy());
    }, (x) => (udivRef(x[0], x[1], w) * x[1]) & mask(w), (x) => x[0]);
    refute(two, (g, v) {
      final (l, r) = (slt(g, v[0], v[1]), ult(g, v[0], v[1]));
      return (BitVec(bits: [l]), BitVec(bits: [r]));
    }, (x) => signed(x[0], w) < signed(x[1], w) ? BigInt.one : BigInt.zero,
        (x) => x[0] < x[1] ? BigInt.one : BigInt.zero);
    refute(two, (g, v) => (ashr(g, v[0], v[1]), lshr(g, v[0], v[1])),
        (x) => ashrRef(x[0], x[1], w), (x) => lshrRef(x[0], x[1], w));
    refute(two, (g, v) => (and(g, v[0], v[1]), or(g, v[0], v[1])),
        (x) => x[0] & x[1], (x) => x[0] | x[1]);
    refute(two, (g, v) => (sdiv(g, v[0], v[1]), udiv(g, v[0], v[1])),
        (x) => sdivRef(x[0], x[1], w), (x) => udivRef(x[0], x[1], w));
    refute(two, (g, v) => (srem(g, v[0], v[1]), urem(g, v[0], v[1])),
        (x) => sremRef(x[0], x[1], w), (x) => uremRef(x[0], x[1]));
    // Off-by-one in the identity itself: −a = ¬a, not ¬a + 1.
    refute(two, (g, v) => (neg(g, v[0]), not(v[0])), (x) => (-x[0]) & mask(w),
        (x) => ~x[0] & mask(w));
    // a+b = b+a is true but a+b = b+a+1 is not.
    refute(two, (g, v) {
      final s = add(g, v[1], v[0]);
      return (add(g, v[0], v[1]), add(g, s, BitVec.constant(w, BigInt.one)));
    }, (x) => (x[0] + x[1]) & mask(w),
        (x) => (x[0] + x[1] + BigInt.one) & mask(w));
    // Width 1 corner.
    refute([1, 1], (g, v) {
      final (l, r) = (slt(g, v[0], v[1]), ult(g, v[0], v[1]));
      return (BitVec(bits: [l]), BitVec(bits: [r]));
    }, (x) => signed(x[0], 1) < signed(x[1], 1) ? BigInt.one : BigInt.zero,
        (x) => x[0] < x[1] ? BigInt.one : BigInt.zero);
  }, timeout: const Timeout(Duration(minutes: 20)));

  test('structural hashing never changes a function', () {
    // Builds the same random circuit twice: once un-shared, once
    // with sharing; all outputs must agree on every input. The
    // un-shared oracle evaluates the gate list directly.
    final rng = Rng(0xFA17F001);
    for (var round = 0; round < 300; round++) {
      final nInputs = 2 + u64mod(rng.next(), 5);
      final g = Aig();
      final pool = <Edge>[for (var i = 0; i < nInputs; i++) g.input()];
      pool.add(Edge.True);
      pool.add(Edge.False);
      // gate list: (kind, a_idx, a_neg, b_idx, b_neg, s_idx).
      final recipe = <(int, int, bool, int, bool, int)>[];
      for (var i = 0, n = u64mod(rng.next(), 40); i < n; i++) {
        final len = pool.length;
        final ai = u64mod(rng.next(), len);
        final bi = u64mod(rng.next(), len);
        final si = u64mod(rng.next(), len);
        final an = rng.next() & 1 == 1, bn = rng.next() & 1 == 1;
        final kind = u64mod(rng.next(), 5);
        final (a, b, s) = (
          an ? pool[ai].negate() : pool[ai],
          bn ? pool[bi].negate() : pool[bi],
          pool[si]
        );
        final Edge e;
        switch (kind) {
          case 0:
            e = g.and(a, b);
          case 1:
            e = g.or(a, b);
          case 2:
            e = g.xor(a, b);
          case 3:
            e = g.xnor(a, b);
          default:
            e = g.mux(s, a, b);
        }
        pool.add(e);
        recipe.add((kind, ai, an, bi, bn, si));
      }
      for (var bits = 0; bits < 1 << nInputs; bits++) {
        final assignment = [
          for (var i = 0; i < nInputs; i++) bits >> i & 1 == 1
        ];
        // Oracle: evaluate the recipe on plain bools.
        final vals = [...assignment, true, false];
        for (final (kind, ai, an, bi, bn, si) in recipe) {
          final (a, b, s) = (vals[ai] != an, vals[bi] != bn, vals[si]);
          vals.add(switch (kind) {
            0 => a && b,
            1 => a || b,
            2 => a ^ b,
            3 => a == b,
            _ => s ? a : b,
          });
        }
        for (var i = 0; i < pool.length; i++) {
          expect(g.eval(pool[i], assignment), equals(vals[i]),
              reason: 'round $round node $i inputs ${bits.toRadixString(2)}');
        }
      }
    }
  }, timeout: const Timeout(Duration(minutes: 20)));

  test('tseitin encodes each node functionally', () {
    // F2 directly on random AIGs: with the inputs fixed, the CNF has
    // exactly one model over its variables (counted by exhaustion of
    // the gate variables), and every node variable equals its
    // simulated value.
    final rng = Rng(0x75317531);
    for (var round = 0; round < 120; round++) {
      final nInputs = 1 + u64mod(rng.next(), 4);
      final g = Aig();
      final pool = <Edge>[for (var i = 0; i < nInputs; i++) g.input()];
      for (var i = 0, n = u64mod(rng.next(), 6); i < n; i++) {
        var (a, b) = (
          pool[u64mod(rng.next(), pool.length)],
          pool[u64mod(rng.next(), pool.length)]
        );
        if (rng.next() & 1 == 1) {
          a = a.negate();
        }
        if (rng.next() & 1 == 1) {
          b = b.negate();
        }
        pool.add(g.and(a, b));
      }
      pool.add(Edge.False);
      final cnf = sat.Cnf.empty(0);
      final t = Tseitin();
      final sink = CnfSink(cnf);
      final lits = [for (final e in pool) t.lit(g, e, sink)];
      expect(cnf.numVars <= 16, isTrue, reason: 'keep the brute force small');
      var models = 0;
      for (var code = 0; code < 1 << cnf.numVars; code++) {
        final m = [for (var i = 0; i < cnf.numVars; i++) code >> i & 1 == 1];
        if (!cnf.isSatisfiedBy(m)) {
          continue;
        }
        models += 1;
        final inputs = [
          for (var i = 0; i < nInputs; i++)
            m[t.nodeVar(g.inputEdge(i)!.node())!.index]
        ];
        for (var i = 0; i < pool.length; i++) {
          expect(litValue(m, lits[i]), equals(g.eval(pool[i], inputs)),
              reason: 'gate variable disagrees with the circuit');
        }
      }
      // One model per input assignment, no more: functional.
      expect(models, equals(1 << nInputs),
          reason: 'extra or missing extensions');
    }
  }, timeout: const Timeout(Duration(minutes: 20)));

  test('incremental encoding equals one shot', () {
    // Encodes a circuit piece by piece into one solver (BMC style)
    // and in one go into a CNF; both must give the same outputs for
    // every input.
    final g = Aig();
    final a = BitVec.input(g, 4);
    final b = BitVec.input(g, 4);
    final sum = add(g, a, b);
    final prod = mul(g, a, b);
    final solver = sat.Solver();
    final inc = Tseitin();
    final sink = SolverSink(solver);
    final sumLits = [for (final e in sum.bits) inc.lit(g, e, sink)];
    final inLits = [
      for (var i = 0; i < 8; i++) inc.lit(g, g.inputEdge(i)!, sink)
    ];
    // Only now, after solving once, encode the product.
    expect(solver.solve(), equals(sat.SolveResult.Sat));
    final prodLits = [for (final e in prod.bits) inc.lit(g, e, sink)];
    for (var x = BigInt.zero; x < BigInt.from(16); x += BigInt.one) {
      for (var y = BigInt.zero; y < BigInt.from(16); y += BigInt.one) {
        final fixed = fixing(inLits, [4, 4], [x, y]);
        expect(solver.solveWithAssumptions(fixed), equals(sat.SolveResult.Sat));
        final m = solver.model();
        var s = BigInt.zero, p = BigInt.zero;
        for (var i = 0; i < sumLits.length; i++) {
          if (litValue(m, sumLits[i])) {
            s += BigInt.one << i;
          }
        }
        for (var i = 0; i < prodLits.length; i++) {
          if (litValue(m, prodLits[i])) {
            p += BigInt.one << i;
          }
        }
        expect((s, p),
            equals(((x + y) & BigInt.from(15), (x * y) & BigInt.from(15))));
      }
    }
  }, timeout: const Timeout(Duration(minutes: 20)));

  test('width zero and bad extract are refused clearly', () {
    expect(() {
      final g = Aig();
      final a = BitVec.input(g, 0);
      final b = BitVec.input(g, 0);
      slt(g, a, b);
    }, throwsA(isA<StateError>()));
    expect(() {
      final g = Aig();
      final a = BitVec.input(g, 4);
      extract(a, 4, 0);
    }, throwsA(isA<RangeError>()));
  });
}

// ---------------------------------------------------------------------------
// Composite terms.
// ---------------------------------------------------------------------------

enum Bin {
  and,
  or,
  xor,
  add,
  sub,
  mul,
  shl,
  lshr,
  ashr,
  udiv,
  urem,
  sdiv,
  srem,
}

const bins = [
  Bin.and,
  Bin.or,
  Bin.xor,
  Bin.add,
  Bin.sub,
  Bin.mul,
  Bin.shl,
  Bin.lshr,
  Bin.ashr,
  Bin.udiv,
  Bin.urem,
  Bin.sdiv,
  Bin.srem,
];

sealed class Term {
  const Term();
}

final class TermVar extends Term {
  const TermVar(this.i);

  final int i;
}

final class TermNot extends Term {
  const TermNot(this.a);

  final Term a;
}

final class TermNeg extends Term {
  const TermNeg(this.a);

  final Term a;
}

final class TermBin extends Term {
  const TermBin(this.op, this.a, this.b);

  final Bin op;
  final Term a;
  final Term b;
}

extension TermOps on Term {
  BitVec build(Aig g, List<BitVec> vars) {
    final self = this;
    if (self is TermVar) {
      return vars[self.i].copy();
    }
    if (self is TermNot) {
      return not(self.a.build(g, vars));
    }
    if (self is TermNeg) {
      final a = self.a.build(g, vars);
      return neg(g, a);
    }
    if (self is TermBin) {
      final a = self.a.build(g, vars);
      final b = self.b.build(g, vars);
      return switch (self.op) {
        Bin.and => and(g, a, b),
        Bin.or => or(g, a, b),
        Bin.xor => xor(g, a, b),
        Bin.add => add(g, a, b),
        Bin.sub => sub(g, a, b),
        Bin.mul => mul(g, a, b),
        Bin.shl => shl(g, a, b),
        Bin.lshr => lshr(g, a, b),
        Bin.ashr => ashr(g, a, b),
        Bin.udiv => udiv(g, a, b),
        Bin.urem => urem(g, a, b),
        Bin.sdiv => sdiv(g, a, b),
        Bin.srem => srem(g, a, b),
      };
    }
    throw StateError('unreachable');
  }

  BigInt eval(List<BigInt> vals, int w) {
    final self = this;
    if (self is TermVar) {
      return vals[self.i];
    }
    if (self is TermNot) {
      return ~self.a.eval(vals, w) & mask(w);
    }
    if (self is TermNeg) {
      return (-self.a.eval(vals, w)) & mask(w);
    }
    if (self is TermBin) {
      final a = self.a.eval(vals, w);
      final b = self.b.eval(vals, w);
      return switch (self.op) {
        Bin.and => a & b,
        Bin.or => a | b,
        Bin.xor => a ^ b,
        Bin.add => (a + b) & mask(w),
        Bin.sub => (a - b) & mask(w),
        Bin.mul => (a * b) & mask(w),
        Bin.shl => shlRef(a, b, w),
        Bin.lshr => lshrRef(a, b, w),
        Bin.ashr => ashrRef(a, b, w),
        Bin.udiv => udivRef(a, b, w),
        Bin.urem => uremRef(a, b),
        Bin.sdiv => sdivRef(a, b, w),
        Bin.srem => sremRef(a, b, w),
      };
    }
    throw StateError('unreachable');
  }
}

/// Every term of depth ≤ 1 over variables `x`, `y` (depth 0 = a
/// variable).
List<Term> depthOne() {
  const leaves = [TermVar(0), TermVar(1)];
  final out = <Term>[...leaves];
  for (final l in leaves) {
    out.add(TermNot(l));
    out.add(TermNeg(l));
  }
  for (final op in bins) {
    for (final a in leaves) {
      for (final b in leaves) {
        out.add(TermBin(op, a, b));
      }
    }
  }
  return out;
}

/// Every term of depth ≤ 2: a unary or binary operator over depth ≤
/// 1 terms.
List<Term> depthTwo() {
  final d1 = depthOne();
  final out = <Term>[...d1];
  for (final t in d1) {
    out.add(TermNot(t));
    out.add(TermNeg(t));
  }
  for (final op in bins) {
    for (final a in d1) {
      for (final b in d1) {
        out.add(TermBin(op, a, b));
      }
    }
  }
  return out;
}

/// Every `stride`-th term of depth ≤ 2 (stride 1 = all 43 906), at
/// widths 2 and 3, every assignment each.
(int, AuditStats) runDepthTwo(int stride) {
  final all = depthTwo();
  final terms = [for (var i = 0; i < all.length; i += stride) all[i]];
  final stats = AuditStats();
  var count = 0;
  for (final w in [2, 3]) {
    for (var n = 0; n < terms.length; n++) {
      final t = terms[n];
      // Certify a thin deterministic slice of the assignments; the
      // selector-based UNSAT check runs on every assignment.
      final stride = n % 97 == 0 ? 5 : 0;
      final e = Effort(exhaustiveBits: 2 * w, sample: 0, certifyStride: stride);
      stats.add(checkOp(
          '$t', [w, w], e, (g, v) => bits(t.build(g, v)), (x) => t.eval(x, w)));
      count += 1;
    }
  }
  return (count, stats);
}

// ---------------------------------------------------------------------------
// Equivalence queries.
// ---------------------------------------------------------------------------

const int _maxInt64 = 0x7FFFFFFFFFFFFFFF;

/// Decides `lhs == rhs` for all inputs by solving the miter. Null
/// means UNSAT with a kernel-accepted proof; otherwise the SAT
/// model's input values, one per variable.
List<BigInt>? miter(
    List<int> widths, (BitVec, BitVec) Function(Aig, List<BitVec>) build) {
  final g = Aig();
  final vars = [for (final w in widths) BitVec.input(g, w)];
  final (l, r) = build(g, vars);
  final same = eq(g, l, r);
  final cnf = sat.Cnf.empty(0);
  final t = Tseitin();
  final sink = CnfSink(cnf);
  t.assertTrue(g, same.negate(), sink);
  // Encode every input too so a model assigns each of them.
  for (var i = 0; i < g.numInputs(); i++) {
    t.lit(g, g.inputEdge(i)!, sink);
  }
  final s = sat.Solver.fromCnfWithProof(cnf);
  switch (s.solve()) {
    case sat.SolveResult.Unsat:
      final proof = s.proof()!.toDratText();
      try {
        kernel.checkDratWithLimits(
            sat.writeDimacs(cnf), proof, kernel.Limits(maxWork: _maxInt64));
      } on kernel.Rejection catch (e) {
        fail("kernel rejects the identity's proof: $e");
      }
      return null;
    case sat.SolveResult.Sat:
      final model = s.model().toList();
      var k = 0;
      final out = <BigInt>[];
      for (final v in vars) {
        var x = BigInt.zero;
        for (var i = 0; i < v.width(); i++) {
          final variable = t.nodeVar(g.inputEdge(k)!.node())!.index;
          if (model[variable]) {
            x |= BigInt.one << i;
          }
          k += 1;
        }
        out.add(x);
      }
      return out;
    case sat.SolveResult.Unknown:
      throw StateError('no budget was set, Unknown is impossible');
  }
}

void prove(
    List<int> widths, (BitVec, BitVec) Function(Aig, List<BitVec>) build) {
  final cex = miter(widths, build);
  if (cex != null) {
    fail('the identity has a counterexample $cex at widths $widths');
  }
}

/// The identity must fail; the solver's model must really violate it
/// under the reference semantics.
void refute(
    List<int> widths,
    (BitVec, BitVec) Function(Aig, List<BitVec>) build,
    BigInt Function(List<BigInt>) lhs,
    BigInt Function(List<BigInt>) rhs) {
  final cex = miter(widths, build);
  if (cex == null) {
    fail("a non-identity was 'proved' at widths $widths: "
        'UNSOUND ENCODING');
  } else {
    expect(lhs(cex), isNot(equals(rhs(cex))),
        reason: 'model $cex is not a real counterexample');
  }
}
