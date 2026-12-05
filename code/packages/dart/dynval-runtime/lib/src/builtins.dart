/// Lispy builtins — host-side `call_builtin` handlers.
///
/// The Dart lane of the reference `builtins` module: arithmetic,
/// comparisons, cons cells, predicates, logic, lists, symbols,
/// infrastructure builtins, strings, and characters.
///
/// Each builtin takes positional args and either returns a
/// [LispyValue] or throws [RuntimeError] (the reference's
/// `Result<_, RuntimeError>`).
library;

import 'dart:convert';
import 'dart:io' show stdout;

import 'package:coding_adventures_lang_runtime_core/lang_runtime_core.dart';

import 'heap.dart' as heap;
import 'intern.dart' as intern;
import 'value.dart';

/// The largest string the string builtins build, in bytes: 2³⁰ − 64.
///
/// LANG83's registry-wide string ceiling. `string-append` refuses
/// to build longer strings ([stringAppend] uses this value;
/// [stringAppendWithin] takes a module's lower ceiling).
const int strMaxBytes = (1 << 30) - 64;

/// LANG83's `Trap.Bounds`: an index or a range outside the string.
const String _trapBounds = 'Trap.Bounds';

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

/// LANG83's `Trap.Overflow`: a result too long for the string type.
const String _trapOverflow = 'Trap.Overflow';

RuntimeError _trap(String kind) => Trap(kind: kind);

RuntimeError _arityError(String name, int expected, int got) =>
    TypeError('$name expects $expected arg${expected == 1 ? '' : 's'}, '
        'got $got');

RuntimeError _arityAtLeastError(String name, int expected, int got) =>
    TypeError(
        '$name expects at least $expected arg${expected == 1 ? '' : 's'}, '
        'got $got');

int _asInt(String name, LispyValue v) {
  final n = v.asInt();
  if (n == null) {
    throw TypeError('$name expects integers, got $v');
  }
  return n;
}

/// Box an `i64` result, throwing [TypeError] outside ±2⁶⁰.
LispyValue _boxIntChecked(String name, int n) {
  if (n < minImmediateInt || n > maxImmediateInt) {
    throw TypeError('$name: integer overflow (result $n outside '
        '[$minImmediateInt, $maxImmediateInt])');
  }
  return LispyValue.fromInt(n);
}

/// Checked i64 addition via [BigInt] (Dart ints wrap silently).
/// Returns null on overflow.
int? _checkedAdd(int a, int b) {
  final r = BigInt.from(a) + BigInt.from(b);
  if (r < BigInt.from(-9223372036854775808) ||
      r > BigInt.from(9223372036854775807)) {
    return null;
  }
  return r.toInt();
}

/// Checked i64 subtraction. Returns null on overflow.
int? _checkedSub(int a, int b) {
  final r = BigInt.from(a) - BigInt.from(b);
  if (r < BigInt.from(-9223372036854775808) ||
      r > BigInt.from(9223372036854775807)) {
    return null;
  }
  return r.toInt();
}

/// Checked i64 multiplication. Returns null on overflow.
int? _checkedMul(int a, int b) {
  final r = BigInt.from(a) * BigInt.from(b);
  if (r < BigInt.from(-9223372036854775808) ||
      r > BigInt.from(9223372036854775807)) {
    return null;
  }
  return r.toInt();
}

/// `(+ a b c ...)` — sum, identity 0. Overflow is a [TypeError].
LispyValue add(List<LispyValue> args) {
  var sum = 0;
  for (final a in args) {
    final r = _checkedAdd(sum, _asInt('+', a));
    if (r == null) {
      throw const TypeError('+: integer overflow');
    }
    sum = r;
  }
  return _boxIntChecked('+', sum);
}

/// `(- a)` → `-a`; `(- a b c ...)` → `a - b - c - ...`.
LispyValue sub(List<LispyValue> args) {
  if (args.isEmpty) {
    throw _arityAtLeastError('-', 1, 0);
  }
  final first = _asInt('-', args[0]);
  if (args.length == 1) {
    // No MIN check: asInt ranges over ±2^60, never i64::MIN, so the
    // reference's checked_neg arm is dead on every reachable input.
    return _boxIntChecked('-', -first);
  }
  var acc = first;
  for (final a in args.skip(1)) {
    final r = _checkedSub(acc, _asInt('-', a));
    if (r == null) {
      throw const TypeError('-: integer overflow');
    }
    acc = r;
  }
  return _boxIntChecked('-', acc);
}

