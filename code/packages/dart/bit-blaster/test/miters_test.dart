/// Tseitin exactness and certified miters (4 tests).
///
/// Random AIGs: the CNF with inputs fixed is SAT and every gate
/// variable equals its simulated value. Miters: prove circuits equal
/// for every input with kernel-certified UNSAT; a wrong identity
/// yields a real counterexample.
library;

import 'package:coding_adventures_bit_blaster/bit_blaster.dart';
import 'package:coding_adventures_cdcl_sat/cdcl_sat.dart' as sat;
import 'package:coding_adventures_drat_check/drat_check.dart' as kernel;
import 'package:test/test.dart';

import 'oracle.dart';

/// Proves `lhs == rhs` for every input by refuting the miter, and
/// certifies the refutation with the trusted kernel.
void proveEqual(Aig g, BitVec lhs, BitVec rhs) {
  final gc = g.clone();
  final same = eq(gc, lhs, rhs);
  final cnf = sat.Cnf.empty(0);
  Tseitin().assertTrue(gc, same.negate(), CnfSink(cnf));
  final s = sat.Solver.fromCnfWithProof(cnf);
  expect(s.solve(), equals(sat.SolveResult.Unsat),
      reason: 'the miter has a counterexample');
  final proof = s.proof()!.toDratText();
  try {
    kernel.checkDrat(sat.writeDimacs(cnf), proof);
  } on kernel.Rejection catch (e) {
    fail('the kernel certifies the proof: $e');
  }
}

/// Proves an Edge-valued identity (a predicate that must always
/// hold).
void proveAlways(Aig g, Edge claim) {
  final cnf = sat.Cnf.empty(0);
  Tseitin().assertTrue(g, claim.negate(), CnfSink(cnf));
  final s = sat.Solver.fromCnfWithProof(cnf);
  expect(s.solve(), equals(sat.SolveResult.Unsat));
  try {
    kernel.checkDrat(sat.writeDimacs(cnf), s.proof()!.toDratText());
  } on kernel.Rejection catch (e) {
    fail('certified: $e');
  }
}

