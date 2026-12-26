import 'dart:typed_data';

import 'package:coding_adventures_wasm_leb128/wasm_leb128.dart';

/// A WebAssembly value type: a numeric type, `v128`, or a reference type
/// (funcref/externref/exnref, the WasmGC abstract hierarchy tops, the four
/// bottom types, or a concrete struct/func/array reference carrying a
/// type-section index).
///
/// Mirrors Rust `wasm_types::ValueType` exactly: same 25 variants, same
/// [`byteTag`]/[`encode`] bytes. Because the concrete-reference variants
/// carry data, this is a sealed class hierarchy rather than an enum; the
/// 16 singleton variants are available as `ValueType.i32`-style constants
/// so existing numeric-only code is unaffected.
sealed class ValueType {
  const ValueType();

  static const i32 = ValueTypeI32();
  static const i64 = ValueTypeI64();
  static const f32 = ValueTypeF32();
  static const f64 = ValueTypeF64();
  static const v128 = ValueTypeV128();
  static const anyref = ValueTypeAnyref();
  static const eqref = ValueTypeEqref();
  static const structRefAny = ValueTypeStructRefAny();
  static const i31ref = ValueTypeI31ref();
  static const arrayRefAny = ValueTypeArrayRefAny();
  static const funcref = ValueTypeFuncref();
  static const externref = ValueTypeExternref();
  static const exnref = ValueTypeExnref();
  static const nullFuncref = ValueTypeNullFuncref();
  static const nullExternref = ValueTypeNullExternref();
  static const nullExnref = ValueTypeNullExnref();
  static const nullRef = ValueTypeNullRef();
  static const nonNullArrayAny = ValueTypeNonNullArrayAny();
  static const nonNullAnyref = ValueTypeNonNullAnyref();

  /// Short name (`i32`, `structRef`, ...). For the four numerics this
  /// matches the old enum's `.name` exactly.
  String get name;

  /// The single-byte tag, or `null` for the multi-byte concrete-reference
  /// encodings. Mirrors `ValueType::byte_tag`.
  int? get byteTag;

  /// Binary encoding. Singletons encode as their one tag byte; the six
  /// index-carrying variants override this. Mirrors `ValueType::encode`.
  List<int> encode() => [byteTag!];

  /// Decode a single-byte tag. Multi-byte tags (`0x63`/`0x64`) cannot be
  /// decoded from one byte and are rejected like any unknown tag.
  static ValueType fromCode(int code) {
    return switch (code) {
      0x7f => i32,
      0x7e => i64,
      0x7d => f32,
      0x7c => f64,
      0x7b => v128,
      0x6e => anyref,
      0x6d => eqref,
      0x6b => structRefAny,
      0x6c => i31ref,
      0x6a => arrayRefAny,
      0x70 => funcref,
      0x6f => externref,
      0x69 => exnref,
      0x73 => nullFuncref,
      0x72 => nullExternref,
      0x74 => nullExnref,
      0x71 => nullRef,
      _ => throw ArgumentError(
          'Unknown value type byte: 0x${code.toRadixString(16)}'),
    };
  }
}

/// 32-bit integer. Used for booleans, pointers (in linear memory), chars.
final class ValueTypeI32 extends ValueType {
  const ValueTypeI32();
  @override
  String get name => 'i32';
  @override
  int? get byteTag => 0x7f;
  @override
  bool operator ==(Object other) => other is ValueTypeI32;
  @override
  int get hashCode => 0x7f;
  @override
  String toString() => 'I32';
}

/// 64-bit integer. Used for 64-bit arithmetic and 64-bit pointers.
final class ValueTypeI64 extends ValueType {
  const ValueTypeI64();
  @override
  String get name => 'i64';
  @override
  int? get byteTag => 0x7e;
  @override
  bool operator ==(Object other) => other is ValueTypeI64;
  @override
  int get hashCode => 0x7e;
  @override
  String toString() => 'I64';
}

/// 32-bit IEEE 754 single-precision float.
final class ValueTypeF32 extends ValueType {
  const ValueTypeF32();
  @override
  String get name => 'f32';
  @override
  int? get byteTag => 0x7d;
  @override
  bool operator ==(Object other) => other is ValueTypeF32;
  @override
  int get hashCode => 0x7d;
  @override
  String toString() => 'F32';
}

/// 64-bit IEEE 754 double-precision float.
final class ValueTypeF64 extends ValueType {
  const ValueTypeF64();
  @override
  String get name => 'f64';
  @override
  int? get byteTag => 0x7c;
  @override
  bool operator ==(Object other) => other is ValueTypeF64;
  @override
  int get hashCode => 0x7c;
  @override
  String toString() => 'F64';
}

/// `v128` — a 128-bit SIMD lane vector. Encoded as a single byte `0x7B`.
final class ValueTypeV128 extends ValueType {
  const ValueTypeV128();
  @override
  String get name => 'v128';
  @override
  int? get byteTag => 0x7b;
  @override
  bool operator ==(Object other) => other is ValueTypeV128;
  @override
  int get hashCode => 0x7b;
  @override
  String toString() => 'V128';
}

/// `(ref null any)` — nullable any-reference, the WasmGC supertype of all
/// GC-managed values. Encoded as a single byte `0x6E`.
final class ValueTypeAnyref extends ValueType {
  const ValueTypeAnyref();
  @override
  String get name => 'anyref';
  @override
  int? get byteTag => 0x6e;
  @override
  bool operator ==(Object other) => other is ValueTypeAnyref;
  @override
  int get hashCode => 0x6e;
  @override
  String toString() => 'Anyref';
}

/// `(ref null eq)` — nullable reference to the abstract top of the `eq`
/// hierarchy. Encoded as a single byte `0x6D`.
final class ValueTypeEqref extends ValueType {
  const ValueTypeEqref();
  @override
  String get name => 'eqref';
  @override
  int? get byteTag => 0x6d;
  @override
  bool operator ==(Object other) => other is ValueTypeEqref;
  @override
  int get hashCode => 0x6d;
  @override
  String toString() => 'Eqref';
}

