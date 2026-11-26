/// The declaration tables: [TypeDeclarations], [TypedModeDecl],
/// [NamedTypeDecl], [FieldDecl], [VariantDecl], and [KindDecl].
library;

/// Language-agnostic collection of type declarations emitted by a
/// parser.
///
/// Call the default constructor to create an empty instance,
/// populate it during a declaration-collection pass over the source
/// AST, then hand it to a type checker.
final class TypeDeclarations {
  TypeDeclarations(this.language)
      : namedTypes = {},
        globals = {},
        typedMode = null;

  /// Language identifier (e.g., `"twig"`, `"ruby"`, `"lua"`).
  final String language;

  /// Named type definitions indexed by name.
  ///
  /// Keys match the names used in [NamedKind] so that alias chains
  /// and structural types can be resolved via [resolve].
  final Map<String, NamedTypeDecl> namedTypes;

  /// Top-level global binding kinds indexed by name.
  final Map<String, KindDecl> globals;

  /// Typed-mode enforcement, parsed from the source module
  /// declaration. `null` is equivalent to [TypedModeDecl.off].
  TypedModeDecl? typedMode;

  /// Resolve a [KindDecl] through alias chains, depth-limited to 32.
  ///
  /// If [kind] is [NamedKind] and the name maps to a
  /// [AliasDecl], this function follows the chain until it reaches a
  /// non-alias or the depth limit. Returns [AnyKind] on cycles to
  /// prevent infinite loops.
  KindDecl resolve(KindDecl kind) {
    var current = kind;
    // 33 advances max, then Any — exactly the reference's
    // `resolve_depth` (which returns Any on entry at depth 33).
    for (var depth = 0; depth <= 32; depth++) {
      final c = current;
      if (c is NamedKind) {
        final decl = namedTypes[c.name];
        if (decl is AliasDecl) {
          current = decl.target;
          continue;
        }
      }
      return current;
    }
    return const AnyKind();
  }

  /// Return the variant names of a named union type, or `null` if the
  /// name does not refer to a union.
  List<String>? unionVariants(String name) {
    final decl = namedTypes[name];
    if (decl is UnionDecl) {
      return [for (final v in decl.variants) v.name];
    }
    return null;
  }

  @override
  bool operator ==(Object other) =>
      other is TypeDeclarations &&
      other.language == language &&
      _mapsEqual(other.namedTypes, namedTypes) &&
      _mapsEqual(other.globals, globals) &&
      other.typedMode == typedMode;

  @override
  int get hashCode =>
      Object.hash(language, _mapHash(namedTypes), _mapHash(globals), typedMode);

  @override
  String toString() =>
      'TypeDeclarations($language, $namedTypes, $globals, $typedMode)';
}

/// Enforcement mode, parsed from the source module's `(typed …)`
/// clause.
enum TypedModeDecl {
  /// Type-check results are advisory only; compilation always proceeds.
  off,

  /// Type errors are warnings.
  lenient,

  /// Type errors block compilation.
  strict,
}

/// A named type declaration — record, union, or alias.
sealed class NamedTypeDecl {
  const NamedTypeDecl();
}

/// Product type: all fields are present simultaneously.
final class RecordDecl extends NamedTypeDecl {
  const RecordDecl({this.fields = const []});

  /// Ordered list of fields (order determines constructor arity).
  final List<FieldDecl> fields;

  @override
  bool operator ==(Object other) =>
      other is RecordDecl && _listsEqual(other.fields, fields);

  @override
  int get hashCode => Object.hashAll(fields);

  @override
  String toString() => 'RecordDecl($fields)';
}

/// Sum type: exactly one variant is active at runtime.
final class UnionDecl extends NamedTypeDecl {
  const UnionDecl({this.variants = const []});

  /// Variants in declaration order (index = runtime integer tag).
  final List<VariantDecl> variants;

  @override
  bool operator ==(Object other) =>
      other is UnionDecl && _listsEqual(other.variants, variants);

  @override
  int get hashCode => Object.hashAll(variants);

  @override
  String toString() => 'UnionDecl($variants)';
}

/// Compile-time alias that resolves to another kind.
final class AliasDecl extends NamedTypeDecl {
  const AliasDecl({required this.target});

  /// The kind this alias expands to.
  final KindDecl target;

  @override
  bool operator ==(Object other) =>
      other is AliasDecl && other.target == target;

  @override
  int get hashCode => target.hashCode;

  @override
  String toString() => 'AliasDecl($target)';
}

/// A single field in a record or union variant.
final class FieldDecl {
  const FieldDecl({required this.name, required this.kind});

  /// Field name as written in the source.
  final String name;

  /// Base kind of the field's value.
  final KindDecl kind;

  @override
  bool operator ==(Object other) =>
      other is FieldDecl && other.name == name && other.kind == kind;

  @override
  int get hashCode => Object.hash(name, kind);

  @override
  String toString() => 'FieldDecl($name, $kind)';
}