/// `(* a b c ...)` — product, identity 1.
LispyValue mul(List<LispyValue> args) {
  var prod = 1;
  for (final a in args) {
    final r = _checkedMul(prod, _asInt('*', a));
    if (r == null) {
      throw const TypeError('*: integer overflow');
    }
    prod = r;
  }
  return _boxIntChecked('*', prod);
}

/// `(/ a)` → `1/a`; `(/ a b c ...)` → truncating division chain.
LispyValue div(List<LispyValue> args) {
  if (args.isEmpty) {
    throw _arityAtLeastError('/', 1, 0);
  }
  final first = _asInt('/', args[0]);
  if (args.length == 1) {
    if (first == 0) {
      throw const TypeError('division by zero');
    }
    return _boxIntChecked('/', 1 ~/ first);
  }
  var acc = first;
  for (final a in args.skip(1)) {
    final n = _asInt('/', a);
    if (n == 0) {
      throw const TypeError('division by zero');
    }
    // No MIN/-1 check: asInt ranges over ±2^60, never i64::MIN,
    // so the reference's checked_div arm is dead on every input.
    acc = acc ~/ n;
  }
  return _boxIntChecked('/', acc);
}

/// `(= a b)` — integer equality.
LispyValue eq(List<LispyValue> args) {
  if (args.length != 2) {
    throw _arityError('=', 2, args.length);
  }
  return LispyValue.fromBool(_asInt('=', args[0]) == _asInt('=', args[1]));
}

/// `(< a b)` — integer less-than.
LispyValue lt(List<LispyValue> args) {
  if (args.length != 2) {
    throw _arityError('<', 2, args.length);
  }
  return LispyValue.fromBool(_asInt('<', args[0]) < _asInt('<', args[1]));
}

/// `(> a b)` — integer greater-than.
LispyValue gt(List<LispyValue> args) {
  if (args.length != 2) {
    throw _arityError('>', 2, args.length);
  }
  return LispyValue.fromBool(_asInt('>', args[0]) > _asInt('>', args[1]));
}

/// `(<= a b)` — integer less-than-or-equal (LANG52).
LispyValue le(List<LispyValue> args) {
  if (args.length != 2) {
    throw _arityError('<=', 2, args.length);
  }
  return LispyValue.fromBool(_asInt('<=', args[0]) <= _asInt('<=', args[1]));
}

/// `(>= a b)` — integer greater-than-or-equal (LANG52).
LispyValue ge(List<LispyValue> args) {
  if (args.length != 2) {
    throw _arityError('>=', 2, args.length);
  }
  return LispyValue.fromBool(_asInt('>=', args[0]) >= _asInt('>=', args[1]));
}

/// `(quotient a b)` — truncating integer division (LANG52).
LispyValue quotient(List<LispyValue> args) {
  if (args.length != 2) {
    throw _arityError('quotient', 2, args.length);
  }
  final a = _asInt('quotient', args[0]);
  final b = _asInt('quotient', args[1]);
  if (b == 0) {
    throw const TypeError('quotient: division by zero');
  }
  // No MIN/-1 check: asInt ranges over ±2^60, never i64::MIN,
  // so the reference's checked_div arm is dead on every input.
  return _boxIntChecked('quotient', a ~/ b);
}

/// `(remainder a b)` — sign matches dividend (LANG52).
///
/// Dart's `%` keeps the divisor's sign (floor modulo), so this is
/// spelled out: `a - trunc(a/b) * b`.
LispyValue remainder(List<LispyValue> args) {
  if (args.length != 2) {
    throw _arityError('remainder', 2, args.length);
  }
  final a = _asInt('remainder', args[0]);
  final b = _asInt('remainder', args[1]);
  if (b == 0) {
    throw const TypeError('remainder: division by zero');
  }
  // No MIN/-1 check: asInt ranges over ±2^60, never i64::MIN
  // (Rust's checked_rem returns None here only because the
  // division would), so the arm is dead on every input.
  return _boxIntChecked('remainder', a - (a ~/ b) * b);
}

