/// The `LangBinding` contract — every language's plug-in surface.
///
/// The Dart lane of the reference `binding` module.
///
/// Dart adaptations of the trait shape (behavior is unchanged):
/// associated types become the class type parameters
/// `<Value, ClassRef, ICEntry>`; the trait's static methods become
/// instance methods (Dart has no abstract statics); `LANGUAGE_NAME`
/// becomes the [LangBinding.languageName] getter; `Result<T, E>`
/// returns become `T` returns that throw [RuntimeError]; raw
/// pointers become object references.
library;

import 'deopt.dart';
import 'error.dart';
import 'ic.dart';
import 'object.dart';
import 'value.dart';
import 'visitor.dart';

/// Handler signature for a builtin: resolved once by name, then
/// called directly. Throws [RuntimeError] on failure.
typedef BuiltinFn<Value> = Value Function(List<Value> args);

/// Context handed to dispatch methods so the binding can re-enter
/// the runtime.
///
/// PR 1 ships an opaque skeleton: the class exists so signatures
/// lock in, but it has no useful members yet.
class DispatchCx<L extends LangBinding<dynamic, dynamic, dynamic>> {
  DispatchCx._();

  /// Construct an opaque, empty context. Used by tests today; the
  /// runtime will own real construction once wired in.
  factory DispatchCx.forTest() => DispatchCx<L>._();

  @override
  String toString() => 'DispatchCx {…}';
}

/// The contract every language frontend implements to plug into
/// the LANG pipeline: 15 methods plus [languageName].
///
/// Only [finalize] and [invalidateIcs] carry defaults (no-ops);
/// every other method is required.
abstract class LangBinding<Value, ClassRef, ICEntry> {
  /// Const constructor so implementations can be constant.
  const LangBinding();

  /// Stable language identifier (lower-snake-case, ASCII only).
  String get languageName;

  /// Per-language type tag for [value]. Must be cheap.
  int typeTag(Value value);

  /// The class of [value], or null for immediates.
  ClassRef? classOf(Value value);

  /// Truthiness for `if` / `jmp_if_*`. Required — no default.
  bool isTruthy(Value value);

  /// Structural equality.
  bool equal(Value a, Value b);

  /// Identity equality. Required — no default.
  bool identical(Value a, Value b);

  /// Hash for keying.
  int hash(Value value);

  /// Walk every reference reachable from this object's payload.
  void traceObject(ObjectHeader objHeader, ValueVisitor visitor);

  /// Walk references reachable from [value] directly.
  void traceValue(Value value, ValueVisitor visitor);

  /// Optional object finalizer. Default: no-op.
  void finalize(ObjectHeader objHeader) {}

  /// Apply a callable value to arguments. Throws [RuntimeError].
  Value applyCallable(Value callable, List<Value> args,
      DispatchCx<LangBinding<Value, ClassRef, ICEntry>> cx);

  /// Look up a method on a receiver and invoke it. Throws [RuntimeError].
  Value sendMessage(
      Value receiver,
      SymbolId selector,
      List<Value> args,
      InlineCache<ICEntry> ic,
      DispatchCx<LangBinding<Value, ClassRef, ICEntry>> cx);

  /// Read an object property by symbol. Throws [RuntimeError].
  Value loadProperty(Value obj, SymbolId key, InlineCache<ICEntry> ic);

  /// Write an object property by symbol. Throws [RuntimeError].
  void storeProperty(
      Value obj, SymbolId key, Value val, InlineCache<ICEntry> ic);

  /// Resolve a builtin by name to a stable handler. Null if unknown.
  BuiltinFn<Value>? resolveBuiltin(String name);

  /// Tell the runtime to invalidate affected caches. Default: no-op.
  void invalidateIcs(ICInvalidator invalidator) {}

  /// Materialise a `Value` from its specialised native representation.
  Value materializeValue(BoxedReprToken repr, int locationValue);

  /// Inverse of [materializeValue]: the representation token plus
  /// the raw word to place in the native location.
  (BoxedReprToken, int) boxValue(Value value);

  /// Walk a [FrameDescriptor]'s register list and materialise every
  /// entry. [readNative] reads the native location (supplied by the
  /// runtime because it owns the native frame).
  List<(String, Value)> materializeFrame(FrameDescriptor descriptor,
      int Function(NativeLocation location) readNative) {
    final out = <(String, Value)>[];
    for (final entry in descriptor.registers) {
      final int raw;
      final repr = entry.repr;
      if (repr is DerivedPtr) {
        final base = readNative(Register(repr.baseRegister));
        // Offset is signed bytes; addition wraps mod 2^64 like the
        // reference's `wrapping_add`.
        raw = base + repr.offset;
      } else {
        raw = readNative(entry.location);
      }
      out.add((entry.irName, materializeValue(entry.repr, raw)));
    }
    return out;
  }
}
