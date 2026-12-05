/// `LispyBinding` — concrete `LangBinding` for Lisp/Scheme/Twig/Clojure.
///
/// The Dart lane of the reference `binding` module: type and
/// identity queries, heap tracing, dispatch (errors only in PR 2),
/// builtin resolution, and deopt materialisation.
///
/// Trait statics become instance methods; `Result` returns throw
/// [RuntimeError]; raw pointers become object references.
library;

import 'dart:typed_data';

import 'package:coding_adventures_lang_runtime_core/lang_runtime_core.dart';

import 'builtins.dart' as builtins;
import 'heap.dart';
import 'value.dart';

/// Per-language class identifier returned by [LispyBinding.classOf].
enum LispyClass {
  /// An immediate integer.
  int,

  /// The `nil` singleton.
  nil,

  /// `#t` or `#f`.
  bool,

  /// An interned symbol.
  symbol,

  /// A heap-allocated cons cell.
  cons,

  /// A heap-allocated closure.
  closure,

  /// A heap-allocated UTF-8 string (LANG47).
  string;

  /// Convert to LANG20's universal [ClassId] for IC keying.
  /// Stable: Int=10, Nil=11, ….
  ClassId toClassId() => switch (this) {
        LispyClass.int => const ClassId(10),
        LispyClass.nil => const ClassId(11),
        LispyClass.bool => const ClassId(12),
        LispyClass.symbol => const ClassId(13),
        LispyClass.cons => const ClassId(classCons),
        LispyClass.closure => const ClassId(classClosure),
        LispyClass.string => const ClassId(classString),
      };
}

/// Lispy IC entry: keyed on the value's `type_tag`, stores a
/// resolved target pointer.
class LispyICEntry {
  /// Create an entry.
  const LispyICEntry({required this.tag, required this.target});

  /// The type tag this entry was warmed for.
  final int tag;

  /// Resolved target — opaque pointer the codegen interprets.
  final int target;

  @override
  bool operator ==(Object other) =>
      other is LispyICEntry && other.tag == tag && other.target == target;

  @override
  int get hashCode => Object.hash(tag, target);
}

/// The binding for Lisp / Scheme / Twig / Clojure frontends.
///
/// Stateless — all per-process state lives in dedicated modules.
class LispyBinding extends LangBinding<LispyValue, LispyClass, LispyICEntry> {
  /// Create the binding.
  const LispyBinding();

  @override
  bool operator ==(Object other) => other is LispyBinding;

  @override
  int get hashCode => runtimeType.hashCode;

  @override
  String toString() => 'LispyBinding';

  @override
  String get languageName => 'lispy';

  @override
  int typeTag(LispyValue value) {
    // For immediates, the low 3 tag bits *are* the type tag. For
    // heap values, the class id from the header distinguishes Cons
    // from Closure without re-dereferencing.
    final header = headerOf(value);
    if (header != null) {
      return header.classOrKind;
    }
    return value.tag();
  }

  @override
  LispyClass? classOf(LispyValue value) {
    if (value.isInt()) {
      return LispyClass.int;
    }
    if (value.isNil()) {
      return LispyClass.nil;
    }
    if (value.isBool()) {
      return LispyClass.bool;
    }
    if (value.isSymbol()) {
      return LispyClass.symbol;
    }
    if (isCons(value)) {
      return LispyClass.cons;
    }
    if (isClosure(value)) {
      return LispyClass.closure;
    }
    if (isString(value)) {
      return LispyClass.string;
    }
    return null;
  }

  @override
  bool isTruthy(LispyValue value) => value.isTruthy();

  @override
  bool equal(LispyValue a, LispyValue b) {
    // Structural equality. Immediates compare by bits; cons cells
    // recurse on car / cdr. Closures compare by identity.
    if (a.bits == b.bits) {
      return true;
    }
    if (isCons(a) && isCons(b)) {
      return equal(car(a)!, car(b)!) && equal(cdr(a)!, cdr(b)!);
    }
    // String equality: byte-for-byte comparison (LANG47).
    if (isString(a) && isString(b)) {
      final aBytes = stringBytes(a)!;
      final bBytes = stringBytes(b)!;
      return _bytesEqual(aBytes, bBytes);
    }
    return false;
  }

  @override
  bool identical(LispyValue a, LispyValue b) => a.bits == b.bits;

  @override
  int hash(LispyValue value) {
    // The reference hashes the bits with a *randomized* SipHash, so
    // exact values differ every run by design and cannot be
    // matched. The identity hash preserves the tested properties
    // (deterministic, distinct inputs differ).
    return value.bits;
  }

  @override
  void traceObject(ObjectHeader objHeader, ValueVisitor visitor) {
    // Dispatch on the header's class id.
    if (objHeader.classOrKind == classCons) {
      final cell = payloadForHeader(objHeader);
      if (cell is ConsCell) {
        visitor.visitValue(cell.car.bits);
        visitor.visitValue(cell.cdr.bits);
      }
    } else if (objHeader.classOrKind == classClosure) {
      final clos = payloadForHeader(objHeader);
      if (clos is Closure) {
        for (final cap in clos.captures) {
          visitor.visitValue(cap.bits);
        }
      }
    } else {
      // Strings carry no references; unknown classes are
      // defensively ignored rather than panicking.
    }
  }

  @override
  void traceValue(LispyValue value, ValueVisitor visitor) {
    if (value.isHeap()) {
      visitor.visitValue(value.bits);
    }
  }