/// `(modulo a b)` — sign matches divisor (LANG52).
///
/// One adjustment step over truncating remainder: if the remainder
/// is nonzero with a different sign than the divisor, add `b`.
/// The addition provably cannot overflow (|r| < |b|, opposite
/// signs), mirroring the reference's unreachable `checked_add`
/// fallback.
LispyValue modulo(List<LispyValue> args) {
  if (args.length != 2) {
    throw _arityError('modulo', 2, args.length);
  }
  final a = _asInt('modulo', args[0]);
  final b = _asInt('modulo', args[1]);
  if (b == 0) {
    throw const TypeError('modulo: division by zero');
  }
  // No MIN/-1 check: asInt ranges over ±2^60, never i64::MIN,
  // so the reference's checked arm is dead on every input.
  final r = a - (a ~/ b) * b;
  final m = r != 0 && (r < 0) != (b < 0) ? r + b : r;
  return _boxIntChecked('modulo', m);
}

/// `(cons car cdr)` — allocate a cons cell.
LispyValue cons(List<LispyValue> args) {
  if (args.length != 2) {
    throw _arityError('cons', 2, args.length);
  }
  return heap.allocCons(args[0], args[1]);
}

/// `(car p)` — first element of a pair.
LispyValue car(List<LispyValue> args) {
  if (args.length != 1) {
    throw _arityError('car', 1, args.length);
  }
  final v = heap.car(args[0]);
  if (v == null) {
    throw TypeError('car expects a pair, got ${args[0]}');
  }
  return v;
}

/// `(cdr p)` — rest of a pair.
LispyValue cdr(List<LispyValue> args) {
  if (args.length != 1) {
    throw _arityError('cdr', 1, args.length);
  }
  final v = heap.cdr(args[0]);
  if (v == null) {
    throw TypeError('cdr expects a pair, got ${args[0]}');
  }
  return v;
}

/// `(null? x)` — true iff `x` is `nil`.
LispyValue nullP(List<LispyValue> args) {
  if (args.length != 1) {
    throw _arityError('null?', 1, args.length);
  }
  return LispyValue.fromBool(args[0].isNil());
}

/// `(pair? x)` — true iff `x` is a cons cell.
LispyValue pairP(List<LispyValue> args) {
  if (args.length != 1) {
    throw _arityError('pair?', 1, args.length);
  }
  return LispyValue.fromBool(heap.isCons(args[0]));
}

/// `(number? x)` — true iff `x` is an integer.
LispyValue numberP(List<LispyValue> args) {
  if (args.length != 1) {
    throw _arityError('number?', 1, args.length);
  }
  return LispyValue.fromBool(args[0].isInt());
}

/// `(symbol? x)` — true iff `x` is an interned symbol.
LispyValue symbolP(List<LispyValue> args) {
  if (args.length != 1) {
    throw _arityError('symbol?', 1, args.length);
  }
  return LispyValue.fromBool(args[0].isSymbol());
}

/// `(boolean? x)` — true iff `x` is `#t` or `#f` (LANG52).
LispyValue booleanP(List<LispyValue> args) {
  if (args.length != 1) {
    throw _arityError('boolean?', 1, args.length);
  }
  return LispyValue.fromBool(args[0].isBool());
}

/// Structural equality used by `equal?` and `assoc`.
///
/// Iterative work-stack (never recursive) with a 4096-pair DoS
/// cap; returns false past the cap (safe-conservative).
bool valuesEqual(LispyValue a, LispyValue b) {
  const maxPairs = 4096;
  final work = [(a, b)];
  while (work.isNotEmpty) {
    final (x, y) = work.removeLast();
    // Fast path: bitwise equality covers all immediates.
    if (x.bits == y.bits) {
      continue;
    }
    // Depth / DoS guard.
    if (work.length >= maxPairs) {
      return false;
    }
    if (heap.isCons(x) && heap.isCons(y)) {
      // Non-null by the isCons checks above.
      final ca = heap.car(x)!;
      final da = heap.cdr(x)!;
      final cb = heap.car(y)!;
      final db = heap.cdr(y)!;
      work.add((ca, cb));
      work.add((da, db));
      continue;
    }
    if (heap.isString(x) && heap.isString(y)) {
      // Non-null by the isString checks above.
      final ab = heap.stringBytes(x)!;
      final bb = heap.stringBytes(y)!;
      if (_bytesEqual(ab, bb)) {
        continue;
      }
      return false;
    }
    // Different types — not equal.
    return false;
  }
  return true;
}

bool _bytesEqual(List<int> a, List<int> b) {
  if (a.length != b.length) {
    return false;
  }
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) {
      return false;
    }
  }
  return true;
}

