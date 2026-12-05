/// Heap object types: `ConsCell`, `Closure`, `LangString`.
///
/// The Dart lane of the reference `heap` module. Per LANG20 every
/// heap object starts with the uniform 16-byte [ObjectHeader].
///
/// Allocation model: instead of `Box::leak` pointers, this port
/// keeps an isolate-global slot store ([HeapStore]); a heap value's
/// address bits are `slotIndex << 3`, so the tag arithmetic,
/// alignment invariant, and all displays are bit-identical to the
/// reference. Slots live forever (the leak model), and invalid
/// slots fail closed with [StateError] where the reference would
/// dereference garbage (undefined behavior there is an explicit
/// error here).
library;

import 'dart:convert';
import 'dart:typed_data';

import 'package:coding_adventures_lang_runtime_core/lang_runtime_core.dart';

import 'value.dart';

/// Class id for [ConsCell].
const int classCons = 1;

/// Class id for [Closure].
const int classClosure = 2;

/// Class id for [LangString] (LANG47).
const int classString = 3;

/// [Closure.flags] bit 0: wraps a builtin rather than a user function.
const int closureFlagBuiltin = 1;

/// A Lisp cons cell — the fundamental list-building primitive.
///
/// `car`/`cdr` are mutable ([setFieldUnchecked] writes through).
class ConsCell {
  /// Construct a cell (header stamped `CLASS_CONS`, 32 bytes).
  /// Prefer [allocCons] for the full allocation path.
  ConsCell({required this.car, required this.cdr})
      : header = ObjectHeader(classOrKind: classCons, sizeBytes: 32);

  /// LANG20 uniform 16-byte header.
  final ObjectHeader header;

  /// First element of the pair.
  LispyValue car;

  /// Rest of the pair.
  LispyValue cdr;

  @override
  String toString() => 'ConsCell(car: $car, cdr: $cdr)';
}

/// A Lispy closure — captured environment + function reference.
class Closure {
  /// Construct a closure. Prefer [allocClosure] for allocation.
  Closure({required this.fnName, required List<LispyValue> captures})
      : flags = 0,
        captures = List.of(captures),
        header = ObjectHeader(classOrKind: classClosure, sizeBytes: 48);

  /// Construct a builtin-wrapping closure (no captures, flag set).
  /// Prefer [allocBuiltinClosure] for allocation.
  Closure.builtin(this.fnName)
      : flags = closureFlagBuiltin,
        captures = [],
        header = ObjectHeader(classOrKind: classClosure, sizeBytes: 48);

  /// LANG20 uniform 16-byte header.
  final ObjectHeader header;

  /// Interned name of the underlying function (or builtin name
  /// when [flags] has [closureFlagBuiltin]).
  final SymbolId fnName;

  /// Bitfield; see [closureFlagBuiltin].
  final int flags;

  /// Captured values, prepended to user args at apply time.
  final List<LispyValue> captures;

  /// Number of captured values.
  int get captureCount => captures.length;

  /// True if this closure wraps a builtin.
  bool isBuiltin() => (flags & closureFlagBuiltin) != 0;

  @override
  String toString() => 'Closure(fn_name: $fnName, captures: $captures)';
}

/// A Lispy/Twig string — immutable UTF-8 bytes.
class LangString {
  /// Construct a string, copying [bytes].
  /// Prefer [allocString] for allocation.
  LangString(List<int> bytes)
      : header = ObjectHeader(classOrKind: classString, sizeBytes: 32),
        data = Uint8List.fromList(bytes);

  /// LANG20 uniform 16-byte header.
  final ObjectHeader header;

  /// The string's UTF-8 bytes (immutable by convention).
  final Uint8List data;

  @override
  String toString() {
    // Show bytes as a string if valid UTF-8, else as a raw count.
    try {
      return 'LangString("${_decodeUtf8(data)}")';
    } on FormatException {
      return 'LangString(<${data.length} raw bytes>)';
    }
  }
}

/// Strict UTF-8 decode that keeps a leading BOM.
///
/// Dart's `utf8.decode` strips a leading BOM; the reference's
/// `from_utf8` keeps it, so re-attach after a strict decode.
/// Throws [FormatException] on malformed input, like `utf8.decode`.
String _decodeUtf8(List<int> bytes) {
  if (bytes.length >= 3 &&
      bytes[0] == 0xEF &&
      bytes[1] == 0xBB &&
      bytes[2] == 0xBF) {
    return '\u{FEFF}${utf8.decode(bytes.sublist(3))}';
  }
  return utf8.decode(bytes);
}

/// The isolate-global slot store backing heap values.
///
/// Slot `i` lives at address `i << 3`; addresses decode with `>> 3`.
/// Slots are never freed (the PR 2 leak model).
class HeapStore {
  final List<Object> _slots = [];
  final Map<ObjectHeader, Object> _byHeader = Map.identity();

  /// Store [payload] with [header], returning its slot address.
  int alloc(ObjectHeader header, Object payload) {
    final address = _slots.length << 3;
    _slots.add(payload);
    _byHeader[header] = payload;
    return address;
  }