  @override
  LispyValue applyCallable(LispyValue callable, List<LispyValue> args,
      DispatchCx<LangBinding<LispyValue, LispyClass, LispyICEntry>> cx) {
    if (!isClosure(callable)) {
      throw const NotCallable();
    }
    throw const Custom(
        'apply_callable: closure dispatch lands in PR 4 (vm-core wiring)');
  }

  @override
  LispyValue sendMessage(
      LispyValue receiver,
      SymbolId selector,
      List<LispyValue> args,
      InlineCache<LispyICEntry> ic,
      DispatchCx<LangBinding<LispyValue, LispyClass, LispyICEntry>> cx) {
    throw NoSuchMethod(selector: selector);
  }

  @override
  LispyValue loadProperty(
          LispyValue obj, SymbolId key, InlineCache<LispyICEntry> ic) =>
      throw NoSuchProperty(key: key);

  @override
  void storeProperty(LispyValue obj, SymbolId key, LispyValue val,
          InlineCache<LispyICEntry> ic) =>
      throw NoSuchProperty(key: key);

  @override
  BuiltinFn<LispyValue>? resolveBuiltin(String name) {
    switch (name) {
      case '+':
        return builtins.add;
      case '-':
        return builtins.sub;
      case '*':
        return builtins.mul;
      case '/':
        return builtins.div;
      case '=':
        return builtins.eq;
      case '<':
        return builtins.lt;
      case '>':
        return builtins.gt;
      case 'cons':
        return builtins.cons;
      case 'car':
        return builtins.car;
      case 'cdr':
        return builtins.cdr;
      case 'null?':
        return builtins.nullP;
      case 'pair?':
        return builtins.pairP;
      case 'number?':
        return builtins.numberP;
      case 'symbol?':
        return builtins.symbolP;
      case 'print':
        return builtins.print;
      case '_move':
        return builtins.move_;
      case 'dyn_nil':
        return builtins.dynNil;
      case 'dyn_symbol':
        return builtins.dynSymbol;
      case 'make_closure':
        return builtins.makeClosure;
      case 'make_builtin_closure':
        return builtins.makeBuiltinClosure;
      case 'string?':
        return builtins.stringP;
      case 'string-length':
        return builtins.stringLength;
      case 'string-ref':
        return builtins.stringRef;
      case 'substring':
        return builtins.substring;
      case 'string-append':
        return builtins.stringAppend;
      case 'make-string':
        return builtins.makeString;
      case 'string=?':
        return builtins.stringEqP;
      case 'string<?':
        return builtins.stringLtP;
      case 'string>?':
        return builtins.stringGtP;
      case 'number->string':
        return builtins.numberToString;
      case 'string->number':
        return builtins.stringToNumber;
      case 'string->symbol':
        return builtins.stringToSymbol;
      case 'symbol->string':
        return builtins.symbolToString;
      case 'char-alphabetic?':
        return builtins.charAlphabeticP;
      case 'char-numeric?':
        return builtins.charNumericP;
      case 'char-whitespace?':
        return builtins.charWhitespaceP;
      case 'char-upper-case?':
        return builtins.charUpperCaseP;
      case 'char-lower-case?':
        return builtins.charLowerCaseP;
      case 'char->integer':
        return builtins.charToInteger;
      case 'integer->char':
        return builtins.integerToChar;
      case 'char-upcase':
        return builtins.charUpcase;
      case 'char-downcase':
        return builtins.charDowncase;
      case '<=':
        return builtins.le;
      case '>=':
        return builtins.ge;
      case 'quotient':
        return builtins.quotient;
      case 'remainder':
        return builtins.remainder;
      case 'modulo':
        return builtins.modulo;
      case 'not':
        return builtins.not;
      case 'boolean?':
        return builtins.booleanP;
      case 'equal?':
        return builtins.equalP;
      case 'list':
        return builtins.list;
      case 'list?':
        return builtins.listP;
      case 'length':
        return builtins.length;
      case 'append':
        return builtins.append;
      case 'reverse':
        return builtins.reverse;
      case 'list-ref':
        return builtins.listRef;
      case 'assoc':
        return builtins.assoc;
      case 'symbol-append':
        return builtins.symbolAppend;
      default:
        return null;
    }
  }

  @override
  LispyValue materializeValue(BoxedReprToken repr, int locationValue) {
    switch (repr) {
      case BoxedRef():
        return LispyValue.fromRawBits(locationValue);
      case I64Unboxed():
        return LispyValue.fromInt(locationValue);
      case F64Unboxed():
        return LispyValue.fromInt(
            _saturatingDoubleToInt(_bitsToDouble(locationValue)));
      case BoolUnboxed():
        return LispyValue.fromBool(locationValue & 1 != 0);
      case DerivedPtr():
        // Clear the low 3 bits before OR'ing the tag so non-aligned
        // derived offsets can't corrupt the address.
        return LispyValue.fromRawBits((locationValue & ~tagBits) | tagHeap);
    }
  }

  @override
  (BoxedReprToken, int) boxValue(LispyValue value) =>
      (const BoxedRef(), value.bits);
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

/// Reinterpret [bits] as an IEEE 754 double.
double _bitsToDouble(int bits) {
  final data = ByteData(8)..setInt64(0, bits);
  return data.getFloat64(0);
}

/// Truncating double→int with Rust `as` saturation semantics
/// (NaN→0, overflow→MIN/MAX).
int _saturatingDoubleToInt(double v) {
  if (v.isNaN) {
    return 0;
  }
  if (v >= 9223372036854775808.0) {
    return 9223372036854775807;
  }
  if (v < -9223372036854775808.0) {
    return -9223372036854775808;
  }
  return v.toInt();
}
