/// Heap objects, the mark-and-sweep collector, and the interning
/// symbol table.
library;

// ─── Value ──────────────────────────────────────────────────────────

/// A runtime value that may or may not be a heap address.
///
/// The GC scans roots with this: only [AddressValue] (and [IntValue]s
/// that happen to be live addresses) are followed.
sealed class Value {
  const Value();
}

/// An integer value (could also be a heap address).
final class IntValue extends Value {
  const IntValue(this.value);

  final int value;

  @override
  bool operator ==(Object other) => other is IntValue && other.value == value;

  @override
  int get hashCode => value.hashCode;
}

/// A heap address (always followed by the GC).
final class AddressValue extends Value {
  const AddressValue(this.address);

  final int address;

  @override
  bool operator ==(Object other) =>
      other is AddressValue && other.address == address;

  @override
  int get hashCode => address.hashCode;
}

/// A string value.
final class StrValue extends Value {
  const StrValue(this.value);

  final String value;

  @override
  bool operator ==(Object other) => other is StrValue && other.value == value;

  @override
  int get hashCode => value.hashCode;
}

/// A boolean value.
final class BoolValue extends Value {
  const BoolValue(this.value);

  final bool value;

  @override
  bool operator ==(Object other) => other is BoolValue && other.value == value;

  @override
  int get hashCode => value.hashCode;
}

/// Nil / None.
final class NilValue extends Value {
  const NilValue();

  @override
  bool operator ==(Object other) => other is NilValue;

  @override
  int get hashCode => 0x9117;
}

/// A list of values (scanned recursively by GC).
final class ListValue extends Value {
  ListValue(List<Value> items) : items = List<Value>.of(items);

  final List<Value> items;

  @override
  bool operator ==(Object other) =>
      other is ListValue && _valuesEqual(other.items, items);

  @override
  int get hashCode => Object.hashAll(items);
}

bool _valuesEqual(List<Value> a, List<Value> b) {
  if (a.length != b.length) return false;
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) return false;
  }
  return true;
}

// ─── HeapObject ───────────────────────────────────────────────────────

/// Base contract for anything that lives on the managed heap.
///
/// Every heap object carries a mark flag for tracing collectors and
/// reports the heap addresses it references.
abstract class HeapObject {
  /// All heap addresses this object references (empty when none).
  List<int> references();

  /// The GC mark flag.
  bool get isMarked;

  /// Sets the GC mark flag.
  set marked(bool marked);

  /// A human-readable type name.
  String get typeName;
}

/// A cons cell: `car` (first) and `cdr` (rest).
///
/// Non-negative car/cdr values are followed as heap addresses.
class ConsCell implements HeapObject {
  /// A cell with [car], [cdr], unmarked.
  ConsCell(this.car, this.cdr) : marked = false;

  /// First element (a value or heap address).
  int car;

  /// Rest of list (a heap address or sentinel).
  int cdr;

  /// GC mark flag.
  @override
  bool marked;

  @override
  List<int> references() {
    final refs = <int>[];
    if (car >= 0) refs.add(car);
    if (cdr >= 0) refs.add(cdr);
    return refs;
  }

  @override
  bool get isMarked => marked;

  @override
  String get typeName => 'ConsCell';
}

/// An interned symbol: a named Lisp atom.
class Symbol implements HeapObject {
  /// A symbol named [name], unmarked.
  Symbol(this.name) : marked = false;

  /// The symbol name.
  String name;

  /// GC mark flag.
  @override
  bool marked;

  @override
  List<int> references() => [];

  @override
  bool get isMarked => marked;

  @override
  String get typeName => 'Symbol';
}

/// A function closure: code plus captured environment.
class LispClosure implements HeapObject {
  /// A closure over [code] with [env] and [params], unmarked.
  LispClosure(String code, Map<String, int> env, List<String> params)
      : code = code,
        env = Map<String, int>.of(env),
        params = List<String>.of(params),
        marked = false;

  /// The code representation.
  String code;

  /// Captured environment: name -> value (may hold heap addresses).
  final Map<String, int> env;

  /// Parameter names.
  final List<String> params;

  /// GC mark flag.
  @override
  bool marked;

  @override
  List<int> references() => [
        for (final v in env.values)
          if (v >= 0) v,
      ];

  @override
  bool get isMarked => marked;

  @override
  String get typeName => 'LispClosure';
}

// ─── GarbageCollector ─────────────────────────────────────────────────

/// Abstract garbage collection algorithm.
abstract class GarbageCollector {
  /// Allocates [obj] on the heap, returning its address.
  int allocate(HeapObject obj);

  /// Looks up the object at [address] (null when absent).
  HeapObject? deref(int address);

  /// Looks up the object at [address] mutably (null when absent).
  ///
  /// Dart objects are references, so this is the same lookup as
  /// [deref]; it exists to mirror the reference interface.
  HeapObject? derefMut(int address);

  /// Runs one collection cycle over [roots], returning objects freed.
  int collect(List<Value> roots);