/// `(not x)` — logical negation (LANG52).
LispyValue not(List<LispyValue> args) {
  if (args.length != 1) {
    throw _arityError('not', 1, args.length);
  }
  return LispyValue.fromBool(!args[0].isTruthy());
}

/// `(equal? a b)` — structural equality (LANG52).
LispyValue equalP(List<LispyValue> args) {
  if (args.length != 2) {
    throw _arityError('equal?', 2, args.length);
  }
  return LispyValue.fromBool(valuesEqual(args[0], args[1]));
}

/// `(list a b c ...)` — construct a proper list (LANG52).
LispyValue list(List<LispyValue> args) {
  var result = LispyValue.nil;
  for (final a in args.reversed) {
    result = heap.allocCons(a, result);
  }
  return result;
}

/// `(list? x)` — true iff `x` is a proper list (LANG52).
LispyValue listP(List<LispyValue> args) {
  if (args.length != 1) {
    throw _arityError('list?', 1, args.length);
  }
  var cur = args[0];
  while (true) {
    if (cur.isNil()) {
      return LispyValue.trueValue;
    }
    if (!heap.isCons(cur)) {
      return LispyValue.falseValue;
    }
    cur = heap.cdr(cur)!;
  }
}

/// `(length lst)` — number of elements (LANG52).
LispyValue length(List<LispyValue> args) {
  if (args.length != 1) {
    throw _arityError('length', 1, args.length);
  }
  var cur = args[0];
  var n = 0;
  while (true) {
    if (cur.isNil()) {
      return _boxIntChecked('length', n);
    }
    if (!heap.isCons(cur)) {
      throw const TypeError('length: not a proper list');
    }
    cur = heap.cdr(cur)!;
    n += 1;
  }
}

/// `(append lst1 lst2)` — concatenate two proper lists (LANG52).
LispyValue append(List<LispyValue> args) {
  if (args.length != 2) {
    throw _arityError('append', 2, args.length);
  }
  final items = <LispyValue>[];
  var cur = args[0];
  while (true) {
    if (cur.isNil()) {
      break;
    }
    if (!heap.isCons(cur)) {
      throw const TypeError('append: first argument is not a proper list');
    }
    items.add(heap.car(cur)!);
    cur = heap.cdr(cur)!;
  }
  var result = args[1];
  for (final item in items.reversed) {
    result = heap.allocCons(item, result);
  }
  return result;
}

/// `(reverse lst)` — reverse a proper list (LANG52).
LispyValue reverse(List<LispyValue> args) {
  if (args.length != 1) {
    throw _arityError('reverse', 1, args.length);
  }
  var result = LispyValue.nil;
  var cur = args[0];
  while (true) {
    if (cur.isNil()) {
      return result;
    }
    if (!heap.isCons(cur)) {
      throw const TypeError('reverse: not a proper list');
    }
    result = heap.allocCons(heap.car(cur)!, result);
    cur = heap.cdr(cur)!;
  }
}

/// `(list-ref lst i)` — 0-indexed element access (LANG52).
LispyValue listRef(List<LispyValue> args) {
  if (args.length != 2) {
    throw _arityError('list-ref', 2, args.length);
  }
  final idx = _asInt('list-ref', args[1]);
  if (idx < 0) {
    throw TypeError('list-ref: index $idx is negative');
  }
  var cur = args[0];
  var remaining = idx;
  while (true) {
    if (!heap.isCons(cur)) {
      throw TypeError('list-ref: index $idx out of bounds');
    }
    if (remaining == 0) {
      return heap.car(cur)!;
    }
    cur = heap.cdr(cur)!;
    remaining -= 1;
  }
}

/// `(assoc key alist)` — alist lookup with `equal?` keys (LANG52).
LispyValue assoc(List<LispyValue> args) {
  if (args.length != 2) {
    throw _arityError('assoc', 2, args.length);
  }
  final key = args[0];
  var cur = args[1];
  while (true) {
    if (cur.isNil()) {
      return LispyValue.falseValue;
    }
    if (!heap.isCons(cur)) {
      throw const TypeError('assoc: second argument is not a proper list');
    }
    final pair = heap.car(cur)!;
    if (heap.isCons(pair)) {
      final pairKey = heap.car(pair)!;
      if (valuesEqual(key, pairKey)) {
        return pair;
      }
    }
    cur = heap.cdr(cur)!;
  }
}

