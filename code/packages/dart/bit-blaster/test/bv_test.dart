/// Port of the reference `bit-blaster` bit-vector suite (4 tests).
library;

import 'package:coding_adventures_bit_blaster/bit_blaster.dart';
import 'package:test/test.dart';

/// Evaluates a bit-vector on one assignment of the AIG's inputs.
int value(Aig aig, BitVec v, List<bool> inputs) {
  var sum = 0;
  for (var i = 0; i < v.bits.length; i++) {
    if (aig.eval(v.bits[i], inputs)) {
      sum += 1 << i;
    }
  }
  return sum;
}

void main() {
  test('constants', () {
    final g = Aig();
    final c = BitVec.constant(4, BigInt.from(6));
    expect(value(g, c, []), equals(6));
    expect(BitVec.constant(130, (BigInt.one << 128) - BigInt.one).bits[129],
        equals(Edge.False));
    expect(BitVec.fromBools([true, false]),
        equals(BitVec.constant(2, BigInt.one)));
    expect(c.msb(), equals(Edge.False));
  });

  test('width mismatch panics', () {
    final g = Aig();
    final a = BitVec.input(g, 3);
    final b = BitVec.input(g, 4);
    expect(
        () => add(g, a, b),
        throwsA(isA<ArgumentError>()
            .having((e) => e.message, 'message', contains('width mismatch'))));
  });

  test('a few values by hand', () {
    final g = Aig();
    final a = BitVec.input(g, 4);
    final b = BitVec.input(g, 4);
    final s = add(g, a, b);
    final d = sub(g, a, b);
    final lt = slt(g, a, b);
    // a = 0b1110 (14 / −2), b = 0b0011 (3)
    const ins = [false, true, true, true, true, true, false, false];
    expect(value(g, s, ins), equals((14 + 3) % 16));
    expect(value(g, d, ins), equals(11));
    expect(g.eval(lt, ins), isTrue, reason: '−2 < 3 signed');
  });

  test('huge constant shifts are total', () {
    const max = 0x7FFFFFFFFFFFFFFF; // the reference's usize::MAX
    final g = Aig();
    final a = BitVec.input(g, 4);
    expect(shlConst(a, max), equals(BitVec.constant(4, BigInt.zero)));
    expect(lshrConst(a, max), equals(BitVec.constant(4, BigInt.zero)));
    expect(
        ashrConst(a, max).bits, equals([a.msb(), a.msb(), a.msb(), a.msb()]));
  });
}