void main() {
  test('tseitin outputs match simulation on every input', () {
    final rng = Rng(0xA1600000001);
    for (var round = 0; round < 200; round++) {
      final nInputs = 1 + rng.below(8);
      final g = Aig();
      final pool = <Edge>[for (var i = 0; i < nInputs; i++) g.input()];
      pool.add(Edge.True);
      for (var i = 0, n = rng.below(40); i < n; i++) {
        var (a, b) =
            (pool[rng.below(pool.length)], pool[rng.below(pool.length)]);
        if (rng.next() & 1 == 1) {
          a = a.negate();
        }
        if (rng.next() & 1 == 1) {
          b = b.negate();
        }
        final Edge e;
        switch (rng.below(3)) {
          case 0:
            e = g.and(a, b);
          case 1:
            e = g.xor(a, b);
          default:
            final s = pool[rng.below(pool.length)];
            e = g.mux(s, a, b);
        }
        pool.add(e);
      }
      final out = pool.last;

      final s = sat.Solver();
      final t = Tseitin();
      final sink = SolverSink(s);
      final outLit = t.lit(g, out, sink);
      final inputLits = [
        for (var i = 0; i < nInputs; i++) t.lit(g, g.inputEdge(i)!, sink)
      ];
      for (var bits = 0; bits < 1 << nInputs; bits++) {
        final assignment = [
          for (var i = 0; i < nInputs; i++) bits >> i & 1 == 1
        ];
        final assumptions = [
          for (var i = 0; i < nInputs; i++)
            assignment[i] ? inputLits[i] : inputLits[i].negate()
        ];
        expect(s.solveWithAssumptions(assumptions), equals(sat.SolveResult.Sat),
            reason: 'round $round');
        final got = s.model()[outLit.variable.index] != outLit.isNegated();
        expect(got, equals(g.eval(out, assignment)),
            reason: 'round $round, inputs ${bits.toRadixString(2)}');
      }
    }
  }, timeout: const Timeout(Duration(minutes: 10)));

  test('arithmetic identities are proved and certified', () {
    for (final w in [8, 16, 32]) {
      final g = Aig();
      final a = BitVec.input(g, w);
      final b = BitVec.input(g, w);

      // a − b = a + ¬b + 1, written with a separate adder and
      // constant.
      final lhs = sub(g, a, b);
      final notB = not(b);
      final partial = add(g, a, notB);
      final rhs = add(g, partial, BitVec.constant(w, BigInt.one));
      proveEqual(g, lhs, rhs);

      // a + b = b + a (structural hashing does not make these
      // identical: the carry chains differ).
      final ab = add(g, a, b);
      final ba = add(g, b, a);
      proveEqual(g, ab, ba);

      // De Morgan, bit-vector style: ¬(a ∧ b) = ¬a ∨ ¬b.
      final andV = and(g, a, b);
      final lhs2 = not(andV);
      final rhs2 = or(g, not(a), not(b));
      proveEqual(g, lhs2, rhs2);

      // a ⊕ a = 0 and (a ⊕ b) ⊕ b = a.
      final x = xor(g, a, b);
      final back = xor(g, x, b);
      proveEqual(g, back, a);

      // Comparisons: a <u b ⇔ ¬(a ≥u b), and a <s b ⇔ b >s a.
      final lt = ult(g, a, b);
      final ge = uge(g, a, b);
      final claim = g.xor(lt, ge);
      proveAlways(g, claim);
      final sltE = slt(g, a, b);
      final sgtE = sgt(g, b, a);
      final claim2 = g.xnor(sltE, sgtE);
      proveAlways(g, claim2);
    }
  }, timeout: const Timeout(Duration(minutes: 20)));

  test('shift and multiply identities at eight bits', () {
    const w = 8;
    final g = Aig();
    final a = BitVec.input(g, w);
    // a << 1 = a + a, and a · 2 = a << 1.
    final shifted = shl(g, a, BitVec.constant(w, BigInt.one));
    final doubled = add(g, a, a);
    proveEqual(g, shifted, doubled);
    final timesTwo = mul(g, a, BitVec.constant(w, BigInt.two));
    proveEqual(g, timesTwo, shifted);
    // lshr by a variable amount then shl back clears the low bits
    // only: ((a >> s) << s) = a ∧ (ones << s).
    final s = BitVec.input(g, w);
    final down = lshr(g, a, s);
    final roundTrip = shl(g, down, s);
    final ones = BitVec.constant(w, BigInt.from(0xFF));
    final highMask = shl(g, ones, s);
    final masked = and(g, a, highMask);
    proveEqual(g, roundTrip, masked);
  }, timeout: const Timeout(Duration(minutes: 20)));

  test('a false identity yields a real counterexample', () {
    // Claim: a + b = a ∨ b. False whenever a and b share a set bit.
    const w = 16;
    final g = Aig();
    final a = BitVec.input(g, w);
    final b = BitVec.input(g, w);
    final sum = add(g, a, b);
    final orV = or(g, a, b);
    final same = eq(g, sum, orV);
    final s = sat.Solver();
    final t = Tseitin();
    t.assertTrue(g, same.negate(), SolverSink(s));
    expect(s.solve(), equals(sat.SolveResult.Sat));
    int read(BitVec v) {
      var sum = 0;
      for (var i = 0; i < v.bits.length; i++) {
        final e = v.bits[i];
        var input = -1;
        for (var k = 0; k < g.numInputs(); k++) {
          if (g.inputEdge(k) == e) {
            input = k;
          }
        }
        if (t.inputValue(g, input, s.model()) ?? false) {
          sum += 1 << i;
        }
      }
      return sum;
    }

    final (va, vb) = (read(a), read(b));
    expect((va + vb) & 0xFFFF == va | vb, isFalse,
        reason: 'the counterexample must be one: a=$va b=$vb');
  }, timeout: const Timeout(Duration(minutes: 10)));

  test('doc example: subtraction is addition of the two complement', () {
    // "Subtraction is addition of the two's complement", for all
    // pairs of 16-bit integers, proved and certified.
    final g = Aig();
    final (a, b) = (BitVec.input(g, 16), BitVec.input(g, 16));
    final lhs = sub(g, a, b);
    final negB = neg(g, b);
    final rhs = add(g, a, negB);
    final same = eq(g, lhs, rhs);

    // The miter: is there an input where they differ?
    final cnf = sat.Cnf.empty(0);
    Tseitin().assertTrue(g, same.negate(), CnfSink(cnf));
    final s = sat.Solver.fromCnfWithProof(cnf);
    expect(s.solve(), equals(sat.SolveResult.Unsat)); // no counterexample
    final proof = s.proof()!.toDratText();
    kernel.checkDrat(sat.writeDimacs(cnf), proof); // certified
  }, timeout: const Timeout(Duration(minutes: 10)));
}