/// `(ref null struct)` — nullable reference to the abstract top of the
/// `struct` hierarchy ("any struct, of any declared type"). Encoded as a
/// single byte `0x6B`.
final class ValueTypeStructRefAny extends ValueType {
  const ValueTypeStructRefAny();
  @override
  String get name => 'structRefAny';
  @override
  int? get byteTag => 0x6b;
  @override
  bool operator ==(Object other) => other is ValueTypeStructRefAny;
  @override
  int get hashCode => 0x6b;
  @override
  String toString() => 'StructRefAny';
}

/// `(ref i31)` — boxed 31-bit signed integer. Encoded as `0x6C`.
final class ValueTypeI31ref extends ValueType {
  const ValueTypeI31ref();
  @override
  String get name => 'i31ref';
  @override
  int? get byteTag => 0x6c;
  @override
  bool operator ==(Object other) => other is ValueTypeI31ref;
  @override
  int get hashCode => 0x6c;
  @override
  String toString() => 'I31ref';
}

/// `(ref null array)` / bare `arrayref` — nullable reference to the
/// abstract top of the array hierarchy. Encoded as a single byte `0x6A`.
final class ValueTypeArrayRefAny extends ValueType {
  const ValueTypeArrayRefAny();
  @override
  String get name => 'arrayRefAny';
  @override
  int? get byteTag => 0x6a;
  @override
  bool operator ==(Object other) => other is ValueTypeArrayRefAny;
  @override
  int get hashCode => 0x6a;
  @override
  String toString() => 'ArrayRefAny';
}

/// `funcref` — nullable reference to a function. Encoded as `0x70`.
final class ValueTypeFuncref extends ValueType {
  const ValueTypeFuncref();
  @override
  String get name => 'funcref';
  @override
  int? get byteTag => 0x70;
  @override
  bool operator ==(Object other) => other is ValueTypeFuncref;
  @override
  int get hashCode => 0x70;
  @override
  String toString() => 'Funcref';
}

/// `externref` — nullable, opaque reference to a host-supplied value.
/// Encoded as a single byte `0x6F`.
final class ValueTypeExternref extends ValueType {
  const ValueTypeExternref();
  @override
  String get name => 'externref';
  @override
  int? get byteTag => 0x6f;
  @override
  bool operator ==(Object other) => other is ValueTypeExternref;
  @override
  int get hashCode => 0x6f;
  @override
  String toString() => 'Externref';
}

/// `exnref` — `(ref null exn)`, a nullable reference to a caught
/// exception. Encoded as the single byte `0x69` (the SLEB128 encoding of
/// the real spec type opcode `-0x17`, not its two's-complement byte).
final class ValueTypeExnref extends ValueType {
  const ValueTypeExnref();
  @override
  String get name => 'exnref';
  @override
  int? get byteTag => 0x69;
  @override
  bool operator ==(Object other) => other is ValueTypeExnref;
  @override
  int get hashCode => 0x69;
  @override
  String toString() => 'Exnref';
}

/// `nullfuncref` (`(ref null nofunc)`) — the bottom type of the func
/// hierarchy. Encoded as a single byte `0x73`.
final class ValueTypeNullFuncref extends ValueType {
  const ValueTypeNullFuncref();
  @override
  String get name => 'nullFuncref';
  @override
  int? get byteTag => 0x73;
  @override
  bool operator ==(Object other) => other is ValueTypeNullFuncref;
  @override
  int get hashCode => 0x73;
  @override
  String toString() => 'NullFuncref';
}

/// `nullexternref` (`(ref null noextern)`) — the bottom type of the
/// extern hierarchy. Encoded as a single byte `0x72`.
final class ValueTypeNullExternref extends ValueType {
  const ValueTypeNullExternref();
  @override
  String get name => 'nullExternref';
  @override
  int? get byteTag => 0x72;
  @override
  bool operator ==(Object other) => other is ValueTypeNullExternref;
  @override
  int get hashCode => 0x72;
  @override
  String toString() => 'NullExternref';
}

/// `nullexnref` (`(ref null noexn)`) — the bottom type of the exn
/// hierarchy. Encoded as a single byte `0x74`.
final class ValueTypeNullExnref extends ValueType {
  const ValueTypeNullExnref();
  @override
  String get name => 'nullExnref';
  @override
  int? get byteTag => 0x74;
  @override
  bool operator ==(Object other) => other is ValueTypeNullExnref;
  @override
  int get hashCode => 0x74;
  @override
  String toString() => 'NullExnref';
}

/// `nullref` (`(ref null none)`) — the bottom type of the `any`
/// hierarchy. Encoded as a single byte `0x71`.
final class ValueTypeNullRef extends ValueType {
  const ValueTypeNullRef();
  @override
  String get name => 'nullRef';
  @override
  int? get byteTag => 0x71;
  @override
  bool operator ==(Object other) => other is ValueTypeNullRef;
  @override
  int get hashCode => 0x71;
  @override
  String toString() => 'NullRef';
}

/// `(ref array)` — non-null reference to the abstract top of the array
/// hierarchy. Binary encoding: `0x64 0x6A` (`array` is `0x6A`).
final class ValueTypeNonNullArrayAny extends ValueType {
  const ValueTypeNonNullArrayAny();
  @override
  String get name => 'nonNullArrayAny';
  @override
  int? get byteTag => null;
  @override
  List<int> encode() => const [0x64, 0x6a];
  @override
  bool operator ==(Object other) => other is ValueTypeNonNullArrayAny;
  @override
  int get hashCode => 0x646a;
  @override
  String toString() => 'NonNullArrayAny';
}

/// `(ref any)` — non-null reference to the abstract top of the `any`
/// hierarchy. Binary: `0x64 0x6E`.
final class ValueTypeNonNullAnyref extends ValueType {
  const ValueTypeNonNullAnyref();
  @override
  String get name => 'nonNullAnyref';
  @override
  int? get byteTag => null;
  @override
  List<int> encode() => const [0x64, 0x6e];
  @override
  bool operator ==(Object other) => other is ValueTypeNonNullAnyref;
  @override
  int get hashCode => 0x646e;
  @override
  String toString() => 'NonNullAnyref';
}

