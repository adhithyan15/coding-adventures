/// Edge cases the reference suite does not pin: value semantics,
/// clone independence, gate-call structure, width-0 corners, sink
/// behavior, and the u64 remainder helper.
library;

import 'package:coding_adventures_bit_blaster/bit_blaster.dart';
import 'package:coding_adventures_cdcl_sat/cdcl_sat.dart' as sat;
import 'package:test/test.dart';

import 'oracle.dart' show u64mod;

void main() {
  group('value semantics', () {
    test('edges order hash and print', () {
      expect(Edge.False.compareTo(Edge.True) < 0, isTrue);
      expect(Edge.True.compareTo(Edge.True), equals(0));
      expect(Edge.False.hashCode, equals(Edge.False.hashCode));
      expect('${Edge.False} ${Edge.True}', equals('Edge(0) Edge(1)'));
      final g = Aig();
      final a = g.input();
      expect(a.negate().negate(), equals(a));
      expect(a == 'not an edge', isFalse);
    });

    test('nodes compare by value', () {
      const f = NodeFalse();
      expect(f, equals(const NodeFalse()));
      expect(f.hashCode, equals(const NodeFalse().hashCode));
      expect(const NodeInput(2), equals(const NodeInput(2)));
      expect(const NodeInput(2).hashCode, equals(const NodeInput(2).hashCode));
      expect(const NodeInput(2), isNot(equals(const NodeInput(3))));
      expect(NodeAnd(Edge.False, Edge.True),
          equals(NodeAnd(Edge.False, Edge.True)));
      expect(NodeAnd(Edge.False, Edge.True).hashCode,
          equals(NodeAnd(Edge.False, Edge.True).hashCode));
      expect(f, isNot(equals(const NodeInput(0))));
    });

    test('bitvecs compare and copy', () {
      final a = BitVec.fromBools([true, false]);
      expect(a, equals(BitVec.fromBools([true, false])));
      expect(a.hashCode, equals(BitVec.fromBools([true, false]).hashCode));
      expect(a, isNot(equals(BitVec.fromBools([true]))));
      expect(a, isNot(equals(BitVec.fromBools([true, true]))));
      expect(a, isNot(equals('not a bitvec')));
      final c = a.copy();
      expect(c, equals(a));
      expect(identical(c.bits, a.bits), isFalse);
    });
  });

  group('aig structure', () {
    test('clone is independent', () {
      final g = Aig();
      final a = g.input();
      final b = g.input();
      g.and(a, b);
      final h = g.clone();
      expect(h.numNodes(), equals(g.numNodes()));
      expect(h.numAndCalls(), equals(g.numAndCalls()));
      // Mutating the clone leaves the original alone.
      final c = h.input();
      h.and(a, c);
      expect(h.numNodes(), equals(g.numNodes() + 2));
      expect(g.numInputs(), equals(2));
      expect(h.inputEdge(2), isNotNull);
      expect(g.inputEdge(2), isNull);
    });

    test('derived gates cost the documented and calls', () {
      int calls(Edge Function(Aig, Edge, Edge) gate) {
        final g = Aig();
        final a = g.input(), b = g.input();
        gate(g, a, b);
        return g.numAndCalls();
      }

      expect(calls((g, a, b) => g.or(a, b)), equals(1));
      expect(calls((g, a, b) => g.xor(a, b)), equals(3));
      expect(calls((g, a, b) => g.xnor(a, b)), equals(3));
      expect(calls((g, a, b) => g.implies(a, b)), equals(1));
      final g = Aig();
      final a = g.input(), b = g.input(), s = g.input();
      g.mux(s, a, b);
      expect(g.numAndCalls(), equals(3));
      expect(g.mux(s, a, a), equals(a));
      expect(g.numAndCalls(), equals(3)); // t == e: free
    });

    test('input edge and node lookups', () {
      final g = Aig();
      expect(g.inputEdge(-1), isNull);
      expect(g.inputEdge(0), isNull);
      final a = g.input();
      expect(g.inputEdge(0), equals(a));
      expect(() => g.node(99), throwsA(isA<RangeError>()));
    });

    test('constants simulate to all zeros and ones', () {
      final g = Aig();
      final values = g.simulate([]);
      expect(edgeValue(values, Edge.False), equals(0));
      expect(edgeValue(values, Edge.True), equals(-1));
      expect(g.eval(Edge.True, []), isTrue);
      expect(g.eval(Edge.False, []), isFalse);
    });
  });

  group('width zero and empty corners', () {
    test('empty bitvecs: what works and what refuses', () {
      final g = Aig();
      final e = BitVec.input(g, 0);
      expect(e.width(), equals(0));
      expect(e.bits, isEmpty);
      expect(() => e.msb(), throwsA(isA<StateError>()));
      expect(() => udiv(g, e, e), throwsA(isA<StateError>()));
      expect(() => slt(g, e, e), throwsA(isA<StateError>()));
      expect(() => ashrConst(e, 1), throwsA(isA<StateError>()));
      expect(() => sext(e, 2), throwsA(isA<StateError>()));
      // Width-preserving rewiring works on empty vectors.
      expect(zext(e, 3), equals(BitVec.constant(3, BigInt.zero)));
      expect(concat(e, e), equals(BitVec(bits: [])));
      expect(shlConst(e, 5), equals(BitVec(bits: [])));
      expect(add(g, e, e), equals(BitVec(bits: [])));
      expect(eq(g, e, e), equals(Edge.True)); // and of nothing
    });

    test('extract corners', () {
      final v = BitVec.fromBools([true, false, true]);
      expect(extract(v, 1, 1), equals(BitVec.fromBools([false])));
      expect(extract(v, 2, 0), equals(v));
      expect(extract(v, 2, 0).bits, isNot(same(v.bits)));
      for (final (hi, lo) in [(0, 1), (3, 0), (2, 3), (5, 5)]) {
        try {
          extract(v, hi, lo);
          fail('accepted extract($hi, $lo)');
        } on RangeError catch (e) {
          expect('$e', contains('extract needs'), reason: '$hi,$lo');
        }
      }
    });

    test('mismatched widths refuse everywhere', () {
      final g = Aig();
      final a = BitVec.input(g, 2);
      final b = BitVec.input(g, 3);
      final c = Edge.True;
      void expectMismatch(void Function() f, String what) {
        try {
          f();
          fail('accepted $what');
        } on ArgumentError catch (e) {
          expect('$e', contains('width mismatch'), reason: what);
        }
      }

      expectMismatch(() => and(g, a, b), 'and');
      expectMismatch(() => or(g, a, b), 'or');
      expectMismatch(() => xor(g, a, b), 'xor');
      expectMismatch(() => add(g, a, b), 'add');
      expectMismatch(() => mul(g, a, b), 'mul');
      expectMismatch(() => shl(g, a, b), 'shl');
      expectMismatch(() => eq(g, a, b), 'eq');
      expectMismatch(() => ult(g, a, b), 'ult');
      expectMismatch(() => slt(g, a, b), 'slt');
      expectMismatch(() => ite(g, c, a, b), 'ite');
      expectMismatch(() => udiv(g, a, b), 'udiv');
    });
  });

  group('tseitin and sinks', () {
    test('node var and input value corners', () {
      final g = Aig();
      final a = g.input();
      final t = Tseitin();
      expect(t.nodeVar(0), isNull);
      expect(t.nodeVar(99), isNull);
      expect(t.nodeVar(-1), isNull);
      expect(t.inputValue(g, 0, []), isNull); // not encoded yet
      final cnf = sat.Cnf.empty(0);
      t.lit(g, a, CnfSink(cnf));
      // A model shorter than the variable count reads null.
      expect(t.inputValue(g, 0, []), isNull);
      expect(t.inputValue(g, 0, [true]), equals(true));
      expect(t.inputValue(g, 5, [true]), isNull); // no such input
    });

    test('encoding twice adds nothing', () {
      final g = Aig();
      final a = g.input();
      final b = g.input();
      final ab = g.and(a, b);
      final cnf = sat.Cnf.empty(0);
      final t = Tseitin();
      final sink = CnfSink(cnf);
      final l = t.lit(g, ab, sink);
      final clauses = cnf.clauses.length;
      final vars = cnf.numVars;
      expect(t.lit(g, ab, sink), equals(l));
      expect(t.lit(g, a, sink), equals(t.lit(g, a, sink)));
      expect(cnf.clauses.length, equals(clauses));
      expect(cnf.numVars, equals(vars));
    });

    test('sinks number variables densely', () {
      final cnf = sat.Cnf.empty(0);
      final cs = CnfSink(cnf);
      expect(cs.freshVar().index, equals(0));
      expect(cs.freshVar().index, equals(1));
      cs.add([]);
      expect(cnf.clauses, equals([[]]));
      final solver = sat.Solver();
      final ss = SolverSink(solver);
      expect(ss.freshVar().index, equals(0));
      ss.add([]);
      expect(solver.isOk(), isFalse);
    });
  });

  group('u64 remainder helper', () {
    test('matches u64 arithmetic', () {
      expect(u64mod(5, 3), equals(2));
      expect(
          u64mod(-1, 100),
          equals(
              (((BigInt.one << 64) - BigInt.one) % BigInt.from(100)).toInt()));
      expect(u64mod(-5, 3), equals(2));
      expect(u64mod(-0x8000000000000000, 1000),
          equals(((BigInt.one << 63) % BigInt.from(1000)).toInt()));
      for (final n in [1, 2, 7, 100, 1000]) {
        expect(u64mod(0, n), equals(0));
      }
    });
  });
}
