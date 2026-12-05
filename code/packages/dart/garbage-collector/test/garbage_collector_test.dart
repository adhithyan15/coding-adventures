/// Port of the reference `garbage-collector` suite (15 tests).
library;

import 'package:coding_adventures_garbage_collector/garbage_collector.dart';
import 'package:test/test.dart';

void main() {
  test('allocate and deref', () {
    final gc = MarkAndSweepGC();
    final addr = gc.allocate(ConsCell(42, -1));
    expect(gc.isValidAddress(addr), isTrue);
    final obj = gc.deref(addr);
    expect(obj, isNotNull);
    expect(obj!.typeName, equals('ConsCell'));
  });

  test('allocate symbol', () {
    final gc = MarkAndSweepGC();
    final addr = gc.allocate(Symbol('foo'));
    expect(gc.isValidAddress(addr), isTrue);
    expect(gc.heapSize(), equals(1));
  });

  test('collect unreachable', () {
    final gc = MarkAndSweepGC();
    final addr1 = gc.allocate(ConsCell(42, -1));
    gc.allocate(Symbol('unreachable'));
    expect(gc.heapSize(), equals(2));

    // Collect with only addr1 as root -- addr2 should be freed.
    final freed = gc.collect([AddressValue(addr1)]);
    expect(freed, equals(1));
    expect(gc.heapSize(), equals(1));
    expect(gc.isValidAddress(addr1), isTrue);
  });

  test('collect reachable chain', () {
    final gc = MarkAndSweepGC();
    final addr2 = gc.allocate(Symbol('end'));
    final addr1 = gc.allocate(ConsCell(addr2, -1));

    // addr1 references addr2, so both should survive.
    final freed = gc.collect([AddressValue(addr1)]);
    expect(freed, equals(0));
    expect(gc.heapSize(), equals(2));
  });

  test('collect cycle', () {
    final gc = MarkAndSweepGC();
    final addr1 = gc.allocate(ConsCell(0, 0));
    gc.allocate(ConsCell(0, 0));

    // Create a cycle: addr1.car -> addr2, addr2.car -> addr1
    // We can't easily mutate the objects in this design, but we can
    // test that unreachable cycles are collected
    gc.allocate(Symbol('standalone'));

    // Only addr1 is a root, but it doesn't reference addr2 or addr3
    // (car=0, cdr=0 are not valid heap addresses since they start at
    // 0x10000)
    final freed = gc.collect([AddressValue(addr1)]);
    expect(freed, equals(2)); // addr2 and addr3 should be freed
  });

  test('collect no roots', () {
    final gc = MarkAndSweepGC();
    gc.allocate(ConsCell(1, 2));
    gc.allocate(Symbol('orphan'));
    expect(gc.heapSize(), equals(2));

    final freed = gc.collect([]);
    expect(freed, equals(2));
    expect(gc.heapSize(), equals(0));
  });

  test('stats', () {
    final gc = MarkAndSweepGC();
    gc.allocate(Symbol('a'));
    gc.allocate(Symbol('b'));
    gc.collect([]);

    final stats = gc.stats();
    expect(stats.totalAllocations, equals(2));
    expect(stats.totalCollections, equals(1));
    expect(stats.totalFreed, equals(2));
    expect(stats.heapSize, equals(0));
  });

  test('address space', () {
    final gc = MarkAndSweepGC();
    final addr1 = gc.allocate(Symbol('a'));
    final addr2 = gc.allocate(Symbol('b'));
    // Addresses start at 0x10000 and are monotonically increasing.
    expect(addr1, equals(0x10000));
    expect(addr2, equals(0x10001));
  });

  test('closure references', () {
    final env = {'x': 0x10000, 'y': -1}; // -1 is not a valid address
    final closure = LispClosure('(lambda (a) (+ a x))', env, ['a']);
    final refs = closure.references();
    expect(refs, equals([0x10000]));
  });

  test('symbol table intern', () {
    final gc = MarkAndSweepGC();
    final table = SymbolTable(gc);

    final addr1 = table.intern('foo');
    final addr2 = table.intern('foo');
    expect(addr1, equals(addr2)); // Same name -> same address

    final addr3 = table.intern('bar');
    expect(addr1 == addr3, isFalse); // Different name -> different
  });

  test('symbol table lookup', () {
    final gc = MarkAndSweepGC();
    final table = SymbolTable(gc);

    expect(table.lookup('foo'), isNull);
    table.intern('foo');
    expect(table.lookup('foo'), isNotNull);
  });

  test('symbol table all symbols', () {
    final gc = MarkAndSweepGC();
    final table = SymbolTable(gc);

    table.intern('foo');
    table.intern('bar');
    table.intern('baz');

    final symbols = table.allSymbols();
    expect(symbols.length, equals(3));
    expect(symbols.containsKey('foo'), isTrue);
    expect(symbols.containsKey('bar'), isTrue);
    expect(symbols.containsKey('baz'), isTrue);
  });

  test('multiple collections', () {
    final gc = MarkAndSweepGC();
    final root = gc.allocate(Symbol('root'));

    // Allocate and collect multiple times.
    for (var i = 0; i < 5; i++) {
      gc.allocate(Symbol('temp'));
    }
    gc.collect([AddressValue(root)]);
    expect(gc.heapSize(), equals(1));

    for (var i = 0; i < 3; i++) {
      gc.allocate(Symbol('temp2'));
    }
    gc.collect([AddressValue(root)]);
    expect(gc.heapSize(), equals(1));

    final stats = gc.stats();
    expect(stats.totalAllocations, equals(9)); // 1 root + 5 + 3
    expect(stats.totalCollections, equals(2));
    expect(stats.totalFreed, equals(8));
  });

  test('list roots', () {
    final gc = MarkAndSweepGC();
    final addr1 = gc.allocate(Symbol('a'));
    final addr2 = gc.allocate(Symbol('b'));
    gc.allocate(Symbol('c'));

    // Use a list of values as roots (simulating a VM stack).
    final roots = [
      ListValue([AddressValue(addr1), AddressValue(addr2)])
    ];
    final freed = gc.collect(roots);
    expect(freed, equals(1)); // Only addr3 should be freed
  });

  test('deref freed object', () {
    final gc = MarkAndSweepGC();
    final addr = gc.allocate(Symbol('gone'));
    gc.collect([]);
    expect(gc.deref(addr), isNull);
    expect(gc.isValidAddress(addr), isFalse);
  });
}
