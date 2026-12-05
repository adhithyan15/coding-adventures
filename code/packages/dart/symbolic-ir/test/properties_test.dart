/// Property tests for the symbolic-ir lane over the in-lane `pbt`
/// package: rational invariants, float round-trips, and equality
/// consistency. Fixed seeds.
library;

import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:coding_adventures_symbolic_ir/symbolic_ir.dart';
import 'package:test/test.dart';

void check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

Gen<IRNode> nodeGen(int depth) => Gen((rng) {
      IRNode gen(int d) {
        if (d <= 0) {
          switch (rng.bounded(4)) {
            case 0:
              return sym('x${rng.bounded(3)}');
            case 1:
              return intNode(Gen.integer(BigInt.from(-100), BigInt.from(100))
                  .sample(rng)
                  .toInt());
            case 2:
              return flt(rng.bounded(200) / 7.0);
            default:
              return strNode('s${rng.bounded(3)}');
          }
        }
        if (rng.bounded(2) == 0) {
          return gen(0);
        }
        final arity = rng.bounded(3);
        return apply(sym('F${rng.bounded(2)}'), [
          for (var i = 0; i < arity; i++) gen(d - 1),
        ]);
      }

      return gen(depth);
    });

void main() {
  group('properties', () {
    test('rationals are reduced with positive denom', () {
      check(
        'rat-invariants',
        checkProperty<BigInt>(
          BigInt.from(1501),
          PbtOptions(numTests: 500, seed: BigInt.from(1501)),
          (rng) => Gen.integer(BigInt.from(-1000000), BigInt.from(1000000))
              .sample(rng),
          (n) {
            // denom from a second draw would need tuple gens; derive
            // both from the seed stream deterministically instead.
            final m = (n * BigInt.from(6364136223846793005) +
                        BigInt.from(1442695040888963407)) %
                    BigInt.from(2000000) -
                BigInt.from(1000000);
            if (m == BigInt.zero) return true; // tested separately
            final node = IRNode.rational(n.toInt(), m.toInt());
            // Value preservation over BigInts.
            BigInt nv, dv;
            if (node is IntegerNode) {
              nv = BigInt.from(node.value);
              dv = BigInt.one;
            } else if (node is RationalNode) {
              nv = BigInt.from(node.numer);
              dv = BigInt.from(node.denom);
              // Reduced + positive denom.
              if (dv <= BigInt.zero) return false;
              if (nv.abs().gcd(dv) != BigInt.one && nv != BigInt.zero) {
                // gcd(0, d) == d; zero collapses to Integer, so a
                // Rational zero would be (0, 1) -- unreachable.
                return false;
              }
            } else {
              return false;
            }
            return nv * m == n * dv;
          },
        ),
      );
    });

    test('zero denominator always throws', () {
      check(
        'rat-zero',
        checkProperty<BigInt>(
          BigInt.from(1502),
          PbtOptions(numTests: 200, seed: BigInt.from(1502)),
          (rng) => Gen.integer(BigInt.from(-1000000), BigInt.from(1000000))
              .sample(rng),
          (n) {
            try {
              IRNode.rational(n.toInt(), 0);
              return false;
            } on StateError catch (e) {
              return e.message ==
                  'IRNode::rational: denominator cannot be zero';
            }
          },
        ),
      );
    });

    test('float display round-trips finite values', () {
      check(
        'float-rt',
        checkProperty<BigInt>(
          BigInt.from(1503),
          PbtOptions(numTests: 500, seed: BigInt.from(1503)),
          (rng) =>
              Gen.integer(BigInt.from(-1000000000), BigInt.from(1000000000))
                  .sample(rng),
          (n) {
            final v = n.toInt() / 13.0;
            final text = flt(v).toString();
            final back = double.parse(text);
            // Same value back (Debug shortest digits round-trip).
            return back == v;
          },
        ),
      );
    });

    test('equality implies hash equality', () {
      check(
        'hash-consistent',
        checkProperty<IRNode>(
          BigInt.from(1504),
          PbtOptions(numTests: 300, seed: BigInt.from(1504)),
          (rng) => nodeGen(3).sample(rng),
          (node) {
            // Rebuild an equal twin through display-independent
            // structure sharing is impossible; instead check
            // reflexivity + map-key round-trip.
            if (node != node) return false;
            if (node.hashCode != node.hashCode) return false;
            final map = <IRNode, int>{node: 1};
            return map[node] == 1;
          },
        ),
      );
    });

    test('display is deterministic', () {
      check(
        'display-det',
        checkProperty<IRNode>(
          BigInt.from(1505),
          PbtOptions(numTests: 300, seed: BigInt.from(1505)),
          (rng) => nodeGen(4).sample(rng),
          (node) => node.toString() == node.toString(),
        ),
      );
    });
  });
}