/// `(symbol-append sym1 sym2)` — intern the concatenated names (LANG52).
LispyValue symbolAppend(List<LispyValue> args) {
  if (args.length != 2) {
    throw _arityError('symbol-append', 2, args.length);
  }
  final id1 = args[0].asSymbol();
  if (id1 == null) {
    throw TypeError(
        'symbol-append: first arg must be a symbol, got ${args[0]}');
  }
  final id2 = args[1].asSymbol();
  if (id2 == null) {
    throw TypeError(
        'symbol-append: second arg must be a symbol, got ${args[1]}');
  }
  final name1 = intern.nameOf(id1);
  if (name1 == null) {
    throw TypeError('symbol-append: unknown symbol id SymbolId(${id1.value})');
  }
  final name2 = intern.nameOf(id2);
  if (name2 == null) {
    throw TypeError('symbol-append: unknown symbol id SymbolId(${id2.value})');
  }
  return LispyValue.symbol(intern.intern(name1 + name2));
}

/// `(_move x)` — return `x` unchanged.
LispyValue move_(List<LispyValue> args) {
  if (args.length != 1) {
    throw _arityError('_move', 1, args.length);
  }
  return args[0];
}

/// `(dyn_nil)` — return the nil singleton.
LispyValue dynNil(List<LispyValue> args) {
  if (args.isNotEmpty) {
    throw _arityError('dyn_nil', 0, args.length);
  }
  return LispyValue.nil;
}

/// `(dyn_symbol name)` — identity-with-type-check for symbols.
LispyValue dynSymbol(List<LispyValue> args) {
  if (args.length != 1) {
    throw _arityError('dyn_symbol', 1, args.length);
  }
  if (!args[0].isSymbol()) {
    throw TypeError('dyn_symbol: expected symbol arg, got ${args[0]}');
  }
  return args[0];
}

/// `(make_closure name capture0 ...)` — allocate a closure.
LispyValue makeClosure(List<LispyValue> args) {
  if (args.isEmpty) {
    throw const TypeError(
        'make_closure: expected at least 1 arg (function name)');
  }
  final nameId = args[0].asSymbol();
  if (nameId == null) {
    throw TypeError('make_closure: expected symbol name, got ${args[0]}');
  }
  return heap.allocClosure(nameId, args.sublist(1));
}

/// `(make_builtin_closure name)` — wrap a builtin reference.
LispyValue makeBuiltinClosure(List<LispyValue> args) {
  if (args.length != 1) {
    throw _arityError('make_builtin_closure', 1, args.length);
  }
  final nameId = args[0].asSymbol();
  if (nameId == null) {
    throw TypeError(
        'make_builtin_closure: expected symbol name, got ${args[0]}');
  }
  return heap.allocBuiltinClosure(nameId);
}

List<int> _asStrBytes(String name, LispyValue v) {
  final bytes = heap.stringBytes(v);
  if (bytes == null) {
    throw TypeError('$name: expected String, got $v');
  }
  return bytes;
}

/// Count Unicode code points, falling back to the byte count for
/// invalid UTF-8 (a useful value over a panic).
int _countCodepoints(List<int> bytes) {
  try {
    return _decodeUtf8(bytes).runes.length;
  } on FormatException {
    return bytes.length;
  }
}

/// Byte offset of the n-th code-point boundary, or null past the end.
int? _byteOffsetOfNthCodepoint(List<int> bytes, int n) {
  try {
    final runes = _decodeUtf8(bytes).runes.toList();
    if (n > runes.length) {
      return null;
    }
    return utf8.encode(String.fromCharCodes(runes.take(n))).length;
  } on FormatException {
    // Byte-mode fallback.
    if (n <= bytes.length) {
      return n;
    }
    return null;
  }
}

/// `(string? v)` — type predicate (LANG47).
LispyValue stringP(List<LispyValue> args) {
  if (args.length != 1) {
    throw _arityError('string?', 1, args.length);
  }
  return LispyValue.fromBool(heap.isString(args[0]));
}

/// `(string-length s)` — number of code points (LANG47).
LispyValue stringLength(List<LispyValue> args) {
  if (args.length != 1) {
    throw _arityError('string-length', 1, args.length);
  }
  final bytes = _asStrBytes('string-length', args[0]);
  return _boxIntChecked('string-length', _countCodepoints(bytes));
}

