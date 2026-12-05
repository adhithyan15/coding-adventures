/// Canonical type-name constants and per-language mapping tables.
///
/// The Dart lane of the reference `canonical` module: the universal
/// vocabulary of IIR type strings plus [mapFrontendType], which
/// lowers language-specific annotations to canonical names.
library;

/// Signed 8-bit integer.
const String typeI8 = 'i8';

/// Signed 16-bit integer.
const String typeI16 = 'i16';

/// Signed 32-bit integer.
const String typeI32 = 'i32';

/// Signed 64-bit integer (the default integer type for most languages).
const String typeI64 = 'i64';

/// Unsigned 8-bit integer.
const String typeU8 = 'u8';

/// Unsigned 16-bit integer.
const String typeU16 = 'u16';

/// Unsigned 32-bit integer.
const String typeU32 = 'u32';

/// Unsigned 64-bit integer.
const String typeU64 = 'u64';

/// 32-bit IEEE 754 float.
const String typeF32 = 'f32';

/// 64-bit IEEE 754 double (TypeScript's `number`, Java's `double`).
const String typeF64 = 'f64';

/// Boolean (`true` / `false`).
const String typeBool = 'bool';

/// The null / nil / absent value.
const String typeNil = 'nil';

/// An interned symbol / identifier (Lisp atom, Ruby `Symbol`, etc.).
const String typeSymbol = 'symbol';

/// A UTF-8 string.
const String typeStr = 'str';

/// A first-class callable (lambda, closure, Proc, etc.).
const String typeClosure = 'closure';

/// A Lisp-style pair / cons cell.
const String typeCons = 'cons';

/// The dynamic / unknown type.
const String typeAny = 'any';

/// All canonical numeric types in declaration order.
const List<String> numericTypes = [
  typeI8,
  typeI16,
  typeI32,
  typeI64,
  typeU8,
  typeU16,
  typeU32,
  typeU64,
  typeF32,
  typeF64,
];

/// All non-numeric primitive types.
const List<String> primitiveTypes = [
  typeBool,
  typeNil,
  typeSymbol,
  typeStr,
];

/// All canonical types (numeric + primitive + structural).
///
/// `any` is deliberately excluded: it is the *absence* of a type.
const List<String> allCanonicalTypes = [
  typeI8,
  typeI16,
  typeI32,
  typeI64,
  typeU8,
  typeU16,
  typeU32,
  typeU64,
  typeF32,
  typeF64,
  typeBool,
  typeNil,
  typeSymbol,
  typeStr,
  typeClosure,
  typeCons,
];

/// Map a language-specific type annotation to the canonical IIR type string.
///
/// Returns `null` if the frontend type is not recognised — the caller
/// should then emit `"any"` and let the profiler fill it in.
///
/// All canonical type-name strings are accepted as-is regardless of
/// [language] — they need no translation.
String? mapFrontendType(String frontendType, String language) {
  // 1. Pass-through: already canonical.
  if (isCanonical(frontendType)) {
    return allCanonicalTypes.firstWhere((s) => s == frontendType);
  }

  // 2. Language-specific mappings.
  switch (language.toLowerCase()) {
    case 'twig' || 'lispy' || 'tetrad' || 'algol' || 'oct':
      return _mapTwigLike(frontendType);
    case 'typescript' || 'ts':
      return _mapTypescript(frontendType);
    case 'ruby' || 'sorbet' || 'ruby-sorbet':
      return _mapRuby(frontendType);
    case 'hack' || 'php':
      return _mapHack(frontendType);
    case 'python' || 'mypy':
      return _mapPython(frontendType);
    case 'rust' || 'c' || 'c+' || 'cpp':
      return _mapRustLike(frontendType);
    default:
      return null;
  }
}

/// Return `true` if [typeStr] is already a canonical IIR type name.
bool isCanonical(String typeStr) => allCanonicalTypes.contains(typeStr);

String? _mapTwigLike(String t) => switch (t) {
      'int' || 'integer' || 'Integer' => typeI64,
      'float' || 'double' || 'Float' => typeF64,
      'bool' || 'boolean' || 'Bool' => typeBool,
      'string' || 'String' => typeStr,
      'nil' || 'null' || 'Nil' => typeNil,
      'symbol' || 'Symbol' => typeSymbol,
      'closure' || 'fn' || 'lambda' => typeClosure,
      'cons' || 'pair' => typeCons,
      _ => null,
    };

String? _mapTypescript(String t) => switch (t) {
      // `number` is always f64; `bigint` intentionally unmapped.
      'number' => typeF64,
      'boolean' => typeBool,
      'string' => typeStr,
      'null' || 'undefined' => typeNil,
      // Dead: 'symbol' is canonical, so the pass-through above always
      // intercepts it (same shadowing exists in the reference).
      // coverage:ignore-start
      'symbol' => typeSymbol,
      // coverage:ignore-end
      'Function' || '(...args: any[]) => any' => typeClosure,
      _ => null,
    };

String? _mapRuby(String t) => switch (t) {
      'Integer' => typeI64,
      'Float' => typeF64,
      'TrueClass' || 'FalseClass' || 'T::Boolean' => typeBool,
      'String' => typeStr,
      'Symbol' => typeSymbol,
      'NilClass' => typeNil,
      'Proc' || 'Method' || 'UnboundMethod' => typeClosure,
      _ => null,
    };

String? _mapHack(String t) => switch (t) {
      'int' => typeI64,
      'float' => typeF64,
      // Dead: 'bool' is canonical, so the pass-through above always
      // intercepts it (same shadowing exists in the reference).
      // coverage:ignore-start
      'bool' => typeBool,
      // coverage:ignore-end
      'string' => typeStr,
      'null' => typeNil,
      _ => null,
    };

String? _mapPython(String t) => switch (t) {
      'int' || 'Int' => typeI64,
      'float' || 'Float' => typeF64,
      'bool' || 'Bool' => typeBool,
      'str' || 'Str' => typeStr,
      'None' || 'NoneType' => typeNil,
      _ => null,
    };

String? _mapRustLike(String t) => switch (t) {
      // Dead: these are all canonical, so the pass-through above
      // always intercepts them (same shadowing exists in the
      // reference, which lists the full vocabulary defensively).
      // coverage:ignore-start
      'i8' => typeI8,
      'i16' => typeI16,
      'i32' => typeI32,
      'i64' => typeI64,
      'u8' => typeU8,
      'u16' => typeU16,
      'u32' => typeU32,
      'u64' => typeU64,
      'f32' => typeF32,
      'f64' => typeF64,
      'bool' => typeBool,
      // coverage:ignore-end
      // C aliases.
      'char' => typeU8,
      'short' => typeI16,
      'int' || 'long' => typeI32,
      'long long' => typeI64,
      'unsigned char' => typeU8,
      'unsigned short' => typeU16,
      'unsigned int' || 'unsigned long' => typeU32,
      'unsigned long long' => typeU64,
      'float' => typeF32,
      'double' => typeF64,
      _ => null,
    };