/// A concrete reference type: the prefix (`0x63` nullable, `0x64` not)
/// followed by the type index as a heap type.
///
/// A heap type is an `s33`, a *signed* 33-bit LEB128 (Core Specification
/// 3.0, Binary Format, "Heap Types"): negative values are the abstract
/// types and non-negative values are type indices. So index 64 is `C0 00`,
/// not `40`, whose sign bit would make it -64.
///
/// Throws [RangeError] unless [index] is in `0 .. 2^32 - 1`.
List<int> _concreteRef(int prefix, int index) {
  RangeError.checkValueInInterval(index, 0, 0xffffffff, 'index');
  return [prefix, ...encodeSigned(index)];
}

/// `(ref null $T)` — nullable reference to a concrete struct type. The
/// payload is the type-section index naming `$T`. Encoded as `0x63`
/// followed by the index as an `s33`.
final class ValueTypeStructRef extends ValueType {
  const ValueTypeStructRef(this.index);
  final int index;
  @override
  String get name => 'structRef';
  @override
  int? get byteTag => null;
  @override
  List<int> encode() => _concreteRef(0x63, index);
  @override
  bool operator ==(Object other) =>
      other is ValueTypeStructRef && other.index == index;
  @override
  int get hashCode => Object.hash('structRef', index);
  @override
  String toString() => 'StructRef($index)';
}

/// `(ref null $t)` where `$t` names a concrete function type — the
/// function-type analogue of [ValueTypeStructRef]. Encoded as `0x63`
/// followed by the index as an `s33`.
final class ValueTypeConcreteFuncRef extends ValueType {
  const ValueTypeConcreteFuncRef(this.index);
  final int index;
  @override
  String get name => 'concreteFuncRef';
  @override
  int? get byteTag => null;
  @override
  List<int> encode() => _concreteRef(0x63, index);
  @override
  bool operator ==(Object other) =>
      other is ValueTypeConcreteFuncRef && other.index == index;
  @override
  int get hashCode => Object.hash('concreteFuncRef', index);
  @override
  String toString() => 'ConcreteFuncRef($index)';
}

/// `(ref $T)` — non-null reference to a concrete struct type. Encoded
/// as `0x64` followed by the index as an `s33`.
final class ValueTypeNonNullStructRef extends ValueType {
  const ValueTypeNonNullStructRef(this.index);
  final int index;
  @override
  String get name => 'nonNullStructRef';
  @override
  int? get byteTag => null;
  @override
  List<int> encode() => _concreteRef(0x64, index);
  @override
  bool operator ==(Object other) =>
      other is ValueTypeNonNullStructRef && other.index == index;
  @override
  int get hashCode => Object.hash('nonNullStructRef', index);
  @override
  String toString() => 'NonNullStructRef($index)';
}

/// `(ref $t)` — non-null reference to a concrete function type.
/// Encoded as `0x64` followed by the index as an `s33`.
final class ValueTypeNonNullConcreteFuncRef extends ValueType {
  const ValueTypeNonNullConcreteFuncRef(this.index);
  final int index;
  @override
  String get name => 'nonNullConcreteFuncRef';
  @override
  int? get byteTag => null;
  @override
  List<int> encode() => _concreteRef(0x64, index);
  @override
  bool operator ==(Object other) =>
      other is ValueTypeNonNullConcreteFuncRef && other.index == index;
  @override
  int get hashCode => Object.hash('nonNullConcreteFuncRef', index);
  @override
  String toString() => 'NonNullConcreteFuncRef($index)';
}

/// `(ref null $t)` where `$t` names a concrete WasmGC array type.
/// Encoded as `0x63` followed by the index as an `s33`.
final class ValueTypeArrayRef extends ValueType {
  const ValueTypeArrayRef(this.index);
  final int index;
  @override
  String get name => 'arrayRef';
  @override
  int? get byteTag => null;
  @override
  List<int> encode() => _concreteRef(0x63, index);
  @override
  bool operator ==(Object other) =>
      other is ValueTypeArrayRef && other.index == index;
  @override
  int get hashCode => Object.hash('arrayRef', index);
  @override
  String toString() => 'ArrayRef($index)';
}

/// `(ref $t)` — the non-null counterpart of [ValueTypeArrayRef].
/// Encoded as `0x64` followed by the index as an `s33`.
final class ValueTypeNonNullArrayRef extends ValueType {
  const ValueTypeNonNullArrayRef(this.index);
  final int index;
  @override
  String get name => 'nonNullArrayRef';
  @override
  int? get byteTag => null;
  @override
  List<int> encode() => _concreteRef(0x64, index);
  @override
  bool operator ==(Object other) =>
      other is ValueTypeNonNullArrayRef && other.index == index;
  @override
  int get hashCode => Object.hash('nonNullArrayRef', index);
  @override
  String toString() => 'NonNullArrayRef($index)';
}

/// What kind of entity is imported from or exported to the host
/// environment.
enum ExternalKind {
  function(0x00),
  table(0x01),
  memory(0x02),
  global(0x03),
  tag(0x04);

  const ExternalKind(this.code);

  final int code;

  static ExternalKind fromCode(int code) {
    for (final value in ExternalKind.values) {
      if (value.code == code) {
        return value;
      }
    }
    throw ArgumentError(
        'Unknown external kind byte: 0x${code.toRadixString(16)}');
  }
}

const int funcRef = 0x70;
const int externRef = 0x6f;
const int emptyBlockType = 0x40;

FuncType makeFuncType(List<ValueType> params, List<ValueType> results) {
  return FuncType(params: params, results: results);
}

/// A function's type signature: parameter types and result types.
class FuncType {
  FuncType({required List<ValueType> params, required List<ValueType> results})
      : params = List<ValueType>.unmodifiable(params),
        results = List<ValueType>.unmodifiable(results);

  final List<ValueType> params;
  final List<ValueType> results;

  @override
  bool operator ==(Object other) =>
      other is FuncType &&
      _listEquals(params, other.params) &&
      _listEquals(results, other.results);

  @override
  int get hashCode => Object.hash(
        Object.hashAll(params),
        Object.hashAll(results),
      );

  @override
  String toString() => 'FuncType($params -> $results)';
}

bool _listEquals<T>(List<T> a, List<T> b) {
  if (identical(a, b)) return true;
  if (a.length != b.length) return false;
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) return false;
  }
  return true;
}

