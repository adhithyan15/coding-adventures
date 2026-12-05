/// Coverage-closing extras: value/stat equality, root-type matrix,
/// real reference cycles via mutation, and symbol-table death edges.
library;

import 'package:coding_adventures_garbage_collector/garbage_collector.dart';
import 'package:test/test.dart';

/// A test-only heap object with fixed references.
class FixedRefs implements HeapObject {
  FixedRefs(this.refs);

  final List<int> refs;
  var _marked = false;

  @override
  List<int> references() => List<int>.of(refs);

  @override
  bool get isMarked => _marked;

  @override
  set marked(bool marked) => _marked = marked;

  @override
  String get typeName => 'FixedRefs';
}

void main() {
  group('value equality', () {
    test('variants compare and hash', () {
      final values = <Value>[
        const IntValue(1),
        const IntValue(2),
        const AddressValue(1),
        const StrValue('a'),
        const BoolValue(true),
        const BoolValue(false),
        const NilValue(),
        ListValue([const IntValue(1)]),
      ];
      for (var i = 0; i < values.length; i++) {
        for (var j = 0; j < values.length; j++) {
          expect(values[i] == values[j], equals(i == j));
        }
      }
      expect(const IntValue(1).hashCode, equals(const IntValue(1).hashCode));
      expect(const AddressValue(3).hashCode,
          equals(const AddressValue(3).hashCode));
      expect(
          const StrValue('a').hashCode, equals(const StrValue('a').hashCode));
      expect(const BoolValue(true).hashCode,
          equals(const BoolValue(true).hashCode));
      expect(const NilValue().hashCode, equals(const NilValue().hashCode));
      expect(ListValue([const IntValue(1)]).hashCode,
          equals(ListValue([const IntValue(1)]).hashCode));
      expect(const IntValue(1) == 'x', isFalse);
      expect(
          ListValue([const IntValue(1)]) ==
              ListValue([const IntValue(1), const IntValue(2)]),
          isFalse);
      expect(ListValue([const IntValue(1)]) == ListValue([const IntValue(2)]),
          isFalse);
    });

    test('stats compare and hash', () {
      const a = GcStats(
          totalAllocations: 1, totalCollections: 2, totalFreed: 3, heapSize: 4);
      const b = GcStats(
          totalAllocations: 1, totalCollections: 2, totalFreed: 3, heapSize: 4);
      expect(a, equals(b));
      expect(a.hashCode, equals(b.hashCode));
      expect(
          a ==
              const GcStats(
                  totalAllocations: 9,
                  totalCollections: 2,
                  totalFreed: 3,
                  heapSize: 4),
          isFalse);
      expect(
          a ==
              const GcStats(
                  totalAllocations: 1,
                  totalCollections: 9,
                  totalFreed: 3,
                  heapSize: 4),
          isFalse);
      expect(
          a ==
              const GcStats(
                  totalAllocations: 1,
                  totalCollections: 2,
                  totalFreed: 9,
                  heapSize: 4),
          isFalse);
      expect(
          a ==
              const GcStats(
                  totalAllocations: 1,
                  totalCollections: 2,
                  totalFreed: 3,
                  heapSize: 9),
          isFalse);
      expect(a == 'stats', isFalse);
    });
  });

  group('deref', () {
    test('deref missing is null', () {
      final gc = MarkAndSweepGC();
      expect(gc.deref(0x10000), isNull);
      expect(gc.derefMut(0x10000), isNull);
    });

    test('derefMut mutates through', () {
      final gc = MarkAndSweepGC();
      final addr = gc.allocate(ConsCell(1, 2));
      final obj = gc.derefMut(addr);
      expect(obj, isNotNull);
      (obj! as ConsCell).car = 99;
      expect((gc.deref(addr)! as ConsCell).car, equals(99));
    });

    test('type names', () {
      expect(ConsCell(0, 0).typeName, equals('ConsCell'));
      expect(Symbol('s').typeName, equals('Symbol'));
      expect(LispClosure('c', {}, []).typeName, equals('LispClosure'));
    });
  });

  group('root types', () {
    test('int roots pin live addresses', () {
      final gc = MarkAndSweepGC();
      final addr = gc.allocate(Symbol('a'));
      gc.allocate(Symbol('b'));
      final freed = gc.collect([IntValue(addr)]);
      expect(freed, equals(1));
      expect(gc.isValidAddress(addr), isTrue);
    });

    test('int roots ignore garbage', () {
      final gc = MarkAndSweepGC();
      gc.allocate(Symbol('a'));
      final freed = gc.collect([const IntValue(-5), const IntValue(999999)]);
      expect(freed, equals(1));
    });

    test('non-address roots free everything', () {
      final gc = MarkAndSweepGC();
      gc.allocate(Symbol('a'));
      final freed = gc.collect([
        const StrValue('x'),
        const BoolValue(true),
        const NilValue(),
      ]);
      expect(freed, equals(1));
    });

    test('nested list roots', () {
      final gc = MarkAndSweepGC();
      final addr = gc.allocate(Symbol('a'));
      gc.allocate(Symbol('b'));
      final freed = gc.collect([
        ListValue([
          ListValue([AddressValue(addr)]),
          const NilValue(),
        ])
      ]);
      expect(freed, equals(1));
      expect(gc.isValidAddress(addr), isTrue);
    });

    test('missing address roots are ignored', () {
      final gc = MarkAndSweepGC();
      gc.allocate(Symbol('a'));
      final freed = gc.collect([const AddressValue(0x99999)]);
      expect(freed, equals(1));
    });
  });

  group('cycles', () {
    test('real unreachable cycle is collected', () {
      final gc = MarkAndSweepGC();
      final a = gc.allocate(ConsCell(0, -1));
      final b = gc.allocate(ConsCell(0, -1));
      // Wire a <-> b.
      (gc.derefMut(a)! as ConsCell).car = b;
      (gc.derefMut(b)! as ConsCell).car = a;
      final freed = gc.collect([]);
      expect(freed, equals(2));
    });

    test('real reachable cycle survives', () {
      final gc = MarkAndSweepGC();
      final a = gc.allocate(ConsCell(0, -1));
      final b = gc.allocate(ConsCell(0, -1));
      (gc.derefMut(a)! as ConsCell).car = b;
      (gc.derefMut(b)! as ConsCell).car = a;
      final freed = gc.collect([AddressValue(a)]);
      expect(freed, equals(0));
      expect(gc.heapSize(), equals(2));
    });

    test('self loop terminates both ways', () {
      final gc = MarkAndSweepGC();
      final a = gc.allocate(ConsCell(0, -1));
      (gc.derefMut(a)! as ConsCell).car = a;
      expect(gc.collect([]), equals(1));
      final b = gc.allocate(ConsCell(0, -1));
      (gc.derefMut(b)! as ConsCell).car = b;
      expect(gc.collect([AddressValue(b)]), equals(0));
    });

    test('deep chain survives when rooted', () {
      final gc = MarkAndSweepGC();
      var prev = gc.allocate(Symbol('tail'));
      for (var i = 0; i < 500; i++) {
        final addr = gc.allocate(ConsCell(prev, -1));
        prev = addr;
      }
      expect(gc.collect([AddressValue(prev)]), equals(0));
      expect(gc.heapSize(), equals(501));
      expect(gc.collect([]), equals(501));
    });
  });

  group('references', () {
    test('cons negatives yield no refs', () {
      expect(ConsCell(-1, -2).references(), isEmpty);
      expect(ConsCell(5, -1).references(), equals([5]));
      expect(ConsCell(-1, 7).references(), equals([7]));
    });

    test('closure refs filter negatives', () {
      final c = LispClosure('c', {'a': 3, 'b': -1, 'd': 4}, []);
      expect(c.references()..sort(), equals([3, 4]));
      expect(LispClosure('c', {'a': -1}, []).references(), isEmpty);
    });

    test('symbol has no refs', () {
      expect(Symbol('s').references(), isEmpty);
    });

    test('custom heap objects work', () {
      final gc = MarkAndSweepGC();
      final target = gc.allocate(Symbol('t'));
      final holder = gc.allocate(FixedRefs([target, 0x99999]));
      expect(gc.collect([AddressValue(holder)]), equals(0));
      expect(gc.deref(holder)!.typeName, equals('FixedRefs'));
    });
  });

  group('symbol table death', () {
    test('intern reallocates after collection', () {
      final gc = MarkAndSweepGC();
      final table = SymbolTable(gc);
      final first = table.intern('foo');
      gc.collect([]);
      expect(table.lookup('foo'), isNull);
      final second = table.intern('foo');
      expect(second == first, isFalse);
      expect(table.lookup('foo'), equals(second));
    });

    test('all symbols filters dead', () {
      final gc = MarkAndSweepGC();
      final table = SymbolTable(gc);
      table.intern('live');
      table.intern('dead');
      gc.collect([]);
      table.intern('live');
      final symbols = table.allSymbols();
      expect(symbols.length, equals(1));
      expect(symbols.containsKey('live'), isTrue);
    });

    test('all symbols returns a copy', () {
      final gc = MarkAndSweepGC();
      final table = SymbolTable(gc);
      table.intern('foo');
      final symbols = table.allSymbols();
      symbols['rogue'] = 1;
      expect(table.allSymbols().containsKey('rogue'), isFalse);
    });
  });
}
