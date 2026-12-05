/// Port of the reference `bit-blaster` AIG suite (6 tests).
library;

import 'package:coding_adventures_bit_blaster/bit_blaster.dart';
import 'package:test/test.dart';

void main() {
  test('constants and packing', () {
    expect(Edge.False.negate(), equals(Edge.True));
    expect(Edge.True.isConstant() && Edge.True.isComplemented(), isTrue);
    expect(Edge.constant(true), equals(Edge.True));
    expect(Edge.constant(false), equals(Edge.False));
    final g = Aig();
    final a = g.input();
    expect(a.node(), equals(1));
    expect(!a.isConstant(), isTrue);
    expect(g.node(1), equals(const NodeInput(0)));
    expect(g.node(0), equals(const NodeFalse()));
    expect(g.inputEdge(0), equals(a));
    expect(g.inputEdge(1), isNull);
  });

  test('and simplifications', () {
    final g = Aig();
    final a = g.input();
    final b = g.input();
    expect(g.and(a, Edge.False), equals(Edge.False));
    expect(g.and(Edge.True, a), equals(a));
    expect(g.and(a, a), equals(a));
    expect(g.and(a, a.negate()), equals(Edge.False));
    expect(g.numAnds(), equals(0));
    final ab = g.and(a, b);
    expect(g.and(b, a), equals(ab)); // structural hashing
    expect(g.numAnds(), equals(1));
    expect(g.numAndCalls(), equals(6),
        reason: 'every call counts, hashed or simplified');
    expect(g.node(ab.node()), equals(NodeAnd(a, b)));
    expect(g.numNodes(), equals(4));
    expect(g.numInputs(), equals(2));
  });

  test('derived gates truth tables', () {
    final g = Aig();
    final a = g.input();
    final b = g.input();
    final s = g.input();
    final gates = [
      g.or(a, b),
      g.xor(a, b),
      g.xnor(a, b),
      g.implies(a, b),
      g.mux(s, a, b)
    ];
    expect(g.mux(s, a, a), equals(a));
    for (var bits = 0; bits < 8; bits++) {
      final va = bits & 1 == 1, vb = bits & 2 == 2, vs = bits & 4 == 4;
      final ins = [va, vb, vs];
      expect(g.eval(gates[0], ins), equals(va || vb));
      expect(g.eval(gates[1], ins), equals(va != vb));
      expect(g.eval(gates[2], ins), equals(va == vb));
      expect(g.eval(gates[3], ins), equals(!va || vb));
      expect(g.eval(gates[4], ins), equals(vs ? va : vb));
    }
  });

  test('many input gates', () {
    final g = Aig();
    final xs = [for (var i = 0; i < 4; i++) g.input()];
    final all = g.andAll(xs);
    final any = g.orAll(xs);
    expect(g.andAll([]), equals(Edge.True));
    expect(g.orAll([]), equals(Edge.False));
    for (var bits = 0; bits < 16; bits++) {
      final ins = [for (var i = 0; i < 4; i++) bits >> i & 1 == 1];
      expect(g.eval(all, ins), equals(bits == 15));
      expect(g.eval(any, ins), equals(bits != 0));
    }
  });

  test('simulation is bit parallel', () {
    final g = Aig();
    final a = g.input();
    final b = g.input();
    final x = g.xor(a, b);
    final values = g.simulate([0xC, 0xA]);
    expect(edgeValue(values, x) & 0xF, equals(0x6));
    expect(edgeValue(values, x.negate()) & 0xF, equals(0x9));
  });

  test('simulate needs every input', () {
    final g = Aig();
    g.input();
    expect(
        () => g.simulate([]),
        throwsA(isA<ArgumentError>().having((e) => e.message, 'message',
            contains('one input word per input'))));
  });
}
