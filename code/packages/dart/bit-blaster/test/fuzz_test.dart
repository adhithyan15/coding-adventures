/// Fuzz campaign for `coding_adventures_bit_blaster`, using the
/// in-lane `fuzz` package: hostile byte strings decode into random
/// circuit recipes (gates, bit-vector ops, extracts) driving AIG
/// construction, evaluation against a plain-bool oracle, Tseitin
/// encoding, and solving. Only [ArgumentError], [RangeError] and
/// [StateError] (the documented width/range refusals) ever escape;
/// every verdict is deterministic. Fixed seed, so the campaign
/// reproduces exactly.
library;

import 'dart:typed_data';

import 'package:coding_adventures_bit_blaster/bit_blaster.dart';
import 'package:coding_adventures_cdcl_sat/cdcl_sat.dart' as sat;
import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:test/test.dart';

FuzzOutcome _target(Uint8List input, CoverageBitmap cov) {
  try {
    if (input.length < 8) {
      return const OutcomePass();
    }
    final nInputs = 1 + (input[0] % 4);
    final g = Aig();
    final pool = <Edge>[for (var i = 0; i < nInputs; i++) g.input()];
    pool.add(Edge.True);
    pool.add(Edge.False);
    // Mirror oracle on plain bools, kept in lockstep with the pool.
    var k = 1;
    int nextByte() => input[k++ % input.length];
    final recipe = <(int, int, bool, int, bool, int)>[];
    for (var i = 0, n = 1 + (nextByte() % 12); i < n; i++) {
      final len = pool.length;
      final ai = nextByte() % len;
      final bi = nextByte() % len;
      final si = nextByte() % len;
      final an = nextByte() & 1 == 1;
      final bn = nextByte() & 1 == 1;
      final kind = nextByte() % 6;
      final a = an ? pool[ai].negate() : pool[ai];
      final b = bn ? pool[bi].negate() : pool[bi];
      final s = pool[si];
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
        case 4:
          e = g.mux(s, a, b);
        default:
          // Bit-vector op over a slice of the pool as inputs.
          final w = 1 + (nextByte() % 4);
          final va =
              BitVec(bits: [for (var j = 0; j < w; j++) pool[(ai + j) % len]]);
          final vb =
              BitVec(bits: [for (var j = 0; j < w; j++) pool[(bi + j) % len]]);
          final r = _bvOp(g, va, vb, nextByte());
          e = r.bits[nextByte() % r.bits.length];
      }
      pool.add(e);
      recipe.add((kind, ai, an, bi, bn, si));
    }
    cov.recordEdge(pool.length % 32);

    // Evaluate every pool edge on every input assignment against the
    // oracle (skipping recipes with bit-vector steps, whose oracle
    // is checked separately below).
    final hasBv = recipe.any((r) => r.$1 == 5);
    if (!hasBv) {
      for (var bits = 0; bits < 1 << nInputs; bits++) {
        final assignment = [
          for (var i = 0; i < nInputs; i++) bits >> i & 1 == 1
        ];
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
          if (g.eval(pool[i], assignment) != vals[i]) {
            return const OutcomeCrash('model-divergence', ['eval-oracle']);
          }
        }
      }
    }
    cov.recordEdge(hasBv ? 40 : 41);

    // Encode the last edge and check the solver agrees with
    // simulation under every assignment.
    final out = pool.last;
    final solver = sat.Solver();
    final t = Tseitin();
    final sink = SolverSink(solver);
    final outLit = t.lit(g, out, sink);
    final inLits = [
      for (var i = 0; i < nInputs; i++) t.lit(g, g.inputEdge(i)!, sink)
    ];
    for (var bits = 0; bits < 1 << nInputs; bits++) {
      final assignment = [for (var i = 0; i < nInputs; i++) bits >> i & 1 == 1];
      final assumptions = [
        for (var i = 0; i < nInputs; i++)
          assignment[i] ? inLits[i] : inLits[i].negate()
      ];
      if (solver.solveWithAssumptions(assumptions) != sat.SolveResult.Sat) {
        return const OutcomeCrash('model-divergence', ['encode-unsat']);
      }
      final m = solver.model();
      final got = m[outLit.variable.index] != outLit.isNegated();
      if (got != g.eval(out, assignment)) {
        return const OutcomeCrash('model-divergence', ['solve-simulation']);
      }
    }
    cov.recordEdge(50 + (g.numAnds() % 8));
    return const OutcomePass();
  } on ArgumentError {
    // Documented width/range refusals (RangeError is an
    // ArgumentError).
    return const OutcomePass();
  } on StateError {
    return const OutcomePass(); // documented empty-vector refusal
  } catch (e) {
    return OutcomeCrash(e.runtimeType.toString(), ['fuzz-target']);
  }
}

/// One of the bit-vector operations, selected by a byte.
BitVec _bvOp(Aig g, BitVec a, BitVec b, int which) {
  switch (which % 16) {
    case 0:
      return and(g, a, b);
    case 1:
      return or(g, a, b);
    case 2:
      return xor(g, a, b);
    case 3:
      return add(g, a, b);
    case 4:
      return sub(g, a, b);
    case 5:
      return mul(g, a, b);
    case 6:
      return shl(g, a, b);
    case 7:
      return lshr(g, a, b);
    case 8:
      return ashr(g, a, b);
    case 9:
      return udiv(g, a, b);
    case 10:
      return urem(g, a, b);
    case 11:
      return ite(g, a.bits[0], a, b);
    case 12:
      return concat(a, b);
    case 13:
      return zext(a, 1);
    case 14:
      return not(a);
    default:
      return neg(g, a);
  }
}

List<Uint8List> get _corpus => [
      Uint8List(0),
      Uint8List.fromList(List<int>.filled(16, 0x00)),
      Uint8List.fromList(List<int>.filled(32, 0xff)),
      Uint8List.fromList(List<int>.generate(48, (i) => (i * 7 + 3) & 0xff)),
    ];

/// Runs the campaign over [_corpus] with [_target].
///
/// The committed test uses the defaults (2,000 iterations, seed
/// 627); longer ad-hoc runs import this file and pass bigger budgets.
FuzzReport runCampaign({int maxIterations = 2000, BigInt? seed}) => fuzzTarget(
      _corpus,
      FuzzOptions(
          maxIterations: maxIterations,
          maxInputLen: 128,
          seed: seed ?? BigInt.from(627)),
      _target,
    );

void main() {
  group('fuzz campaign', () {
    test('bounded run: eval and solve agree, only documented errors', () {
      final report = runCampaign();
      expect(report.crashes, isEmpty,
          reason: report.crashes
              .map((c) =>
                  '${c.signature} ${c.kind} ${c.frames} input=${c.minimalInput}')
              .join('; '));
      expect(report.iterations, greaterThan(100));
      expect(report.totalEdges, greaterThan(5));
    });
  });
}