  /// The number of objects currently on the heap.
  int heapSize();

  /// Introspection counters.
  GcStats stats();

  /// Whether [address] points to a live heap object.
  bool isValidAddress(int address);
}

/// GC statistics for introspection.
final class GcStats {
  const GcStats({
    required this.totalAllocations,
    required this.totalCollections,
    required this.totalFreed,
    required this.heapSize,
  });

  final int totalAllocations;
  final int totalCollections;
  final int totalFreed;
  final int heapSize;

  @override
  bool operator ==(Object other) =>
      other is GcStats &&
      other.totalAllocations == totalAllocations &&
      other.totalCollections == totalCollections &&
      other.totalFreed == totalFreed &&
      other.heapSize == heapSize;

  @override
  int get hashCode =>
      Object.hash(totalAllocations, totalCollections, totalFreed, heapSize);
}

// ─── MarkAndSweepGC ───────────────────────────────────────────────────

/// Mark-and-sweep garbage collector.
///
/// Addresses start at 0x10000 to avoid ambiguity with small integers.
class MarkAndSweepGC implements GarbageCollector {
  /// Creates a new empty collector.
  MarkAndSweepGC();

  final Map<int, HeapObject> _heap = {};
  int _nextAddress = 0x10000;
  int _totalAllocations = 0;
  int _totalCollections = 0;
  int _totalFreed = 0;

  /// Recursively marks [value] and everything it references.
  void _markValue(Value value) {
    switch (value) {
      case AddressValue(:final address):
        final obj = _heap[address];
        if (obj != null && !obj.isMarked) {
          final refs = obj.references();
          // Mark this object.
          _heap[address]!.marked = true;
          // Recursively mark references.
          for (final r in refs) {
            _markValue(AddressValue(r));
          }
        }
      case IntValue(:final value):
        // Integers might be heap addresses. (The reference casts to
        // usize, wrapping negatives into unreachable space; checking
        // non-negativity first is equivalent: heap keys are small
        // non-negative addresses.)
        if (value >= 0 && _heap.containsKey(value)) {
          _markValue(AddressValue(value));
        }
      case ListValue(:final items):
        for (final item in items) {
          _markValue(item);
        }
      case StrValue():
      case BoolValue():
      case NilValue():
        break; // Strings, bools, nil -- not heap references.
    }
  }

  @override
  int allocate(HeapObject obj) {
    final address = _nextAddress;
    _nextAddress += 1;
    _heap[address] = obj;
    _totalAllocations += 1;
    return address;
  }

  @override
  HeapObject? deref(int address) => _heap[address];

  @override
  HeapObject? derefMut(int address) => _heap[address];

  @override
  int collect(List<Value> roots) {
    _totalCollections += 1;

    // Phase 1: mark -- DFS from roots.
    for (final root in List<Value>.of(roots)) {
      _markValue(root);
    }

    // Phase 2: sweep -- delete unmarked, clear marks on survivors.
    final toDelete = <int>[];
    for (final entry in _heap.entries) {
      if (!entry.value.isMarked) {
        toDelete.add(entry.key);
      }
    }
    for (final addr in toDelete) {
      _heap.remove(addr);
    }
    for (final obj in _heap.values) {
      obj.marked = false;
    }

    final freed = toDelete.length;
    _totalFreed += freed;
    return freed;
  }

  @override
  int heapSize() => _heap.length;

  @override
  GcStats stats() => GcStats(
        totalAllocations: _totalAllocations,
        totalCollections: _totalCollections,
        totalFreed: _totalFreed,
        heapSize: heapSize(),
      );

  @override
  bool isValidAddress(int address) => _heap.containsKey(address);
}

// ─── SymbolTable ──────────────────────────────────────────────────────

/// Interns symbols so equal names share one heap address.
///
/// Holds a reference to the backing [GarbageCollector] (the
/// reference borrows it mutably; Dart shares the reference).
class SymbolTable {
  /// Creates a table backed by [gc].
  SymbolTable(this.gc);

  /// The backing collector.
  final GarbageCollector gc;

  final Map<String, int> _table = {};

  /// Interns [name], returning its heap address.
  ///
  /// Returns the existing address when the name is interned and still
  /// alive; otherwise allocates a fresh [Symbol].
  int intern(String name) {
    final addr = _table[name];
    if (addr != null && gc.isValidAddress(addr)) {
      return addr;
    }
    final fresh = gc.allocate(Symbol(name));
    _table[name] = fresh;
    return fresh;
  }

  /// Looks up [name] without allocating (null when absent or dead).
  int? lookup(String name) {
    final addr = _table[name];
    if (addr != null && gc.isValidAddress(addr)) {
      return addr;
    }
    return null;
  }

  /// All currently interned (alive) symbols.
  Map<String, int> allSymbols() {
    final result = <String, int>{};
    for (final entry in _table.entries) {
      if (gc.isValidAddress(entry.value)) {
        result[entry.key] = entry.value;
      }
    }
    return result;
  }
}