/// Per-type-section-entry nominal-subtyping metadata for the GC
/// proposal's `(sub [final] $parent* (comptype))` declaration syntax.
/// Missing entries (a module that never populated the vector) mean
/// [TypeSubtyping.defaultSubtyping]: final, no supertype, singleton
/// group — the semantics every pre-GC type already had.
class TypeSubtyping {
  const TypeSubtyping({
    required this.supertype,
    required this.isFinal,
    required this.recGroupSize,
    required this.recGroupPosition,
  });

  /// The declared `sub $parent` supertype, if any — an index into
  /// [WasmModule.types]. Only a single declared supertype is tracked.
  final int? supertype;

  /// Whether this type forecloses further subtyping: `true` for a type
  /// with no `sub` clause at all or an explicit `(sub final ...)`; only
  /// an explicit non-`final` `(sub ...)` sets this to `false`.
  final bool isFinal;

  /// How many sibling members (including itself) share this type's
  /// `(rec ...)` group — `1` for a standalone type.
  final int recGroupSize;

  /// This type's own zero-based position within its `(rec ...)` group.
  final int recGroupPosition;

  static const defaultSubtyping = TypeSubtyping(
    supertype: null,
    isFinal: true,
    recGroupSize: 1,
    recGroupPosition: 0,
  );

  @override
  bool operator ==(Object other) =>
      other is TypeSubtyping &&
      other.supertype == supertype &&
      other.isFinal == isFinal &&
      other.recGroupSize == recGroupSize &&
      other.recGroupPosition == recGroupPosition;

  @override
  int get hashCode =>
      Object.hash(supertype, isFinal, recGroupSize, recGroupPosition);
}

/// What kind of composite type lives at one flat type-section index,
/// and (for struct/array) which real slot holds its data. The text
/// parser records each type's location directly at declaration time
/// rather than re-deriving it from vector lengths that can change.
sealed class TypeKind {
  const TypeKind();
}

/// `types[flatIdx]` holds this index's real [FuncType] directly.
final class TypeKindFunc extends TypeKind {
  const TypeKindFunc();
  @override
  bool operator ==(Object other) => other is TypeKindFunc;
  @override
  int get hashCode => 0;
  @override
  String toString() => 'Func';
}

/// `structTypes[slot]` holds this index's real [StructType].
final class TypeKindStruct extends TypeKind {
  const TypeKindStruct(this.slot);
  final int slot;
  @override
  bool operator ==(Object other) =>
      other is TypeKindStruct && other.slot == slot;
  @override
  int get hashCode => Object.hash('struct', slot);
  @override
  String toString() => 'Struct($slot)';
}

/// `arrayTypes[slot]` holds this index's real [ArrayType].
final class TypeKindArray extends TypeKind {
  const TypeKindArray(this.slot);
  final int slot;
  @override
  bool operator ==(Object other) =>
      other is TypeKindArray && other.slot == slot;
  @override
  int get hashCode => Object.hash('array', slot);
  @override
  String toString() => 'Array($slot)';
}

/// A field/element's declared storage type. Most fields hold an
/// ordinary [ValueType]; the GC proposal also allows two packed storage
/// types that exist only inside a struct field or array element, never
/// as a local, param, result, or global type.
sealed class StorageType {
  const StorageType();
}

/// An ordinary value type — the overwhelming majority of fields.
final class StorageTypeVal extends StorageType {
  const StorageTypeVal(this.valueType);
  final ValueType valueType;
  @override
  bool operator ==(Object other) =>
      other is StorageTypeVal && other.valueType == valueType;
  @override
  int get hashCode => Object.hash('val', valueType);
  @override
  String toString() => 'Val($valueType)';
}

/// `i8` — packed 8-bit storage, extended to `i32` on read.
final class StorageTypeI8 extends StorageType {
  const StorageTypeI8();
  @override
  bool operator ==(Object other) => other is StorageTypeI8;
  @override
  int get hashCode => 8;
  @override
  String toString() => 'I8';
}

/// `i16` — packed 16-bit storage, extended to `i32` on read.
final class StorageTypeI16 extends StorageType {
  const StorageTypeI16();
  @override
  bool operator ==(Object other) => other is StorageTypeI16;
  @override
  int get hashCode => 16;
  @override
  String toString() => 'I16';
}

/// The `i32`-or-wider type a `struct.get`/`array.get` of [storage]
/// pushes onto the stack (packed storage always widens to `i32`).
ValueType widenedType(StorageType storage) => switch (storage) {
      StorageTypeVal(valueType: final v) => v,
      StorageTypeI8() || StorageTypeI16() => ValueType.i32,
    };

/// Whether [storage] is packed (`i8`/`i16`).
bool isPackedStorage(StorageType storage) => switch (storage) {
      StorageTypeVal() => false,
      StorageTypeI8() || StorageTypeI16() => true,
    };

/// The storage width in bits for packed storage (`null` for an
/// ordinary [ValueType], which has no truncation to perform).
int? packedBits(StorageType storage) => switch (storage) {
      StorageTypeI8() => 8,
      StorageTypeI16() => 16,
      StorageTypeVal() => null,
    };

/// One field in a WasmGC struct type (also reused for an array's
/// single element type — the GC grammar defines `arraytype` as a
/// single field type, structurally).
class FieldType {
  const FieldType({required this.storage, required this.mutable});

  /// Build a field with an ordinary (non-packed) value type.
  factory FieldType.plain(ValueType valueType, bool mutable) =>
      FieldType(storage: StorageTypeVal(valueType), mutable: mutable);

  final StorageType storage;
  final bool mutable;

  @override
  bool operator ==(Object other) =>
      other is FieldType &&
      other.storage == storage &&
      other.mutable == mutable;

  @override
  int get hashCode => Object.hash(storage, mutable);
}

/// A WasmGC struct type definition — an ordered list of fields.
class StructType {
  StructType({required List<FieldType> fields})
      : fields = List<FieldType>.unmodifiable(fields);

  final List<FieldType> fields;

  @override
  bool operator ==(Object other) =>
      other is StructType && _listEquals(fields, other.fields);