  /// Resolve [address] to its payload, failing closed on unknown slots.
  Object at(int address) {
    final index = address >> 3;
    if (index < 0 || index >= _slots.length) {
      final hex = BigInt.from(address).toUnsigned(64).toRadixString(16);
      throw StateError(
          'invalid heap slot: address 0x$hex names no live allocation');
    }
    return _slots[index];
  }

  /// Resolve a header to its payload, or null for foreign headers
  /// (never allocated here). Identity-based, like a pointer cast.
  Object? payloadForHeader(ObjectHeader header) => _byHeader[header];
}

final HeapStore _heap = HeapStore();

/// Resolve [value]'s header, or null for immediates.
///
/// Throws [StateError] for heap addresses with no live slot
/// (fail-closed where the reference would dereference garbage).
ObjectHeader? headerOf(LispyValue value) {
  final address = value.asHeapAddress();
  if (address == null) {
    return null;
  }
  final payload = _heap.at(address);
  if (payload is ConsCell) {
    return payload.header;
  }
  if (payload is Closure) {
    return payload.header;
  }
  return (payload as LangString).header;
}

/// Resolve a header to its payload, or null for foreign headers.
Object? payloadForHeader(ObjectHeader header) => _heap.payloadForHeader(header);

/// Allocate a [ConsCell] and return a tagged [LispyValue].
LispyValue allocCons(LispyValue car, LispyValue cdr) {
  final cell = ConsCell(car: car, cdr: cdr);
  return LispyValue.fromHeap(_heap.alloc(cell.header, cell));
}

/// Mutate one field (`0` = car, `1` = cdr) of a live [ConsCell].
///
/// Throws [StateError] with the reference's exact messages for a
/// non-heap value, a non-cons heap value, or a bad index.
void setFieldUnchecked(LispyValue pair, int index, LispyValue newValue) {
  final address = pair.asHeapAddress();
  if (address == null) {
    throw StateError('set_field_unchecked: pair is not a heap value');
  }
  final payload = _heap.at(address);
  if (payload is! ConsCell) {
    throw StateError('set_field_unchecked: value is not a cons cell');
  }
  switch (index) {
    case 0:
      payload.car = newValue;
    case 1:
      payload.cdr = newValue;
    default:
      throw StateError('set_field_unchecked: index must be 0 (car) or 1 (cdr)');
  }
}

/// Allocate a [Closure] and return a tagged [LispyValue].
LispyValue allocClosure(SymbolId fnName, List<LispyValue> captures) {
  final clos = Closure(fnName: fnName, captures: captures);
  return LispyValue.fromHeap(_heap.alloc(clos.header, clos));
}

/// Allocate a builtin-wrapping [Closure] and return it tagged.
LispyValue allocBuiltinClosure(SymbolId fnName) {
  final clos = Closure.builtin(fnName);
  return LispyValue.fromHeap(_heap.alloc(clos.header, clos));
}

/// Allocate a [LangString] from bytes and return it tagged.
LispyValue allocString(List<int> bytes) {
  final s = LangString(bytes);
  return LispyValue.fromHeap(_heap.alloc(s.header, s));
}

/// Read the `car` of a heap value, or null if it isn't a cons cell.
LispyValue? car(LispyValue value) {
  final payload = _payloadOrNull(value);
  if (payload is ConsCell) {
    return payload.car;
  }
  return null;
}

/// Read the `cdr` of a heap value, or null if it isn't a cons cell.
LispyValue? cdr(LispyValue value) {
  final payload = _payloadOrNull(value);
  if (payload is ConsCell) {
    return payload.cdr;
  }
  return null;
}

/// True iff [value] is a cons cell.
bool isCons(LispyValue value) => _payloadOrNull(value) is ConsCell;

/// True iff [value] is a closure.
bool isClosure(LispyValue value) => _payloadOrNull(value) is Closure;

/// Borrow a heap value as a [Closure], or null if it isn't one.
Closure? asClosure(LispyValue value) {
  final payload = _payloadOrNull(value);
  if (payload is Closure) {
    return payload;
  }
  return null;
}

/// True iff [value] is a heap-tagged [LangString].
bool isString(LispyValue value) => _payloadOrNull(value) is LangString;

/// Borrow the UTF-8 bytes of a heap string, or null if not one.
///
/// Returns an unmodifiable copy, mirroring the borrow's read-only
/// shape without aliasing the mutable store.
List<int>? stringBytes(LispyValue value) {
  final payload = _payloadOrNull(value);
  if (payload is LangString) {
    return List<int>.unmodifiable(payload.data);
  }
  return null;
}

/// Resolve [value]'s heap payload, or null for immediates.
///
/// Fabricated heap addresses fail closed ([StateError]) instead of
/// dereferencing garbage.
Object? _payloadOrNull(LispyValue value) {
  final address = value.asHeapAddress();
  if (address == null) {
    return null;
  }
  return _heap.at(address);
}