/// `(string-ref s i)` — i-th code point as an integer (LANG47).
LispyValue stringRef(List<LispyValue> args) {
  if (args.length != 2) {
    throw _arityError('string-ref', 2, args.length);
  }
  final bytes = _asStrBytes('string-ref', args[0]);
  final idx = _asInt('string-ref', args[1]);
  if (idx < 0) {
    throw _trap(_trapBounds);
  }
  int cp;
  try {
    final runes = _decodeUtf8(bytes).runes.toList();
    if (idx >= runes.length) {
      throw _trap(_trapBounds);
    }
    cp = runes[idx];
  } on FormatException {
    // Byte-mode fallback.
    if (idx >= bytes.length) {
      throw _trap(_trapBounds);
    }
    cp = bytes[idx];
  }
  return LispyValue.fromInt(cp);
}

/// `(substring s start end)` — slice [start, end) by code points (LANG47).
LispyValue substring(List<LispyValue> args) {
  if (args.length != 3) {
    throw _arityError('substring', 3, args.length);
  }
  final bytes = _asStrBytes('substring', args[0]);
  final start = _asInt('substring', args[1]);
  final end = _asInt('substring', args[2]);
  if (start < 0 || end < 0) {
    throw _trap(_trapBounds);
  }
  if (end < start) {
    throw _trap(_trapBounds);
  }
  final byteStart = _byteOffsetOfNthCodepoint(bytes, start);
  if (byteStart == null) {
    throw _trap(_trapBounds);
  }
  final byteEnd = _byteOffsetOfNthCodepoint(bytes, end);
  if (byteEnd == null) {
    throw _trap(_trapBounds);
  }
  return heap.allocString(bytes.sublist(byteStart, byteEnd));
}

/// `(string-append s1 s2)` — concatenate (LANG47).
LispyValue stringAppend(List<LispyValue> args) =>
    stringAppendWithin(args, strMaxBytes);

/// `(string-append s1 s2)` under an explicit byte ceiling.
///
/// Traps ([Trap.Overflow]) when the result would exceed the
/// ceiling, checked before allocating. A ceiling above
/// [strMaxBytes] is clamped to it.
LispyValue stringAppendWithin(List<LispyValue> args, int ceiling) {
  if (args.length != 2) {
    throw _arityError('string-append', 2, args.length);
  }
  final a = _asStrBytes('string-append', args[0]);
  final b = _asStrBytes('string-append', args[1]);
  final capped = ceiling < strMaxBytes ? ceiling : strMaxBytes;
  if (b.length > capped || a.length > capped - b.length) {
    throw _trap(_trapOverflow);
  }
  return heap.allocString([...a, ...b]);
}

/// `(make-string n ch)` — `n` copies of code point `ch` (LANG47).
LispyValue makeString(List<LispyValue> args) =>
    makeStringWithin(args, strMaxBytes);

/// `(make-string n ch)` under an explicit byte ceiling.
LispyValue makeStringWithin(List<LispyValue> args, int ceiling) {
  if (args.length != 2) {
    throw _arityError('make-string', 2, args.length);
  }
  final n = _asInt('make-string', args[0]);
  final ch = _asInt('make-string', args[1]);
  if (n < 0) {
    throw TypeError('make-string: length $n is negative');
  }
  if (ch < 0 || ch > 0x10FFFF || (ch >= 0xD800 && ch <= 0xDFFF)) {
    throw TypeError('make-string: $ch is not a valid Unicode code point');
  }
  final capped = ceiling < strMaxBytes ? ceiling : strMaxBytes;
  final charLen = utf8.encode(String.fromCharCode(ch)).length;
  // n ≤ 2⁶⁰−1 and charLen ≤ 4, so the product fits int64.
  if (n * charLen > capped) {
    throw _trap(_trapOverflow);
  }
  return heap
      .allocString(utf8.encode(String.fromCharCodes(List.filled(n, ch))));
}

/// `(string=? s1 s2)` — byte-for-byte equality (LANG47).
LispyValue stringEqP(List<LispyValue> args) {
  if (args.length != 2) {
    throw _arityError('string=?', 2, args.length);
  }
  final a = _asStrBytes('string=?', args[0]);
  final b = _asStrBytes('string=?', args[1]);
  return LispyValue.fromBool(_bytesEqual(a, b));
}