  @override
  int get hashCode => Object.hashAll(fields);
}

/// A WasmGC array type definition — a single, homogeneous,
/// dynamically-sized element type.
class ArrayType {
  const ArrayType({required this.element});

  final FieldType element;

  @override
  bool operator ==(Object other) =>
      other is ArrayType && other.element == element;

  @override
  int get hashCode => element.hashCode;
}

/// Size constraints (min and optional max) for a memory or table.
/// Sizes are in pages for memories (1 page = 64 KiB) and in entries
/// for tables. All valid values fit a Dart `int` (the memory64 ceiling
/// is 2^48 pages); wider bit patterns are rejected at parse time.
class Limits {
  const Limits({required this.min, this.max});

  final int min;
  final int? max;

  @override
  bool operator ==(Object other) =>
      other is Limits && other.min == min && other.max == max;

  @override
  int get hashCode => Object.hash(min, max);
}

/// The type of a linear memory — its size limits plus the threads and
/// memory64 flags.
class MemoryType {
  const MemoryType(this.limits, {this.shared = false, this.is64 = false});

  final Limits limits;

  /// Whether this memory is declared `shared` (threads proposal).
  final bool shared;

  /// Whether this memory uses 64-bit addressing (memory64 proposal).
  final bool is64;

  @override
  bool operator ==(Object other) =>
      other is MemoryType &&
      other.limits == limits &&
      other.shared == shared &&
      other.is64 == is64;

  @override
  int get hashCode => Object.hash(limits, shared, is64);
}

/// The type of a WASM table: an array of references with size limits.
class TableType {
  const TableType(
      {required this.elementType, required this.limits, this.is64 = false});

  /// The reference type stored in this table, as a tag byte
  /// (`funcRef`/`externRef` for the MVP shapes).
  final int elementType;
  final Limits limits;

  /// Whether this table uses 64-bit addressing (table64 proposal).
  final bool is64;

  @override
  bool operator ==(Object other) =>
      other is TableType &&
      other.elementType == elementType &&
      other.limits == limits &&
      other.is64 == is64;

  @override
  int get hashCode => Object.hash(elementType, limits, is64);
}

/// The type of a global variable: its value type and mutability.
class GlobalType {
  const GlobalType({required this.valueType, required this.mutable});

  final ValueType valueType;
  final bool mutable;

  @override
  bool operator ==(Object other) =>
      other is GlobalType &&
      other.valueType == valueType &&
      other.mutable == mutable;

  @override
  int get hashCode => Object.hash(valueType, mutable);
}

/// Additional type information specific to each import kind.
sealed class ImportTypeInfo {
  const ImportTypeInfo();
}

/// Import a function; carries the index into the type section.
final class ImportFunction extends ImportTypeInfo {
  const ImportFunction(this.typeIndex);
  final int typeIndex;
  @override
  bool operator ==(Object other) =>
      other is ImportFunction && other.typeIndex == typeIndex;
  @override
  int get hashCode => Object.hash('function', typeIndex);
}

/// Import a table; carries the table's type.
final class ImportTable extends ImportTypeInfo {
  const ImportTable(this.tableType);
  final TableType tableType;
  @override
  bool operator ==(Object other) =>
      other is ImportTable && other.tableType == tableType;
  @override
  int get hashCode => Object.hash('table', tableType);
}

/// Import a memory; carries the memory's type.
final class ImportMemory extends ImportTypeInfo {
  const ImportMemory(this.memoryType);
  final MemoryType memoryType;
  @override
  bool operator ==(Object other) =>
      other is ImportMemory && other.memoryType == memoryType;
  @override
  int get hashCode => Object.hash('memory', memoryType);
}

/// Import a global; carries the global's type.
final class ImportGlobal extends ImportTypeInfo {
  const ImportGlobal(this.globalType);
  final GlobalType globalType;
  @override
  bool operator ==(Object other) =>
      other is ImportGlobal && other.globalType == globalType;
  @override
  int get hashCode => Object.hash('global', globalType);
}

/// Import a tag; carries the index into the type section for the tag's
/// function signature.
final class ImportTag extends ImportTypeInfo {
  const ImportTag(this.typeIndex);
  final int typeIndex;
  @override
  bool operator ==(Object other) =>
      other is ImportTag && other.typeIndex == typeIndex;
  @override
  int get hashCode => Object.hash('tag', typeIndex);
}

/// A single import declaration from the import section.
class ImportEntry {
  const ImportEntry({
    required this.moduleName,
    required this.name,
    required this.kind,
    required this.typeInfo,
  });

  final String moduleName;
  final String name;
  final ExternalKind kind;
  final ImportTypeInfo typeInfo;

  @override
  bool operator ==(Object other) =>
      other is ImportEntry &&
      other.moduleName == moduleName &&
      other.name == name &&
      other.kind == kind &&
      other.typeInfo == typeInfo;

  @override
  int get hashCode => Object.hash(moduleName, name, kind, typeInfo);
}

/// A single export declaration from the export section.
class ExportEntry {
  const ExportEntry({
    required this.name,
    required this.kind,
    required this.index,
  });

  final String name;
  final ExternalKind kind;
  final int index;

  @override
  bool operator ==(Object other) =>
      other is ExportEntry &&
      other.name == name &&
      other.kind == kind &&
      other.index == index;

  @override
  int get hashCode => Object.hash(name, kind, index);
}

/// A module-defined global variable with its initialization expression.
class GlobalEntry {
  const GlobalEntry({
    required this.globalType,
    required this.initExpr,
  });

  final GlobalType globalType;
  final Uint8List initExpr;

  @override
  bool operator ==(Object other) =>
      other is GlobalEntry &&
      other.globalType == globalType &&
      _listEquals(other.initExpr, initExpr);

  @override
  int get hashCode => Object.hash(globalType, Object.hashAll(initExpr));
}

/// An element segment — initializes a range of table entries.
class ElementSegment {
  ElementSegment({
    required this.tableIndex,
    required this.offsetExpr,
    required List<int?> functionIndices,
    this.isPassive = false,
    this.isDeclarative = false,
    List<Uint8List>? itemExprs,
    this.declaredType = ValueType.funcref,
  })  : functionIndices = List<int?>.unmodifiable(functionIndices),
        itemExprs = List<Uint8List>.unmodifiable(itemExprs ??
            List.filled(functionIndices.length, Uint8List(0), growable: false));

