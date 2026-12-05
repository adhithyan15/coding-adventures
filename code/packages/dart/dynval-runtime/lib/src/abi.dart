/// `dyn_*` symbols — the language-specific Lispy ABI surface.
///
/// The Dart lane of the reference `abi` module. The `extern "C"`
/// boundary becomes plain top-level functions: values cross as
/// tagged words (`int`), captures as word lists, and symbols as
/// [String]s (UTF-8 validity is established by the caller holding
/// a `String`, so the invalid-UTF-8 panic has no Dart expression).
library;

import 'package:coding_adventures_lang_runtime_core/lang_runtime_core.dart';

import 'heap.dart';
import 'intern.dart' as intern;
import 'value.dart';

/// `dyn_pair_new(car, cdr)` — allocate a cons cell, return the bits.
///
/// Both words must be valid `LispyValue` bits; anything else
/// forges heap pointers that fail closed at slot resolution.
int dynPairNew(int car, int cdr) {
  final carV = LispyValue.fromRawBits(car);
  final cdrV = LispyValue.fromRawBits(cdr);
  return allocCons(carV, cdrV).bits;
}

/// Refusal text shared by the pair readers: names the operation
/// and the word's *tag*, never the word (heap bits are addresses).
String notAPairMessage(String op, int word) {
  final tag = word & tagBits;
  return '$op: argument with tag $tag (${_tagKindName(tag)}) is not a pair';
}

/// The kind a 3-bit tag names, for error messages.
String _tagKindName(int tag) {
  switch (tag) {
    case tagInt:
      return 'int';
    case tagNil:
      return 'nil';
    case tagSymbol:
      return 'symbol';
    case tagFalse:
      return '#f';
    case tagTrue:
      return '#t';
    case tagHeap:
      return 'heap object';
    default:
      return 'unused tag';
  }
}

Never _notAPair(String op, int word) =>
    throw StateError(notAPairMessage(op, word));

/// `dyn_pair_first(pair)` — the first element of a cons cell.
///
/// Throws [StateError] unless `pair` is a cons cell.
int dynPairFirst(int pair) {
  final v = LispyValue.fromRawBits(pair);
  final first = car(v);
  if (first == null) {
    _notAPair('dyn_pair_first', pair);
  }
  return first.bits;
}

/// `dyn_pair_rest(pair)` — the rest of a cons cell.
///
/// Throws [StateError] unless `pair` is a cons cell.
int dynPairRest(int pair) {
  final v = LispyValue.fromRawBits(pair);
  final rest = cdr(v);
  if (rest == null) {
    _notAPair('dyn_pair_rest', pair);
  }
  return rest.bits;
}

/// `dyn_symbol(name)` — intern a symbol, return the tagged value.
int dynSymbol(String name) => LispyValue.symbol(intern.intern(name)).bits;

/// `dyn_make_closure(fn_name_id, captures)` — allocate a closure.
int dynMakeClosure(int fnNameId, List<int> captures) {
  final captureValues = [
    for (final bits in captures) LispyValue.fromRawBits(bits)
  ];
  return allocClosure(SymbolId(fnNameId), captureValues).bits;
}

/// `dyn_apply_closure(closure, args)` — apply a closure (PR 2 placeholder).
///
/// Validates the value is a closure, then throws the placeholder
/// error: dispatch lands in PR 4 (vm-core wiring).
int dynApplyClosure(int closure, List<int> args) {
  final v = LispyValue.fromRawBits(closure);
  if (!isClosure(v)) {
    final hex = BigInt.from(closure).toUnsigned(64).toRadixString(16);
    throw StateError('dyn_apply_closure: argument 0x$hex is not a closure');
  }
  // The args slice needs no validation in Dart (lists are always
  // valid); the reference reads it only to exercise the contract.
  throw StateError('dyn_apply_closure: closure dispatch is not wired in PR 2; '
      'lands in PR 4 (vm-core wiring)');
}

/// `dyn_closure_capture_count(closure)` — number of captures.
///
/// Throws [StateError] unless `closure` is a closure.
int dynClosureCaptureCount(int closure) {
  final v = LispyValue.fromRawBits(closure);
  final clos = asClosure(v);
  if (clos == null) {
    throw StateError('dyn_closure_capture_count: not a closure');
  }
  return clos.captureCount;
}