/// `(string<? s1 s2)` — lexicographic less-than (LANG47).
LispyValue stringLtP(List<LispyValue> args) {
  if (args.length != 2) {
    throw _arityError('string<?', 2, args.length);
  }
  final a = _asStrBytes('string<?', args[0]);
  final b = _asStrBytes('string<?', args[1]);
  return LispyValue.fromBool(_lexLess(a, b));
}

/// `(string>? s1 s2)` — lexicographic greater-than (LANG47).
LispyValue stringGtP(List<LispyValue> args) {
  if (args.length != 2) {
    throw _arityError('string>?', 2, args.length);
  }
  final a = _asStrBytes('string>?', args[0]);
  final b = _asStrBytes('string>?', args[1]);
  return LispyValue.fromBool(_lexLess(b, a));
}

/// Lexicographic (memcmp-order) less-than over byte lists.
bool _lexLess(List<int> a, List<int> b) {
  final n = a.length < b.length ? a.length : b.length;
  for (var i = 0; i < n; i++) {
    if (a[i] != b[i]) {
      return a[i] < b[i];
    }
  }
  return a.length < b.length;
}

/// `(number->string n)` — decimal representation (LANG47).
LispyValue numberToString(List<LispyValue> args) {
  if (args.length != 1) {
    throw _arityError('number->string', 1, args.length);
  }
  final n = _asInt('number->string', args[0]);
  return heap.allocString(utf8.encode('$n'));
}

/// `(string->number s)` — parse decimal integer, or `#f` (LANG47).
LispyValue stringToNumber(List<LispyValue> args) {
  if (args.length != 1) {
    throw _arityError('string->number', 1, args.length);
  }
  final bytes = _asStrBytes('string->number', args[0]);
  String s;
  try {
    s = _decodeUtf8(bytes);
  } on FormatException {
    s = '';
  }
  final t = _trimRustWhitespace(s);
  // Rust's `parse::<i64>` takes an optional sign plus ASCII digits
  // only; Dart's tryParse would also swallow a U+FEFF the trim
  // leaves behind, so match the shape first.
  if (!RegExp(r'^[+-]?[0-9]+$').hasMatch(t)) {
    return LispyValue.falseValue;
  }
  final n = int.tryParse(t);
  if (n == null) {
    return LispyValue.falseValue;
  }
  return _boxIntChecked('string->number', n);
}

/// Trim exactly Rust's `char::is_whitespace` set (verified by probe:
/// 0x09–0x0D, 0x20, 0x85, 0xA0, 0x1680, 0x2000–0x200A, 0x2028,
/// 0x2029, 0x202F, 0x205F, 0x3000; nothing above U+3000; FEFF and
/// U+180E excluded). Dart's own trim differs on several of these.
String _trimRustWhitespace(String s) {
  var start = 0;
  var end = s.length;
  while (start < end && _isRustWhitespace(s.codeUnitAt(start))) {
    start++;
  }
  while (end > start && _isRustWhitespace(s.codeUnitAt(end - 1))) {
    end--;
  }
  return s.substring(start, end);
}

bool _isRustWhitespace(int c) {
  if (c >= 0x09 && c <= 0x0D) {
    return true;
  }
  if (c == 0x20 || c == 0x85 || c == 0xA0 || c == 0x1680) {
    return true;
  }
  if (c >= 0x2000 && c <= 0x200A) {
    return true;
  }
  return c == 0x2028 ||
      c == 0x2029 ||
      c == 0x202F ||
      c == 0x205F ||
      c == 0x3000;
}

/// `(string->symbol s)` — intern the string as a symbol (LANG47).
LispyValue stringToSymbol(List<LispyValue> args) {
  if (args.length != 1) {
    throw _arityError('string->symbol', 1, args.length);
  }
  final bytes = _asStrBytes('string->symbol', args[0]);
  String s;
  try {
    s = _decodeUtf8(bytes);
  } on FormatException {
    throw const TypeError('string->symbol: string is not valid UTF-8');
  }
  return LispyValue.symbol(intern.intern(s));
}

/// `(symbol->string sym)` — the symbol's name as a string (LANG47).
LispyValue symbolToString(List<LispyValue> args) {
  if (args.length != 1) {
    throw _arityError('symbol->string', 1, args.length);
  }
  final id = args[0].asSymbol();
  if (id == null) {
    throw TypeError('symbol->string: expected symbol, got ${args[0]}');
  }
  final name = intern.nameOf(id);
  if (name == null) {
    throw TypeError('symbol->string: unknown symbol id SymbolId(${id.value})');
  }
  return heap.allocString(utf8.encode(name));
}