  /// Index of the table to initialize. Meaningless when [isPassive] is
  /// `true` — kept `0`/unset by convention.
  final int tableIndex;

  /// Constant expression computing the starting offset. Empty when
  /// [isPassive] is `true`.
  final Uint8List offsetExpr;

  /// The entries to write: a function index for a real `ref.func`
  /// entry, `null` for an explicit `ref.null` table slot.
  final List<int?> functionIndices;

  /// `true` for a passive segment (never applied automatically — only
  /// copied on demand by `table.init` or freed by `elem.drop`). Also
  /// `true` for a declarative segment.
  final bool isPassive;

  /// `true` for a declarative segment (`(elem declare ...)`) — treated
  /// as already dropped from the moment the module instantiates.
  final bool isDeclarative;

  /// One raw constant-expression byte sequence per item, evaluated once
  /// at instantiation time. Always the same length as [functionIndices]
  /// for any segment this package's parsers build.
  final List<Uint8List> itemExprs;

  /// This segment's own declared reference type, or [ValueType.funcref]
  /// for a plain funcidx-list segment (the spec's implicit default).
  final ValueType declaredType;

  @override
  bool operator ==(Object other) =>
      other is ElementSegment &&
      other.tableIndex == tableIndex &&
      _listEquals(other.offsetExpr, offsetExpr) &&
      _listEquals(other.functionIndices, functionIndices) &&
      other.isPassive == isPassive &&
      other.isDeclarative == isDeclarative &&
      _deepListEquals(other.itemExprs, itemExprs) &&
      other.declaredType == declaredType;

  @override
  int get hashCode => Object.hash(
        tableIndex,
        Object.hashAll(offsetExpr),
        Object.hashAll(functionIndices),
        isPassive,
        isDeclarative,
        Object.hashAll(itemExprs.map(Object.hashAll)),
        declaredType,
      );
}

bool _deepListEquals(List<Uint8List> a, List<Uint8List> b) {
  if (identical(a, b)) return true;
  if (a.length != b.length) return false;
  for (var i = 0; i < a.length; i++) {
    if (!_listEquals(a[i], b[i])) return false;
  }
  return true;
}

/// A data segment — initializes a region of linear memory.
class DataSegment {
  const DataSegment({
    required this.memoryIndex,
    required this.offsetExpr,
    required this.data,
    this.isPassive = false,
  });

  /// Index of the memory to write into. Meaningless when [isPassive].
  final int memoryIndex;

  /// Constant expression computing the byte offset. Empty when passive.
  final Uint8List offsetExpr;

  /// The raw bytes to copy into memory.
  final Uint8List data;

  /// `true` for a passive segment (only copied by `memory.init`).
  final bool isPassive;

  @override
  bool operator ==(Object other) =>
      other is DataSegment &&
      other.memoryIndex == memoryIndex &&
      _listEquals(other.offsetExpr, offsetExpr) &&
      _listEquals(other.data, data) &&
      other.isPassive == isPassive;

  @override
  int get hashCode => Object.hash(
        memoryIndex,
        Object.hashAll(offsetExpr),
        Object.hashAll(data),
        isPassive,
      );
}

/// The body of a locally-defined function: its locals and bytecode.
/// Parameters are not included — they live in the [FuncType].
class FunctionBody {
  FunctionBody({
    required List<ValueType> locals,
    required this.code,
  }) : locals = List<ValueType>.unmodifiable(locals);

  final List<ValueType> locals;
  final Uint8List code;

  @override
  bool operator ==(Object other) =>
      other is FunctionBody &&
      _listEquals(other.locals, locals) &&
      _listEquals(other.code, code);

  @override
  int get hashCode => Object.hash(Object.hashAll(locals), Object.hashAll(code));
}

/// A custom section — arbitrary named tooling metadata.
class CustomSection {
  const CustomSection({
    required this.name,
    required this.data,
  });

  final String name;
  final Uint8List data;

  @override
  bool operator ==(Object other) =>
      other is CustomSection &&
      other.name == name &&
      _listEquals(other.data, data);

  @override
  int get hashCode => Object.hash(name, Object.hashAll(data));
}

/// A WebAssembly module: all sections after parsing. The intermediate
/// representation between the raw binary (or lowered text) and any
/// higher-level analysis.
class WasmModule {
  final List<FuncType> types = [];

  /// Per-[types]-entry nominal-subtyping/`rec`-group metadata. Allowed
  /// to be shorter than [types] (or empty); missing entries mean
  /// [TypeSubtyping.defaultSubtyping].
  final List<TypeSubtyping> typeSubtyping = [];
  final List<StructType> structTypes = [];
  final List<ArrayType> arrayTypes = [];

  /// Per-flat-type-index composite-kind ledger. Left empty by modules
  /// built without that bookkeeping (binary decoder, hand-built).
  final List<TypeKind> typeKinds = [];
  final List<ImportEntry> imports = [];
  final List<int> functions = [];
  final List<TableType> tables = [];

  /// Per-module-defined-table concrete element type. `null` (or past
  /// the end) means the table's `elementType` byte alone is
  /// authoritative.
  final List<ValueType?> tableConcreteElementTypes = [];
  final List<MemoryType> memories = [];
  final List<GlobalEntry> globals = [];
  final List<ExportEntry> exports = [];
  int? start;
  final List<ElementSegment> elements = [];
  final List<FunctionBody> code = [];
  final List<DataSegment> data = [];
  final List<CustomSection> customs = [];

  /// Tag section: type indices for module-defined tags only.
  final List<int> tags = [];

  /// `true` only when parsed from a binary module using `memory.init`
  /// or `data.drop` without a data count section. Default `false`.
  bool missingDataCountSection = false;

  /// Whether function type [subIdx] is a reflexive, transitive nominal
  /// subtype of [superIdx], per each type's own declared `sub $parent`
  /// chain. Passes an empty canonical-equivalence table (this module
  /// never carries canonical data itself), which is behaviorally
  /// identical to the nominal-only rule.
  bool funcTypeIsNominalSubtype(int subIdx, int superIdx) =>
      nominalSubtypeChain(typeSubtyping, const [], subIdx, superIdx);