/// One variant of a tagged union.
final class VariantDecl {
  const VariantDecl({required this.name, this.fields = const []});

  /// Variant constructor name (e.g., `"Circle"`).
  final String name;

  /// Fields of this variant, in declaration order.
  final List<FieldDecl> fields;

  @override
  bool operator ==(Object other) =>
      other is VariantDecl &&
      other.name == name &&
      _listsEqual(other.fields, fields);

  @override
  int get hashCode => Object.hash(name, Object.hashAll(fields));

  @override
  String toString() => 'VariantDecl($name, $fields)';
}

/// The base kind inferred for every expression during type checking.
///
/// `KindDecl` is intentionally coarse — it's the *language-of-types*
/// level, not a full refinement system.
sealed class KindDecl {
  const KindDecl();

  /// Return the IIR `type_hint` string for this kind.
  ///
  /// | `KindDecl` | `type_hint` |
  /// |------------|-------------|
  /// | `Int` | `"i64"` |
  /// | `Bool` | `"bool"` |
  /// | `Str` | `"str"` |
  /// | `Function{..}` | `"closure"` |
  /// | everything else | `"any"` |
  String toIirHint() {
    final self = this;
    if (self is IntKind) return 'i64';
    if (self is BoolKind) return 'bool';
    if (self is StrKind) return 'str';
    if (self is FunctionKind) return 'closure';
    // Nil, Symbol, List, Named, Any — all fall back to the generic path.
    return 'any';
  }

  /// True if this kind maps to a concrete (non-"any") IIR type hint.
  bool isConcreteHint() => toIirHint() != 'any';
}

/// 64-bit signed integer.
final class IntKind extends KindDecl {
  const IntKind();

  @override
  bool operator ==(Object other) => other is IntKind;

  @override
  int get hashCode => 1;

  @override
  String toString() => 'IntKind()';
}

/// Boolean (`#t` / `#f`).
final class BoolKind extends KindDecl {
  const BoolKind();

  @override
  bool operator ==(Object other) => other is BoolKind;

  @override
  int get hashCode => 2;

  @override
  String toString() => 'BoolKind()';
}

/// The empty list / null value.
final class NilKind extends KindDecl {
  const NilKind();

  @override
  bool operator ==(Object other) => other is NilKind;

  @override
  int get hashCode => 3;

  @override
  String toString() => 'NilKind()';
}

/// An interned symbol (quoted identifier).
final class SymbolKind extends KindDecl {
  const SymbolKind();

  @override
  bool operator ==(Object other) => other is SymbolKind;

  @override
  int get hashCode => 4;

  @override
  String toString() => 'SymbolKind()';
}

/// A heap-allocated string.
final class StrKind extends KindDecl {
  const StrKind();

  @override
  bool operator ==(Object other) => other is StrKind;

  @override
  int get hashCode => 5;

  @override
  String toString() => 'StrKind()';
}

/// A cons-cell linked list.
final class ListKind extends KindDecl {
  const ListKind();

  @override
  bool operator ==(Object other) => other is ListKind;

  @override
  int get hashCode => 6;

  @override
  String toString() => 'ListKind()';
}

/// A named type — look up in [TypeDeclarations.namedTypes].
final class NamedKind extends KindDecl {
  const NamedKind(this.name);

  final String name;

  @override
  bool operator ==(Object other) => other is NamedKind && other.name == name;

  @override
  int get hashCode => Object.hash(7, name);

  @override
  String toString() => 'NamedKind($name)';
}

/// A closure value of known arity.
final class FunctionKind extends KindDecl {
  const FunctionKind({required this.arity});

  /// Number of parameters the function accepts.
  final int arity;

  @override
  bool operator ==(Object other) =>
      other is FunctionKind && other.arity == arity;

  @override
  int get hashCode => Object.hash(8, arity);

  @override
  String toString() => 'FunctionKind($arity)';
}

/// Widened / unknown kind — compatible with any other kind.
final class AnyKind extends KindDecl {
  const AnyKind();

  @override
  bool operator ==(Object other) => other is AnyKind;

  @override
  int get hashCode => 9;

  @override
  String toString() => 'AnyKind()';
}

bool _listsEqual<T>(List<T> a, List<T> b) {
  if (a.length != b.length) return false;
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) return false;
  }
  return true;
}

bool _mapsEqual<K, V>(Map<K, V> a, Map<K, V> b) {
  if (a.length != b.length) return false;
  for (final k in a.keys) {
    if (!b.containsKey(k) || b[k] != a[k]) return false;
  }
  return true;
}

int _mapHash<K, V>(Map<K, V> m) {
  // XOR of per-entry hashes COMMUTES, keeping equal-maps-equal-hashes
  // regardless of insertion order (Dart maps iterate in insertion
  // order; chaining Object.hash over entries would not commute).
  var h = 0;
  for (final e in m.entries) {
    h ^= Object.hash(e.key, e.value);
  }
  return h;
}