/// Extract a code-point integer, range-checked to 0..0x10FFFF.
int _asCodepoint(String name, LispyValue v) {
  final n = _asInt(name, v);
  if (n < 0 || n > 0x10FFFF) {
    throw TypeError('$name: $n is not a valid Unicode code point');
  }
  return n;
}

bool _isAlpha(int cp) =>
    (cp >= 0x61 && cp <= 0x7A) || (cp >= 0x41 && cp <= 0x5A);

bool _isDigit(int cp) => cp >= 0x30 && cp <= 0x39;

bool _isUpper(int cp) => cp >= 0x41 && cp <= 0x5A;

bool _isLower(int cp) => cp >= 0x61 && cp <= 0x7A;

/// `(char-alphabetic? code)` — ASCII letter? (LANG47).
LispyValue charAlphabeticP(List<LispyValue> args) {
  if (args.length != 1) {
    throw _arityError('char-alphabetic?', 1, args.length);
  }
  return LispyValue.fromBool(
      _isAlpha(_asCodepoint('char-alphabetic?', args[0])));
}

/// `(char-numeric? code)` — ASCII digit? (LANG47).
LispyValue charNumericP(List<LispyValue> args) {
  if (args.length != 1) {
    throw _arityError('char-numeric?', 1, args.length);
  }
  return LispyValue.fromBool(_isDigit(_asCodepoint('char-numeric?', args[0])));
}

/// `(char-whitespace? code)` — space/tab/newline/CR/FF/VT? (LANG47).
LispyValue charWhitespaceP(List<LispyValue> args) {
  if (args.length != 1) {
    throw _arityError('char-whitespace?', 1, args.length);
  }
  final cp = _asCodepoint('char-whitespace?', args[0]);
  return LispyValue.fromBool(
      cp == 9 || cp == 10 || cp == 11 || cp == 12 || cp == 13 || cp == 32);
}

/// `(char-upper-case? code)` — ASCII uppercase? (LANG47).
LispyValue charUpperCaseP(List<LispyValue> args) {
  if (args.length != 1) {
    throw _arityError('char-upper-case?', 1, args.length);
  }
  return LispyValue.fromBool(
      _isUpper(_asCodepoint('char-upper-case?', args[0])));
}

/// `(char-lower-case? code)` — ASCII lowercase? (LANG47).
LispyValue charLowerCaseP(List<LispyValue> args) {
  if (args.length != 1) {
    throw _arityError('char-lower-case?', 1, args.length);
  }
  return LispyValue.fromBool(
      _isLower(_asCodepoint('char-lower-case?', args[0])));
}

/// `(char->integer code)` — identity in this encoding (LANG47).
LispyValue charToInteger(List<LispyValue> args) {
  if (args.length != 1) {
    throw _arityError('char->integer', 1, args.length);
  }
  _asCodepoint('char->integer', args[0]);
  return args[0];
}

/// `(integer->char n)` — identity in this encoding (LANG47).
LispyValue integerToChar(List<LispyValue> args) {
  if (args.length != 1) {
    throw _arityError('integer->char', 1, args.length);
  }
  _asCodepoint('integer->char', args[0]);
  return args[0];
}

/// `(char-upcase code)` — ASCII uppercase (LANG47).
LispyValue charUpcase(List<LispyValue> args) {
  if (args.length != 1) {
    throw _arityError('char-upcase', 1, args.length);
  }
  final cp = _asCodepoint('char-upcase', args[0]);
  return LispyValue.fromInt(_isLower(cp) ? cp - 32 : cp);
}

/// `(char-downcase code)` — ASCII lowercase (LANG47).
LispyValue charDowncase(List<LispyValue> args) {
  if (args.length != 1) {
    throw _arityError('char-downcase', 1, args.length);
  }
  final cp = _asCodepoint('char-downcase', args[0]);
  return LispyValue.fromInt(_isUpper(cp) ? cp + 32 : cp);
}

/// `(print x)` — write `x` to stdout (plus newline), return `nil`.
///
/// Named `print` for reference fidelity; implemented via
/// `core.print` since the name shadows `dart:core`'s here.
LispyValue print(List<LispyValue> args) {
  if (args.length != 1) {
    throw _arityError('print', 1, args.length);
  }
  stdout.writeln(args[0]);
  return LispyValue.nil;
}