  /// [idx]'s own [TypeSubtyping] metadata, or the default (final, no
  /// supertype, singleton group) if out of range or never populated.
  TypeSubtyping typeSubtypingAt(int idx) =>
      idx >= 0 && idx < typeSubtyping.length
          ? typeSubtyping[idx]
          : TypeSubtyping.defaultSubtyping;

  /// `(rec_group_size, rec_group_position)` for type [idx].
  (int, int) typeGroupShape(int idx) {
    final st = typeSubtypingAt(idx);
    return (st.recGroupSize, st.recGroupPosition);
  }

  /// Resolve flat type-section index [typeIdx] to its [StructType], if
  /// any — [typeKinds]-aware first, falling back to the legacy
  /// `types.length + k` offset when [typeKinds] is empty. `null` (never
  /// an error) for an out-of-range index or a func/array type.
  StructType? structTypeAt(int typeIdx) {
    final kind =
        typeIdx >= 0 && typeIdx < typeKinds.length ? typeKinds[typeIdx] : null;
    if (kind is TypeKindStruct) {
      return kind.slot >= 0 && kind.slot < structTypes.length
          ? structTypes[kind.slot]
          : null;
    }
    if (kind != null) return null;
    if (typeKinds.isEmpty) {
      final k = typeIdx - types.length;
      if (k < 0 || k >= structTypes.length) return null;
      return structTypes[k];
    }
    return null;
  }

  /// The array-type analogue of [structTypeAt]. The legacy offset
  /// accounts for [structTypes] too (arrays sit after every func type
  /// and every struct type).
  ArrayType? arrayTypeAt(int typeIdx) {
    final kind =
        typeIdx >= 0 && typeIdx < typeKinds.length ? typeKinds[typeIdx] : null;
    if (kind is TypeKindArray) {
      return kind.slot >= 0 && kind.slot < arrayTypes.length
          ? arrayTypes[kind.slot]
          : null;
    }
    if (kind != null) return null;
    if (typeKinds.isEmpty) {
      final k = typeIdx - types.length - structTypes.length;
      if (k < 0 || k >= arrayTypes.length) return null;
      return arrayTypes[k];
    }
    return null;
  }
}

/// The hop cap [nominalSubtypeChain] enforces so a malformed/cyclic
/// chain can never loop forever (or scale with attacker-chosen length).
const int maxSubtypeChainHops = 1000;

/// Whether [subIdx] is a reflexive, transitive nominal subtype of
/// [superIdx], walking [typeSubtyping] by absolute type-section index.
/// Correct within one module. Both the reflexive base case and every
/// hop's termination check additionally accept canonical equivalence
/// via [canonicalTypesEquivalent]; pass an empty table when no
/// canonical data exists (always reports `false`, so this degrades to
/// the strict nominal-only rule with zero behavior change).
bool nominalSubtypeChain(
  List<TypeSubtyping> typeSubtyping,
  List<CanonicalTypeEntry?> canonicalTypes,
  int subIdx,
  int superIdx,
) {
  if (subIdx == superIdx ||
      canonicalTypesEquivalent(canonicalTypes, subIdx, superIdx)) {
    return true;
  }
  TypeSubtyping at(int idx) => idx >= 0 && idx < typeSubtyping.length
      ? typeSubtyping[idx]
      : TypeSubtyping.defaultSubtyping;
  var cur = subIdx;
  for (var i = 0; i < maxSubtypeChainHops; i++) {
    final parent = at(cur).supertype;
    if (parent == null) return false;
    if (parent == superIdx ||
        canonicalTypesEquivalent(canonicalTypes, parent, superIdx)) {
      return true;
    }
    cur = parent;
  }
  return false;
}

/// Whether flat type-section indices [i] and [j] are canonically
/// equivalent. `false`, conservatively, whenever either side is out of
/// range or wasn't canonicalized (`null`) — never a wrong `true`.
bool canonicalTypesEquivalent(
    List<CanonicalTypeEntry?> canonicalTypes, int i, int j) {
  return canonicalTypeEntriesEquivalent(
    i >= 0 && i < canonicalTypes.length ? canonicalTypes[i] : null,
    j >= 0 && j < canonicalTypes.length ? canonicalTypes[j] : null,
  );
}

/// The comparison [canonicalTypesEquivalent] performs: two entries are
/// equivalent when they name the same member position of structurally
/// equal groups. `null` on either side is conservatively `false`.
bool canonicalTypeEntriesEquivalent(
    CanonicalTypeEntry? a, CanonicalTypeEntry? b) {
  if (a == null || b == null) return false;
  return a.position == b.position && a.group == b.group;
}

/// One flat type-section index's canonical identity: its tied group
/// plus its own member position within that group.
class CanonicalTypeEntry {
  const CanonicalTypeEntry({required this.group, required this.position});
  final CanonicalGroup group;
  final int position;

  @override
  bool operator ==(Object other) =>
      other is CanonicalTypeEntry &&
      other.group == group &&
      other.position == position;

  @override
  int get hashCode => Object.hash(group, position);
}

/// A self-contained, De-Bruijn-tied value tree for one `rec` group's
/// worth of composite types — comparable via structural equality
/// across two different modules with no shared numbering.
class CanonicalGroup {
  CanonicalGroup({required List<CanonicalSubtype> members})
      : members = List<CanonicalSubtype>.unmodifiable(members);

  final List<CanonicalSubtype> members;

  @override
  bool operator ==(Object other) =>
      other is CanonicalGroup && _listEquals(other.members, members);

  @override
  int get hashCode => Object.hashAll(members);
}

/// One member of a [CanonicalGroup] — the tied form of a single
/// `(sub final? $parent? (comptype))` declaration.
class CanonicalSubtype {
  const CanonicalSubtype({
    required this.isFinal,
    required this.supertype,
    required this.comp,
  });

  final bool isFinal;
  final CanonicalHeapRef? supertype;
  final CanonicalCompType comp;

  @override
  bool operator ==(Object other) =>
      other is CanonicalSubtype &&
      other.isFinal == isFinal &&
      other.supertype == supertype &&
      other.comp == comp;

  @override
  int get hashCode => Object.hash(isFinal, supertype, comp);
}

/// The tied form of a `comptype` body.
sealed class CanonicalCompType {
  const CanonicalCompType();
}

final class CanonicalCompFunc extends CanonicalCompType {
  CanonicalCompFunc(
      {required List<CanonicalValType> params,
      required List<CanonicalValType> results})
      : params = List<CanonicalValType>.unmodifiable(params),
        results = List<CanonicalValType>.unmodifiable(results);
  final List<CanonicalValType> params;
  final List<CanonicalValType> results;
  @override
  bool operator ==(Object other) =>
      other is CanonicalCompFunc &&
      _listEquals(other.params, params) &&
      _listEquals(other.results, results);
  @override
  int get hashCode =>
      Object.hash(Object.hashAll(params), Object.hashAll(results));
}

final class CanonicalCompStruct extends CanonicalCompType {
  CanonicalCompStruct({required List<CanonicalFieldType> fields})
      : fields = List<CanonicalFieldType>.unmodifiable(fields);
  final List<CanonicalFieldType> fields;
  @override
  bool operator ==(Object other) =>
      other is CanonicalCompStruct && _listEquals(other.fields, fields);
  @override
  int get hashCode => Object.hashAll(fields);
}

final class CanonicalCompArray extends CanonicalCompType {
  const CanonicalCompArray(this.element);
  final CanonicalFieldType element;
  @override
  bool operator ==(Object other) =>
      other is CanonicalCompArray && other.element == element;
  @override
  int get hashCode => element.hashCode;
}

/// Mirrors [FieldType], with the storage's own index (if any) tied.
class CanonicalFieldType {
  const CanonicalFieldType({required this.storage, required this.mutable});
  final CanonicalStorageType storage;
  final bool mutable;
  @override
  bool operator ==(Object other) =>
      other is CanonicalFieldType &&
      other.storage == storage &&
      other.mutable == mutable;
  @override
  int get hashCode => Object.hash(storage, mutable);
}

/// Mirrors [StorageType] with tied references.
sealed class CanonicalStorageType {
  const CanonicalStorageType();
}

final class CanonicalStorageVal extends CanonicalStorageType {
  const CanonicalStorageVal(this.valueType);
  final CanonicalValType valueType;
  @override
  bool operator ==(Object other) =>
      other is CanonicalStorageVal && other.valueType == valueType;
  @override
  int get hashCode => Object.hash('val', valueType);
}

final class CanonicalStorageI8 extends CanonicalStorageType {
  const CanonicalStorageI8();
  @override
  bool operator ==(Object other) => other is CanonicalStorageI8;
  @override
  int get hashCode => 8;
}

final class CanonicalStorageI16 extends CanonicalStorageType {
  const CanonicalStorageI16();
  @override
  bool operator ==(Object other) => other is CanonicalStorageI16;
  @override
  int get hashCode => 16;
}

/// Mirrors [ValueType] with references tied.
sealed class CanonicalValType {
  const CanonicalValType();
}

final class CanonicalValI32 extends CanonicalValType {
  const CanonicalValI32();
  @override
  bool operator ==(Object other) => other is CanonicalValI32;
  @override
  int get hashCode => 0x7f;
}

final class CanonicalValI64 extends CanonicalValType {
  const CanonicalValI64();
  @override
  bool operator ==(Object other) => other is CanonicalValI64;
  @override
  int get hashCode => 0x7e;
}

final class CanonicalValF32 extends CanonicalValType {
  const CanonicalValF32();
  @override
  bool operator ==(Object other) => other is CanonicalValF32;
  @override
  int get hashCode => 0x7d;
}

final class CanonicalValF64 extends CanonicalValType {
  const CanonicalValF64();
  @override
  bool operator ==(Object other) => other is CanonicalValF64;
  @override
  int get hashCode => 0x7c;
}

final class CanonicalValV128 extends CanonicalValType {
  const CanonicalValV128();
  @override
  bool operator ==(Object other) => other is CanonicalValV128;
  @override
  int get hashCode => 0x7b;
}

/// A tied reference: `nullable` distinguishes the nullable spellings
/// from the non-null ones.
final class CanonicalValRef extends CanonicalValType {
  const CanonicalValRef({required this.nullable, required this.heap});
  final bool nullable;
  final CanonicalHeapRef heap;
  @override
  bool operator ==(Object other) =>
      other is CanonicalValRef &&
      other.nullable == nullable &&
      other.heap == heap;
  @override
  int get hashCode => Object.hash(nullable, heap);
}

/// The abstract (non-index-carrying) heap-type kinds.
enum AbstractHeapKind {
  any,
  eq,
  i31,
  struct,
  array,
  func,
  none,
  extern,
  noExtern,
  noFunc,
  exn,
  noExn,
}

/// A resolved heap-type reference within a tied [CanonicalGroup].
sealed class CanonicalHeapRef {
  const CanonicalHeapRef();
}

/// An abstract heap kind.
final class CanonicalHeapAbstract extends CanonicalHeapRef {
  const CanonicalHeapAbstract(this.kind);
  final AbstractHeapKind kind;
  @override
  bool operator ==(Object other) =>
      other is CanonicalHeapAbstract && other.kind == kind;
  @override
  int get hashCode => kind.hashCode;
}

/// A reference within the same group being tied: the target member's
/// own group-relative position.
final class CanonicalHeapRec extends CanonicalHeapRef {
  const CanonicalHeapRec(this.position);
  final int position;
  @override
  bool operator ==(Object other) =>
      other is CanonicalHeapRec && other.position == position;
  @override
  int get hashCode => Object.hash('rec', position);
}

/// A reference to an earlier group, embedded wholesale, plus the
/// referenced member's position within its own group.
final class CanonicalHeapOuter extends CanonicalHeapRef {
  const CanonicalHeapOuter({required this.group, required this.position});
  final CanonicalGroup group;
  final int position;
  @override
  bool operator ==(Object other) =>
      other is CanonicalHeapOuter &&
      other.group == group &&
      other.position == position;
  @override
  int get hashCode => Object.hash(group, position);
}
