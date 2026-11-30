/// Module-form parsing — `(module ...)` text into [WasmModule].
///
/// Turns a nested S-expression tree into exactly the [WasmModule] shape
/// the binary parser would have produced — including encoding every
/// function body straight to raw WASM bytecode, not a parallel
/// text-specific instruction AST.
///
/// Two passes, because WAT allows forward references: pass 1 collects
/// every symbolic name per index space (imports first, then definitions
/// in textual order); pass 2 builds, with every `$name` resolvable.
library;

import 'dart:convert';
import 'dart:typed_data';

import 'package:coding_adventures_wasm_leb128/wasm_leb128.dart';
import 'package:coding_adventures_wasm_opcodes/wasm_opcodes.dart';
import 'package:coding_adventures_wasm_types/wasm_types.dart';

import 'errors.dart';
import 'numeric.dart';
import 'sexpr.dart';

/// Parse a whole WAT source text: the plain-`.wat` entry point, and also
/// what a `.wast` script's `(module quote "...")` directive re-parses.
///
/// Accepts both the explicit single-`(module ...)` form and the
/// abbreviated bare-field-list form (what `comments.wast`/`block.wast`
/// quote directives concatenate to).
WasmModule parseModule(String src) {
  final exprs = parseSource(src);
  if (exprs.length == 1) {
    final single = exprs.single.asList();
    if (single != null &&
        single.isNotEmpty &&
        single.first.asAtom() == 'module') {
      return parseModuleExpr(exprs.single);
    }
  }
  if (exprs.isEmpty) throw const UnexpectedEof();
  final desugared = _desugarInlineImports(exprs);
  final ctx = ModuleCtx();
  _collectSymbols(desugared, ctx);
  _build(desugared, ctx);
  return ctx.module;
}

/// As [parseModule], but starting from an already-parsed `(module ...)`
/// [SExpr] — the entry point the script parser uses.
WasmModule parseModuleExpr(SExpr moduleExpr) {
  final items = moduleExpr.asList();
  if (items == null) {
    throw UnexpectedToken(moduleExpr.pos, 'atom', 'a (module ...) list');
  }
  if (items.isEmpty || items.first.asAtom() != 'module') {
    throw UnexpectedToken(moduleExpr.pos,
        items.isEmpty ? '' : (items.first.asAtom() ?? ''), "'module'");
  }
  // Skip the leading `module` atom and an optional module-name
  // identifier (`(module $name ...)`), neither affecting encoding.
  var fields = items.sublist(1);
  while (fields.isNotEmpty && fields.first.asAtom()?.startsWith(r'$') == true) {
    fields = fields.sublist(1);
  }
  final desugared = _desugarInlineImports(fields);
  final ctx = ModuleCtx();
  _collectSymbols(desugared, ctx);
  _build(desugared, ctx);
  return ctx.module;
}

/// Desugars WAT's inline-import shorthand — `(func $f? (import "m" "n")
/// ...rest)` (same for table/memory/global/tag) — into the equivalent
/// explicit `(import "m" "n" (func $f? ...rest))` form, so collection
/// and building only ever understand one import shape.
List<SExpr> _desugarInlineImports(List<SExpr> fields) => [
      for (final f in fields) ..._desugarOneInlineImport(f),
    ];

List<SExpr> _desugarOneInlineImport(SExpr f) {
  final items = f.asList();
  if (items == null) return [f];
  final pos = f.pos;
  final kind = items.isEmpty ? '' : (items.first.asAtom() ?? '');
  if (!const {'func', 'table', 'memory', 'global', 'tag'}.contains(kind)) {
    return [f];
  }
  var nameEnd = 1;
  final hadName = items.length > nameEnd &&
      items[nameEnd].asAtom()?.startsWith(r'$') == true;
  if (hadName) nameEnd += 1;
  // Zero or more `(export "e")` clauses between the optional name and
  // a possible `(import "m" "n")` — the combined-abbreviation shape.
  var i = nameEnd;
  final exportClauses = <List<SExpr>>[];
  while (i < items.length && items[i].isKeywordList('export')) {
    exportClauses.add(items[i].asList()!);
    i += 1;
  }
  final candidate = i < items.length ? items[i] : null;
  if (candidate == null || !candidate.isKeywordList('import')) {
    return [f];
  }
  final importItems = candidate.asList()!;
  if (importItems.length != 3) {
    return [f]; // malformed; let normal parsing surface a real error
  }
  final moduleName = importItems[1];
  final fieldName = importItems[2];
  // Synthesize a name when the field has none, so captured export
  // clauses have a `$name` to reference.
  final synthName = '\$__inline_import_export_$pos';
  final descItems = <SExpr>[items[0]]; // kind atom
  if (hadName) {
    descItems.add(items[1]);
  } else if (exportClauses.isNotEmpty) {
    descItems.add(SExprAtom(synthName, pos));
  }
  descItems.addAll(items.sublist(i + 1)); // everything after (import ...)
  final desc = SExprList(descItems, pos);
  final importField =
      SExprList([SExprAtom('import', pos), moduleName, fieldName, desc], pos);

  if (exportClauses.isEmpty) return [importField];
  // NOTE: if/else (not a ternary) so VM coverage attributes hits here.
  final String targetName;
  if (hadName) {
    targetName = items[1].asAtom()!;
  } else {
    targetName = synthName;
  }
  final out = <SExpr>[importField];
  for (final export in exportClauses) {
    // `(export "e")` -> top-level `(export "e" (kind $target))`.
    final nameStr = export.length > 1 ? export[1] : SExprStr(Uint8List(0), pos);
    final target =
        SExprList([SExprAtom(kind, pos), SExprAtom(targetName, pos)], pos);
    out.add(SExprList([SExprAtom('export', pos), nameStr, target], pos));
  }
  return out;
}

class ModuleCtx {
  final WasmModule module = WasmModule();
  final Map<String, int> typeNames = {};
  final Map<String, int> funcNames = {};
  final Map<String, int> tableNames = {};
  final Map<String, int> memoryNames = {};
  final Map<String, int> globalNames = {};

  /// A data segment's own `$id` -> its index in `module.data`.
  final Map<String, int> dataNames = {};

  /// An element segment's own `$id` -> its index in `module.elements`.
  final Map<String, int> elemNames = {};

  /// A tag's own `$id` -> its index in the combined tag index space
  /// (imports first, then module-defined).
  final Map<String, int> tagNames = {};

  /// A struct type's named fields: flat type-section index ->
  /// (`$field-name` -> field index).
  final Map<int, Map<String, int>> structFieldNames = {};
}

int _resolveIdx(Map<String, int> map, SExpr expr, String space) {
  if (expr is SExprAtom) {
    if (expr.value.startsWith(r'$')) {
      final idx = map[expr.value];
      if (idx == null) {
        throw UnknownIdentifier(expr.pos, expr.value, space);
      }
      return idx;
    }
    return _parseU32Index(expr.value, expr.pos);
  }
  throw UnexpectedToken(expr.pos, 'list', 'an index or \$identifier');
}

/// Resolve a concrete `(ref $t)`/`(ref null $t)` type reference [idx]
/// to the right [ValueType] variant for the composite kind [idx] names.
/// An index `typeKinds` doesn't cover falls back to the func variants.
ValueType _concreteRefValueType(WasmModule module, int idx, bool nullable) {
  final kind =
      idx >= 0 && idx < module.typeKinds.length ? module.typeKinds[idx] : null;
  if (kind is TypeKindStruct) {
    return nullable ? ValueTypeStructRef(idx) : ValueTypeNonNullStructRef(idx);
  }
  if (kind is TypeKindArray) {
    return nullable ? ValueTypeArrayRef(idx) : ValueTypeNonNullArrayRef(idx);
  }
  return nullable
      ? ValueTypeConcreteFuncRef(idx)
      : ValueTypeNonNullConcreteFuncRef(idx);
}

ValueType _parseValueType(
    SExpr expr, Map<String, int> typeNames, WasmModule module) {
  final items = expr.asList();
  if (items != null) {
    // `(ref null X)` — nullable abstract or concrete heap type.
    if (items.length == 3 &&
        items[0].asAtom() == 'ref' &&
        items[1].asAtom() == 'null') {
      final heap = items[2].asAtom();
      switch (heap) {
        case 'func':
          return ValueType.funcref;
        case 'extern':
          return ValueType.externref;
        case 'i31':
          return ValueType.i31ref;
        case 'eq':
          return ValueType.eqref;
        case 'struct':
          return ValueType.structRefAny;
        case 'any':
          return ValueType.anyref;
      }
      if (heap == null) {
        throw UnexpectedToken(expr.pos, 'list', 'a value type');
      }
      return _concreteRefValueType(
          module, _resolveIdx(typeNames, items[2], 'type'), true);
    }
    // `(ref i31)` — same variant as `(ref null i31)` by design.
    if (items.length == 2 &&
        items[0].asAtom() == 'ref' &&
        items[1].asAtom() == 'i31') {
      return ValueType.i31ref;
    }
    // `(ref array)` — non-null abstract array-hierarchy top.
    if (items.length == 2 &&
        items[0].asAtom() == 'ref' &&
        items[1].asAtom() == 'array') {
      return ValueType.nonNullArrayAny;
    }
    // `(ref any)` — non-null abstract `any`-hierarchy top.
    if (items.length == 2 &&
        items[0].asAtom() == 'ref' &&
        items[1].asAtom() == 'any') {
      return ValueType.nonNullAnyref;
    }
    // `(ref $t)` — non-null concrete reference. After the keyword
    // checks above so it only catches real type references. Non-null
    // `(ref eq)`/`(ref struct)`/`(ref func)`/`(ref extern)` stay
    // unrecognized (rejected via resolve_idx below).
    if (items.length == 2 && items[0].asAtom() == 'ref') {
      return _concreteRefValueType(
          module, _resolveIdx(typeNames, items[1], 'type'), false);
    }
    throw UnexpectedToken(expr.pos, 'list', 'a value type');
  }
  final s = expr.asAtom();
  if (s == null) {
    throw UnexpectedToken(expr.pos, 'list', 'a value type');
  }
  switch (s) {
    case 'i32':
      return ValueType.i32;
    case 'i64':
      return ValueType.i64;
    case 'f32':
      return ValueType.f32;
    case 'f64':
      return ValueType.f64;
    case 'v128':
      return ValueType.v128;
    case 'funcref':
      return ValueType.funcref;
    case 'externref':
      return ValueType.externref;
    case 'i31ref':
      return ValueType.i31ref;
    case 'eqref':
      return ValueType.eqref;
    case 'structref':
      return ValueType.structRefAny;
    case 'arrayref':
      return ValueType.arrayRefAny;
    case 'anyref':
      return ValueType.anyref;
    case 'nullref':
      return ValueType.nullRef;
    case 'nullfuncref':
      return ValueType.nullFuncref;
    case 'nullexternref':
      return ValueType.nullExternref;
    case 'nullexnref':
      return ValueType.nullExnref;
    case 'exnref':
      return ValueType.exnref;
    default:
      throw UnexpectedToken(expr.pos, s, 'a value type');
  }
}

/// Parse a `ref.null` heap-type immediate keyword into its binary
/// heap-type immediate bytes.
List<int> _parseRefNullHeapType(SExpr expr, Map<String, int> typeNames) {
  final s = expr.asAtom();
  if (s == null) {
    throw UnexpectedToken(
        expr.pos, 'list', 'a heap type (func, extern, i31, or a type name)');
  }
  switch (s) {
    case 'func':
      return [0x70];
    case 'extern':
      return [0x6f];
    case 'i31':
      return [0x6c];
    case 'any':
      return [0x6e];
    case 'exn':
      return [0x69];
    case 'none':
      return [0x71];
    case 'nofunc':
      return [0x73];
    case 'noextern':
      return [0x72];
    case 'noexn':
      return [0x74];
    case 'eq':
      return [0x6d];
    case 'struct':
      return [0x6b];
    default:
      final idx = _resolveIdx(typeNames, expr, 'type');
      return [0x63, ...encodeUnsigned(idx)];
  }
}

/// Whether a `ref.test`/`ref.cast` type-immediate S-expression denotes a
/// NULLABLE reference type: the three-item `(ref null X)` form is
/// nullable, the two-item `(ref X)` form is non-null, and every
/// bare-atom spelling is nullable by text-format convention.
bool _heapTypeExprIsNullable(SExpr tyExpr) {
  final items = tyExpr.asList();
  if (items != null) {
    if (items.length == 3 &&
        items[0].asAtom() == 'ref' &&
        items[1].asAtom() == 'null') {
      return true;
    }
    if (items.length == 2 && items[0].asAtom() == 'ref') {
      return false;
    }
  }
  return true;
}

/// Parse a `(func (param ...) (result ...))`-style signature list into
/// a [FuncType].
FuncType _parseFuncSignature(
    List<SExpr> fields, Map<String, int> typeNames, WasmModule module) {
  final params = <ValueType>[];
  final results = <ValueType>[];
  for (final f in fields) {
    if (f.isKeywordList('param')) {
      final items = f.asList()!;
      // `(param $name type)` (exactly one, named) or
      // `(param type type ...)` (positional, any count).
      if (items.length == 3 && items[1].asAtom()?.startsWith(r'$') == true) {
        params.add(_parseValueType(items[2], typeNames, module));
      } else {
        for (final t in items.sublist(1)) {
          params.add(_parseValueType(t, typeNames, module));
        }
      }
    } else if (f.isKeywordList('result')) {
      final items = f.asList()!;
      for (final t in items.sublist(1)) {
        results.add(_parseValueType(t, typeNames, module));
      }
    }
  }
  return FuncType(params: params, results: results);
}

/// Find-or-insert [ty] into `module.types`, returning its index — the
/// implicit type deduplication WAT does for signatures that aren't an
/// explicit `(type $t)` reference. Skips dummy struct/array slots.
int _dedupType(WasmModule module, FuncType ty) {
  bool isRealFuncSlot(int p) {
    if (p < 0 || p >= module.typeKinds.length) return true;
    final kind = module.typeKinds[p];
    return kind is! TypeKindStruct && kind is! TypeKindArray;
  }

  // The first index satisfying BOTH the value match and the
  // real-func-slot guard together, in one pass.
  for (var p = 0; p < module.types.length; p++) {
    if (module.types[p] == ty && isRealFuncSlot(p)) return p;
  }
  module.types.add(ty);
  module.typeSubtyping.add(TypeSubtyping.defaultSubtyping);
  // Keep `typeKinds` in lockstep with `types` once any struct/array
  // type (or any kinds entry at all) exists in the module.
  if (module.typeKinds.isNotEmpty ||
      module.structTypes.isNotEmpty ||
      module.arrayTypes.isNotEmpty) {
    // Unreachable in practice (mirrors the reference's own defensive
    // loop): pass 1 keeps typeKinds in exact lockstep with types
    // whenever kinds are active, and every dedup appends exactly one
    // of each, so the backfill condition never holds here.
    // coverage:ignore-start
    while (module.typeKinds.length < module.types.length - 1) {
      module.typeKinds.add(const TypeKindFunc());
    }
    // coverage:ignore-end
    module.typeKinds.add(const TypeKindFunc());
  }
  return module.types.length - 1;
}

/// Which composite-type shape one `(type ...)`/`(rec ...)` group member
/// declares — peeked from the body's head keyword only.
enum _MemberKind { func, struct, array }

/// Peek [sigForm]'s head keyword to determine its [_MemberKind],
/// WITHOUT parsing the body. Defaults to func for missing or
/// unrecognized shapes (validation is the real parser's job).
_MemberKind _peekMemberKind(List<SExpr>? sigForm) {
  if (sigForm == null) return _MemberKind.func;
  final List<SExpr> sig = sigForm;
  String? bodyHead;
  if (sig.isNotEmpty && sig.first.asAtom() == 'sub') {
    var rest = sig.sublist(1);
    if (rest.isNotEmpty && rest.first.asAtom() == 'final') {
      rest = rest.sublist(1);
    }
    if (rest.isNotEmpty && rest.first.asList() == null) {
      rest = rest.sublist(1);
    }
    bodyHead = rest.isEmpty ? null : rest.first.asList()?.firstOrNull?.asAtom();
  } else {
    bodyHead = sig.isEmpty ? null : sig.first.asAtom();
  }
  switch (bodyHead) {
    case 'struct':
      return _MemberKind.struct;
    case 'array':
      return _MemberKind.array;
    default:
      return _MemberKind.func;
  }
}

/// One `(type ...)`/`(rec ...)` group member's fully-parsed composite
/// body.
sealed class _ParsedComposite {
  const _ParsedComposite();
}

final class _ParsedFunc extends _ParsedComposite {
  const _ParsedFunc(this.type);
  final FuncType type;
}

final class _ParsedStruct extends _ParsedComposite {
  const _ParsedStruct(this.type, this.fieldNames);
  final StructType type;
  final Map<String, int> fieldNames;
}

final class _ParsedArray extends _ParsedComposite {
  const _ParsedArray(this.type);
  final ArrayType type;
}

/// Parses one type-section entry's signature form: either a bare
/// `(func ...)`/`(struct ...)`/`(array ...)` body or the `(sub [final]
/// $parent? (comptype))` wrapper. Returns the body plus the declared
/// supertype (if any) and finality.
(_ParsedComposite, int?, bool) _parseCompositeBody(int pos,
    List<SExpr>? sigForm, Map<String, int> typeNames, WasmModule module) {
  if (sigForm == null) {
    return (
      _ParsedFunc(FuncType(params: [], results: [])),
      null,
      true,
    );
  }
  final List<SExpr> sig = sigForm;
  if (sig.isNotEmpty && sig.first.asAtom() == 'sub') {
    var rest = sig.sublist(1);
    var isFinal = false;
    if (rest.isNotEmpty && rest.first.asAtom() == 'final') {
      isFinal = true;
      rest = rest.sublist(1);
    }
    int? supertype;
    if (rest.isNotEmpty && rest.first.asList() == null) {
      supertype = _resolveIdx(typeNames, rest.first, 'type');
      rest = rest.sublist(1);
    }
    final body = rest.isEmpty ? null : rest.first.asList();
    if (body == null) {
      throw UnexpectedToken(pos, '',
          "a composite type body ('(func ...)'/'(struct ...)'/'(array ...)') inside 'sub'");
    }
    switch (body.isEmpty ? null : body.first.asAtom()) {
      case 'struct':
        final (st, fieldNames) = _parseStructBody(body, typeNames, module);
        return (_ParsedStruct(st, fieldNames), supertype, isFinal);
      case 'array':
        final at = _parseArrayBody(pos, body, typeNames, module);
        return (_ParsedArray(at), supertype, isFinal);
      default:
        _rejectNonFuncBody(pos, body);
        final funcType = _parseFuncSignature(
            body.length > 1 ? body.sublist(1) : const [], typeNames, module);
        return (_ParsedFunc(funcType), supertype, isFinal);
    }
  }
  switch (sig.isEmpty ? null : sig.first.asAtom()) {
    case 'struct':
      final (st, fieldNames) = _parseStructBody(sig, typeNames, module);
      return (_ParsedStruct(st, fieldNames), null, true);
    case 'array':
      final at = _parseArrayBody(pos, sig, typeNames, module);
      return (_ParsedArray(at), null, true);
    default:
      _rejectNonFuncBody(pos, sig);
      final funcType = _parseFuncSignature(
          sig.length > 1 ? sig.sublist(1) : const [], typeNames, module);
      return (_ParsedFunc(funcType), null, true);
  }
}

/// Reject a bare unknown composite-type keyword reaching a func-body
/// path — something neither `func`, `struct`, nor `array`.
void _rejectNonFuncBody(int pos, List<SExpr> body) {
  final head = body.isEmpty ? null : body.first.asAtom();
  if (head != null && head != 'func') {
    throw UnexpectedToken(pos, head,
        "a composite type body ('(func ...)', '(struct ...)', or '(array ...)')");
  }
}

/// Parse a field/element's storage type: packed `i8`/`i16` or an
/// ordinary value type.
StorageType _parseStorageType(
    SExpr expr, Map<String, int> typeNames, WasmModule module) {
  final atom = expr.asAtom();
  if (atom == 'i8') return const StorageTypeI8();
  if (atom == 'i16') return const StorageTypeI16();
  return StorageTypeVal(_parseValueType(expr, typeNames, module));
}

/// Parse one field/element's full storage description, including an
/// optional `(mut ...)` wrapper.
(StorageType, bool) _parseFieldStorage(
    SExpr expr, Map<String, int> typeNames, WasmModule module) {
  if (expr.isKeywordList('mut')) {
    final items = expr.asList()!;
    final inner = expectGet(items, 1);
    return (_parseStorageType(inner, typeNames, module), true);
  }
  return (_parseStorageType(expr, typeNames, module), false);
}

/// Parse a `(struct (field ...) ...)` type body into a [StructType]
/// plus its `$name -> field index` table.
(StructType, Map<String, int>) _parseStructBody(
    List<SExpr> sig, Map<String, int> typeNames, WasmModule module) {
  final fields = <FieldType>[];
  final fieldNames = <String, int>{};
  for (final clause in sig.sublist(1)) {
    final items = clause.asList();
    if (items == null) {
      throw UnexpectedToken(clause.pos, 'atom', "a '(field ...)' clause");
    }
    if (items.isEmpty || items.first.asAtom() != 'field') {
      throw UnexpectedToken(
          clause.pos,
          items.isEmpty ? 'list' : (items.first.asAtom() ?? 'list'),
          "a '(field ...)' clause");
    }
    var rest = items.sublist(1);
    String? name;
    final first = rest.isEmpty ? null : rest.first.asAtom();
    if (first != null && first.startsWith(r'$')) {
      name = first;
      rest = rest.sublist(1);
    }
    if (name != null) {
      if (rest.length != 1) {
        throw UnexpectedToken(clause.pos, '',
            "a named field ('(field \$name storage)') to have exactly one storage type");
      }
      final (storage, mutable) = _parseFieldStorage(rest[0], typeNames, module);
      if (fieldNames.containsKey(name)) {
        throw DuplicateIdentifier(clause.pos, name, 'field');
      }
      fieldNames[name] = fields.length;
      fields.add(FieldType(storage: storage, mutable: mutable));
    } else {
      for (final entry in rest) {
        final (storage, mutable) = _parseFieldStorage(entry, typeNames, module);
        fields.add(FieldType(storage: storage, mutable: mutable));
      }
    }
  }
  return (StructType(fields: fields), fieldNames);
}

/// Parse an `(array storage)` / `(array (mut storage))` type body.
ArrayType _parseArrayBody(
    int pos, List<SExpr> sig, Map<String, int> typeNames, WasmModule module) {
  if (sig.length < 2) {
    throw UnexpectedToken(pos, '', 'an array element storage type');
  }
  final (storage, mutable) = _parseFieldStorage(sig[1], typeNames, module);
  return ArrayType(element: FieldType(storage: storage, mutable: mutable));
}

/// Extract one `(type $name? sig_form?)` member's own signature form
/// (the trailing body list, if any).
List<SExpr>? _memberSigForm(List<SExpr> items) {
  var rest = items.sublist(1);
  if (rest.isNotEmpty && rest.first.asAtom()?.startsWith(r'$') == true) {
    rest = rest.sublist(1);
  }
  return rest.isEmpty ? null : rest.first.asList();
}

/// The flat type-section index a concrete reference [ValueType] names,
/// or `null` for a non-reference/abstract-heap-type value.
int? _referencedTypeIdx(ValueType vt) => switch (vt) {
      ValueTypeConcreteFuncRef(index: final i) => i,
      ValueTypeNonNullConcreteFuncRef(index: final i) => i,
      ValueTypeStructRef(index: final i) => i,
      ValueTypeNonNullStructRef(index: final i) => i,
      ValueTypeArrayRef(index: final i) => i,
      ValueTypeNonNullArrayRef(index: final i) => i,
      _ => null,
    };

/// As [_referencedTypeIdx], for one field/element's storage type.
int? _fieldReferencedTypeIdx(FieldType f) => switch (f.storage) {
      StorageTypeVal(valueType: final vt) => _referencedTypeIdx(vt),
      StorageTypeI8() || StorageTypeI16() => null,
    };

extension _FirstOrNull<T> on List<T> {
  T? get firstOrNull => isEmpty ? null : first;
}

void _collectSymbols(List<SExpr> fields, ModuleCtx ctx) {
  // `type`/`rec` declarations first, each group in two phases so any
  // member can forward-reference (even self-reference) any other
  // member of its OWN group: phase A registers every name and reserves
  // indices with placeholders; phase B parses real bodies.
  for (final f in fields) {
    final List<SExpr> members;
    if (f.isKeywordList('rec')) {
      final items = f.asList()!;
      for (final m in items.sublist(1)) {
        if (!m.isKeywordList('type')) {
          throw UnexpectedToken(m.pos, m.asAtom() ?? 'list',
              "a '(type ...)' field inside a '(rec ...)' group");
        }
      }
      members = items.sublist(1);
    } else if (f.isKeywordList('type')) {
      members = [f];
    } else {
      continue;
    }

    final groupStart = ctx.module.types.length;
    final groupSize = members.length;

    // Phase A: register names, reserve indices with placeholder bodies
    // — including each member's composite KIND (cheap head peek), so
    // phase B resolves forward `(ref $t)` siblings to the right
    // ValueType variant.
    final memberKinds = <_MemberKind>[];
    for (var i = 0; i < members.length; i++) {
      final m = members[i];
      final items = m.asList()!;
      if (items.length > 1) {
        final name = items[1].asAtom();
        if (name != null && name.startsWith(r'$')) {
          _insertUnique(ctx.typeNames, name, groupStart + i, m.pos, 'type');
        }
      }
      final kind = _peekMemberKind(_memberSigForm(items));
      memberKinds.add(kind);

      ctx.module.types.add(FuncType(params: [], results: []));
      ctx.module.typeSubtyping.add(TypeSubtyping(
          supertype: null,
          isFinal: true,
          recGroupSize: groupSize,
          recGroupPosition: i));
      // `typeKinds` stays EMPTY (legacy "every type is a func") while
      // every member so far is a func and it hasn't started yet. The
      // moment a struct/array member appears (or it's already active),
      // every slot needs a real entry.
      if (kind != _MemberKind.func || ctx.module.typeKinds.isNotEmpty) {
        while (ctx.module.typeKinds.length + 1 < ctx.module.types.length) {
          ctx.module.typeKinds.add(const TypeKindFunc());
        }
        // The real struct/array `k` isn't known until phase B; the
        // placeholder is never read before then (only the variant
        // itself matters during parsing).
        switch (kind) {
          case _MemberKind.func:
            ctx.module.typeKinds.add(const TypeKindFunc());
            break;
          case _MemberKind.struct:
            ctx.module.typeKinds.add(const TypeKindStruct(0xffffffff));
            break;
          case _MemberKind.array:
            ctx.module.typeKinds.add(const TypeKindArray(0xffffffff));
            break;
        }
      }
    }

    // Phase B: parse every member's real body.
    for (var i = 0; i < members.length; i++) {
      final m = members[i];
      final items = m.asList()!;
      final sigForm = _memberSigForm(items);
      final (composite, supertype, isFinal) =
          _parseCompositeBody(m.pos, sigForm, ctx.typeNames, ctx.module);
      // Numeric references bypass name registration, so reject any
      // landing at or past this group's own end (a later,
      // not-yet-started group): only this group or earlier ones resolve.
      final maxAllowed = groupStart + groupSize;
      final referenced = <int>[];
      switch (composite) {
        case _ParsedFunc(type: final ft):
          for (final vt in [...ft.params, ...ft.results]) {
            final idx = _referencedTypeIdx(vt);
            if (idx != null) referenced.add(idx);
          }
        case _ParsedStruct(type: final st, fieldNames: _):
          for (final f in st.fields) {
            final idx = _fieldReferencedTypeIdx(f);
            if (idx != null) referenced.add(idx);
          }
        case _ParsedArray(type: final at):
          final idx = _fieldReferencedTypeIdx(at.element);
          if (idx != null) referenced.add(idx);
      }
      for (final idx in [...referenced, if (supertype != null) supertype]) {
        if (idx >= maxAllowed) {
          throw UnknownIdentifier(m.pos, idx.toString(), 'type');
        }
      }
      final idx = groupStart + i;
      switch (composite) {
        case _ParsedFunc(type: final funcType):
          ctx.module.types[idx] = funcType;
          _setSubtyping(ctx.module, idx, supertype, isFinal);
        case _ParsedStruct(type: final structType, fieldNames: final names):
          final k = ctx.module.structTypes.length;
          ctx.module.structTypes.add(structType);
          ctx.module.typeKinds[idx] = TypeKindStruct(k);
          ctx.structFieldNames[idx] = names;
          _setSubtyping(ctx.module, idx, supertype, isFinal);
        case _ParsedArray(type: final arrayType):
          final k = ctx.module.arrayTypes.length;
          ctx.module.arrayTypes.add(arrayType);
          ctx.module.typeKinds[idx] = TypeKindArray(k);
          _setSubtyping(ctx.module, idx, supertype, isFinal);
      }
    }
  }

  // Imports occupy the lowest indices per index space, in textual
  // import order regardless of interleaving. The storage arrays mirror
  // the binary format (definitions only, never imports), so only the
  // per-kind counters track import indices here.
  var importFuncI = 0;
  var importTableI = 0;
  var importMemoryI = 0;
  var importGlobalI = 0;
  var importTagI = 0;
  for (final f in fields) {
    if (!f.isKeywordList('import')) continue;
    final items = f.asList()!;
    final desc = items.length > 3 ? items[3].asList() : null;
    if (desc == null) {
      throw UnexpectedToken(f.pos, '', 'an import description');
    }
    final kind = desc.isEmpty ? '' : (desc.first.asAtom() ?? '');
    // NOTE: mirrors the reference, which registers desc[1] as a name
    // whenever it is ANY atom here (unlike the definitions loop below,
    // which requires a `$` prefix). A bare positional atom (e.g. an
    // unnamed memory import's leading limit number) therefore lands in
    // the name map — write-only/harmless in practice (resolution only
    // ever looks up `$`-prefixed names), but a second identical one
    // trips duplicate detection just like the reference does.
    final name = desc.length > 1 ? desc[1].asAtom() : null;
    switch (kind) {
      case 'func':
        if (name != null) {
          _insertUnique(ctx.funcNames, name, importFuncI, f.pos, 'func');
        }
        importFuncI += 1;
        break;
      case 'table':
        if (name != null) {
          _insertUnique(ctx.tableNames, name, importTableI, f.pos, 'table');
        }
        importTableI += 1;
        break;
      case 'memory':
        if (name != null) {
          _insertUnique(ctx.memoryNames, name, importMemoryI, f.pos, 'memory');
        }
        importMemoryI += 1;
        break;
      case 'global':
        if (name != null) {
          _insertUnique(ctx.globalNames, name, importGlobalI, f.pos, 'global');
        }
        importGlobalI += 1;
        break;
      case 'tag':
        if (name != null) {
          _insertUnique(ctx.tagNames, name, importTagI, f.pos, 'tag');
        }
        importTagI += 1;
        break;
      default:
        break;
    }
    ctx.module.imports
        .add(_buildImportShell(items, desc, kind, ctx.typeNames, ctx.module));
  }

  // Non-import definitions in textual order. Each name resolves to
  // `numImportX + storage.length` (fixed import count plus real
  // definitions so far); storage arrays stay definitions-only.
  final numImportFuncs = importFuncI;
  final numImportTables = importTableI;
  final numImportMemories = importMemoryI;
  final numImportGlobals = importGlobalI;
  final numImportTags = importTagI;
  var dataI = 0;
  var elemI = 0;
  for (final f in fields) {
    final items = f.asList();
    if (items == null) continue;
    String? secondName() {
      final n = items.length > 1 ? items[1].asAtom() : null;
      return n != null && n.startsWith(r'$') ? n : null;
    }

    if (f.isKeywordList('func')) {
      final name = secondName();
      if (name != null) {
        _insertUnique(ctx.funcNames, name,
            numImportFuncs + ctx.module.functions.length, f.pos, 'func');
      }
      ctx.module.functions.add(0); // fixed in pass 2
      ctx.module.code.add(FunctionBody(
          locals: [], code: Uint8List.fromList([0x0b]))); // fixed in pass 2
    } else if (f.isKeywordList('table')) {
      final name = secondName();
      if (name != null) {
        _insertUnique(ctx.tableNames, name,
            numImportTables + ctx.module.tables.length, f.pos, 'table');
      }
      ctx.module.tables.add(TableType(
          elementType: funcRef,
          limits: const Limits(min: 0),
          is64: false)); // fixed in pass 2
      ctx.module.tableConcreteElementTypes.add(null);
    } else if (f.isKeywordList('memory')) {
      final name = secondName();
      if (name != null) {
        _insertUnique(ctx.memoryNames, name,
            numImportMemories + ctx.module.memories.length, f.pos, 'memory');
      }
      ctx.module.memories
          .add(MemoryType(const Limits(min: 0))); // fixed in pass 2
    } else if (f.isKeywordList('global')) {
      final name = secondName();
      if (name != null) {
        _insertUnique(ctx.globalNames, name,
            numImportGlobals + ctx.module.globals.length, f.pos, 'global');
      }
      ctx.module.globals.add(GlobalEntry(
          globalType:
              const GlobalType(valueType: ValueType.i32, mutable: false),
          initExpr: Uint8List.fromList([0x0b])));
    } else if (f.isKeywordList('tag')) {
      final name = secondName();
      if (name != null) {
        _insertUnique(ctx.tagNames, name,
            numImportTags + ctx.module.tags.length, f.pos, 'tag');
      }
      ctx.module.tags.add(0); // fixed in pass 2
    } else if (f.isKeywordList('data')) {
      // No placeholder: pass 2 appends; the counter tracks the index.
      final name = secondName();
      if (name != null) {
        _insertUnique(ctx.dataNames, name, dataI, f.pos, 'data');
      }
      dataI += 1;
    } else if (f.isKeywordList('elem')) {
      final name = secondName();
      if (name != null) {
        _insertUnique(ctx.elemNames, name, elemI, f.pos, 'elem');
      }
      elemI += 1;
    }
  }
}

/// Overwrite entry [idx]'s declared supertype/finality, preserving its
/// rec-group metadata (Dart [TypeSubtyping] is immutable, so this
/// replaces the entry rather than mutating fields).
void _setSubtyping(WasmModule module, int idx, int? supertype, bool isFinal) {
  final old = module.typeSubtyping[idx];
  module.typeSubtyping[idx] = TypeSubtyping(
      supertype: supertype,
      isFinal: isFinal,
      recGroupSize: old.recGroupSize,
      recGroupPosition: old.recGroupPosition);
}

void _insertUnique(
    Map<String, int> map, String name, int idx, int pos, String space) {
  if (map.containsKey(name)) {
    throw DuplicateIdentifier(pos, name, space);
  }
  map[name] = idx;
}

ImportEntry _buildImportShell(List<SExpr> items, List<SExpr> desc, String kind,
    Map<String, int> typeNames, WasmModule module) {
  // NOTE: the reference indexes items[1]/items[2] directly (panicking
  // on a short `(import)` form); this port raises a clean error for
  // the same malformed input instead of crashing.
  SExpr itemAt(int i, String expected) {
    if (i < 0 || i >= items.length) throw const UnexpectedEof();
    return items[i];
  }

  String readName(int i, String expected) {
    final e = itemAt(i, expected);
    if (e is! SExprStr) {
      throw UnexpectedToken(e.pos, '', expected);
    }
    try {
      return utf8.decode(e.bytes, allowMalformed: false);
    } on FormatException {
      throw InvalidUtf8(e.pos);
    }
  }

  final moduleName = readName(1, 'a module name string');
  final name = readName(2, 'an import name string');
  final ImportTypeInfo typeInfo;
  switch (kind) {
    case 'func':
      typeInfo = const ImportFunction(0); // fixed in pass 2
      break;
    case 'table':
      // `desc` is `(table $name? i64? limits reftype)`.
      final limitsStart =
          desc.length > 1 && desc[1].asAtom()?.startsWith(r'$') == true ? 2 : 1;
      var rest = desc.sublist(limitsStart);
      final is64 = rest.isNotEmpty && rest.first.asAtom() == 'i64';
      if (is64) rest = rest.sublist(1);
      var digitCount = 0;
      while (digitCount < rest.length &&
          rest[digitCount].asAtom() != null &&
          _looksLikeUintLiteral(rest[digitCount].asAtom()!)) {
        digitCount += 1;
      }
      final limits = is64
          ? _parseLimits64(rest.sublist(0, digitCount))
          : _parseLimits(rest.sublist(0, digitCount));
      final reftype = expectGet(rest, digitCount);
      final int elementType;
      switch (reftype.asAtom()) {
        case 'funcref':
          elementType = funcRef;
          break;
        case 'externref':
          elementType = externRef;
          break;
        default:
          throw UnexpectedToken(
              reftype.pos, reftype.asAtom() ?? 'list', 'funcref or externref');
      }
      typeInfo = ImportTable(
          TableType(elementType: elementType, limits: limits, is64: is64));
      break;
    case 'memory':
      // `desc` is `(memory $name? limits... shared?)`.
      final limitsStart =
          desc.length > 1 && desc[1].asAtom()?.startsWith(r'$') == true ? 2 : 1;
      final (limits, shared, is64) =
          _parseMemoryLimits(desc.sublist(limitsStart));
      typeInfo = ImportMemory(MemoryType(limits, shared: shared, is64: is64));
      break;
    case 'global':
      // `desc` is `(global $name? <type>)`.
      final SExpr? typeField =
          desc.length > 1 && desc[1].asAtom()?.startsWith(r'$') == true
              ? (desc.length > 2 ? desc[2] : null)
              : (desc.length > 1 ? desc[1] : null);
      if (typeField == null) throw const UnexpectedEof();
      typeInfo = ImportGlobal(_parseGlobalType(typeField, typeNames, module));
      break;
    case 'tag':
      typeInfo = const ImportTag(0); // fixed in pass 2
      break;
    default:
      throw UnexpectedToken(desc.isEmpty ? items[0].pos : desc.first.pos, kind,
          'func/table/memory/global/tag');
  }
  final ExternalKind kindEnum;
  switch (kind) {
    case 'func':
      kindEnum = ExternalKind.function;
      break;
    case 'table':
      kindEnum = ExternalKind.table;
      break;
    case 'memory':
      kindEnum = ExternalKind.memory;
      break;
    case 'tag':
      kindEnum = ExternalKind.tag;
      break;
    default:
      kindEnum = ExternalKind.global;
  }
  return ImportEntry(
      moduleName: moduleName, name: name, kind: kindEnum, typeInfo: typeInfo);
}

/// Structural (not numeric) check: does this atom look like a limit
/// literal, decimal or hex, `_`-separated? Only decides where the
/// leading run of limit numbers ends; values come from parseU32/U64.
bool _looksLikeUintLiteral(String s) {
  if (s.startsWith('+')) s = s.substring(1);
  bool isHex(int unit) =>
      (unit >= 0x30 && unit <= 0x39) ||
      (unit >= 0x41 && unit <= 0x46) ||
      (unit >= 0x61 && unit <= 0x66) ||
      unit == 0x5f;
  bool isDigit(int unit) => (unit >= 0x30 && unit <= 0x39) || unit == 0x5f;
  final rest;
  final check;
  if (s.startsWith('0x') || s.startsWith('0X')) {
    rest = s.substring(2);
    check = isHex;
  } else {
    rest = s;
    check = isDigit;
  }
  if (rest.isEmpty) return false;
  for (var i = 0; i < rest.length; i++) {
    if (!check(rest.codeUnitAt(i))) return false;
  }
  return true;
}

Limits _parseLimits(List<SExpr> fields) {
  final digitAtoms = <SExpr>[];
  for (final e in fields) {
    final a = e.asAtom();
    if (a == null || !_looksLikeUintLiteral(a)) break;
    digitAtoms.add(e);
  }
  final nums = <int>[];
  for (final e in digitAtoms) {
    final atom = e as SExprAtom;
    nums.add(parseU32(atom.value, atom.pos));
  }
  if (nums.length == 1) return Limits(min: nums[0]);
  if (nums.length == 2) return Limits(min: nums[0], max: nums[1]);
  throw UnexpectedToken(0, '', '1 or 2 limit numbers');
}

/// As [_parseLimits], but 64-bit (memory64/table64).
///
/// Platform divergence: values above `i64.max` (only reachable via
/// table64's own `u64::MAX` ceiling -- memory64 caps at 2^48) have no
/// Dart `int` spelling, so they SATURATE to `i64.max` rather than
/// wrapping or failing. The value stays astronomically huge, so every
/// downstream ceiling check reaches the same verdict it would for the
/// true value; only the exact stored bits differ.
Limits _parseLimits64(List<SExpr> fields) {
  final digitAtoms = <SExpr>[];
  for (final e in fields) {
    final a = e.asAtom();
    if (a == null || !_looksLikeUintLiteral(a)) break;
    digitAtoms.add(e);
  }
  final nums = <int>[];
  for (final e in digitAtoms) {
    final atom = e as SExprAtom;
    final v = parseU64(atom.value, atom.pos);
    nums.add(v > BigInt.from(0x7fffffffffffffff)
        ? 0x7fffffffffffffff
        : v.toInt());
  }
  if (nums.length == 1) return Limits(min: nums[0]);
  if (nums.length == 2) return Limits(min: nums[0], max: nums[1]);
  throw UnexpectedToken(0, '', '1 or 2 limit numbers');
}

/// A memory's limits, plus the trailing `shared` keyword and leading
/// `i64` keyword. Returns `(limits, shared, is64)`.
(Limits, bool, bool) _parseMemoryLimits(List<SExpr> fields) {
  final is64 = fields.isNotEmpty && fields.first.asAtom() == 'i64';
  // NOTE: if/else (not ternaries) so VM coverage attributes hits here.
  final List<SExpr> rest;
  final Limits limits;
  if (is64) {
    rest = fields.sublist(1);
    limits = _parseLimits64(rest);
  } else {
    rest = fields;
    limits = _parseLimits(rest);
  }
  final shared = rest.any((e) => e.asAtom() == 'shared');
  return (limits, shared, is64);
}

GlobalType _parseGlobalType(
    SExpr expr, Map<String, int> typeNames, WasmModule module) {
  if (expr.isKeywordList('mut')) {
    final items = expr.asList()!;
    return GlobalType(
        valueType: _parseValueType(expectGet(items, 1), typeNames, module),
        mutable: true);
  }
  return GlobalType(
      valueType: _parseValueType(expr, typeNames, module), mutable: false);
}

void _build(List<SExpr> fields, ModuleCtx ctx) {
  // A non-import definition's real index is "total imports of that
  // kind" plus "non-import definitions of that kind seen so far".
  var numImportFuncs = 0;
  var numImportTables = 0;
  var numImportMemories = 0;
  var numImportGlobals = 0;
  var numImportTags = 0;
  for (final i in ctx.module.imports) {
    switch (i.kind) {
      case ExternalKind.function:
        numImportFuncs += 1;
        break;
      case ExternalKind.table:
        numImportTables += 1;
        break;
      case ExternalKind.memory:
        numImportMemories += 1;
        break;
      case ExternalKind.global:
        numImportGlobals += 1;
        break;
      case ExternalKind.tag:
        numImportTags += 1;
        break;
    }
  }

  var importAllI = 0;
  var funcI = 0;
  var tableI = 0;
  var memoryI = 0;
  var globalI = 0;
  var tagI = 0;

  for (final f in fields) {
    final items = f.asList() ?? const <SExpr>[];
    final head = items.isEmpty ? '' : (items.first.asAtom() ?? '');
    switch (head) {
      case 'import':
        // Pass 1 already validated this form's shape (clean Err, not a
        // panic), so items[3] is a list with an atom head here.
        final desc = items[3].asList()!;
        if (desc[0].asAtom() == 'func') {
          final typeIdx = _resolveFuncSignatureRef(desc.sublist(1), ctx);
          final old = ctx.module.imports[importAllI];
          ctx.module.imports[importAllI] = ImportEntry(
              moduleName: old.moduleName,
              name: old.name,
              kind: old.kind,
              typeInfo: ImportFunction(typeIdx));
        } else if (desc[0].asAtom() == 'tag') {
          final typeIdx = _resolveFuncSignatureRef(desc.sublist(1), ctx);
          final old = ctx.module.imports[importAllI];
          ctx.module.imports[importAllI] = ImportEntry(
              moduleName: old.moduleName,
              name: old.name,
              kind: old.kind,
              typeInfo: ImportTag(typeIdx));
        }
        // table/memory/global shells are already correct from pass 1.
        importAllI += 1;
        break;
      case 'func':
        final nameSkip =
            items.length > 1 && items[1].asAtom()?.startsWith(r'$') == true
                ? 2
                : 1;
        _buildFunc(items.sublist(nameSkip), ctx, numImportFuncs + funcI, funcI);
        funcI += 1;
        break;
      case 'export':
        final nameExpr = expectGet(items, 1);
        if (nameExpr is! SExprStr) {
          throw UnexpectedToken(nameExpr.pos, '', 'an export name string');
        }
        String name;
        try {
          name = utf8.decode(nameExpr.bytes, allowMalformed: false);
        } on FormatException {
          throw InvalidUtf8(nameExpr.pos);
        }
        final refdExpr = expectGet(items, 2);
        final refd = refdExpr.asList();
        if (refd == null) {
          throw UnexpectedToken(refdExpr.pos, '',
              'an export target (func/table/memory/global \$x)');
        }
        final refdHead = expectGet(refd, 0);
        final ExternalKind kind;
        final Map<String, int> map;
        switch (refdHead.asAtom() ?? '') {
          case 'func':
            kind = ExternalKind.function;
            map = ctx.funcNames;
            break;
          case 'table':
            kind = ExternalKind.table;
            map = ctx.tableNames;
            break;
          case 'memory':
            kind = ExternalKind.memory;
            map = ctx.memoryNames;
            break;
          case 'global':
            kind = ExternalKind.global;
            map = ctx.globalNames;
            break;
          case 'tag':
            kind = ExternalKind.tag;
            map = ctx.tagNames;
            break;
          default:
            throw UnexpectedToken(refdHead.pos, refdHead.asAtom() ?? '',
                'func/table/memory/global/tag');
        }
        final index = _resolveIdx(map, expectGet(refd, 1), 'export target');
        ctx.module.exports
            .add(ExportEntry(name: name, kind: kind, index: index));
        break;
      case 'memory':
        final nameSkip =
            items.length > 1 && items[1].asAtom()?.startsWith(r'$') == true
                ? 2
                : 1;
        final rest = items.sublist(nameSkip);
        final spaceIdx = numImportMemories + memoryI;
        final limitsStart = _handleInlineExport(rest, 'memory', spaceIdx, ctx);
        _buildMemoryLimitsAndData(
            rest.sublist(limitsStart), spaceIdx, memoryI, ctx);
        memoryI += 1;
        break;
      case 'table':
        final nameSkip =
            items.length > 1 && items[1].asAtom()?.startsWith(r'$') == true
                ? 2
                : 1;
        final rest = items.sublist(nameSkip);
        final spaceIdx = numImportTables + tableI;
        final limitsStart = _handleInlineExport(rest, 'table', spaceIdx, ctx);
        _buildTableLimitsAndElements(
            rest.sublist(limitsStart), spaceIdx, tableI, ctx);
        tableI += 1;
        break;
      case 'global':
        final nameSkip =
            items.length > 1 && items[1].asAtom()?.startsWith(r'$') == true
                ? 2
                : 1;
        final rest = items.sublist(nameSkip);
        final spaceIdx = numImportGlobals + globalI;
        final typeStart = _handleInlineExport(rest, 'global', spaceIdx, ctx);
        final gt = _parseGlobalType(
            expectGet(rest, typeStart), ctx.typeNames, ctx.module);
        final initInstrs = typeStart + 1 <= rest.length
            ? rest.sublist(typeStart + 1)
            : const <SExpr>[];
        final code = <int>[];
        _encodeInstrList(initInstrs, InstrCtx.empty(ctx), code);
        code.add(0x0b);
        ctx.module.globals[globalI] =
            GlobalEntry(globalType: gt, initExpr: Uint8List.fromList(code));
        globalI += 1;
        break;
      case 'tag':
        final nameSkip =
            items.length > 1 && items[1].asAtom()?.startsWith(r'$') == true
                ? 2
                : 1;
        final spaceIdx = numImportTags + tagI;
        _buildTag(items.sublist(nameSkip), ctx, spaceIdx, tagI);
        tagI += 1;
        break;
      case 'elem':
        _buildElem(items.sublist(1), ctx);
        break;
      case 'data':
        _buildData(items.sublist(1), ctx);
        break;
      case 'start':
        final idx = _resolveIdx(ctx.funcNames, expectGet(items, 1), 'func');
        ctx.module.start = idx;
        break;
      case 'type':
      case 'rec':
        // Fully handled by pass 1 — nothing left to do here.
        break;
      default:
        throw UnexpectedToken(f.pos, head,
            'a recognized module field (type/import/func/table/memory/global/tag/export/elem/data/start) -- unrecognized top-level module constructs (e.g. recursive type groups \'(rec ...)\') must be rejected, never silently ignored');
    }
  }
}

/// `(memory/table/global $name? (export "e")* <payload>)` share this
/// "zero or more inline export shorthands, then the real payload"
/// shape. Registers each inline export against [idx] and returns the
/// position where the real payload starts.
int _handleInlineExport(
    List<SExpr> rest, String kindName, int idx, ModuleCtx ctx) {
  final ExternalKind kind;
  switch (kindName) {
    case 'func':
      kind = ExternalKind.function;
      break;
    case 'table':
      kind = ExternalKind.table;
      break;
    case 'memory':
      kind = ExternalKind.memory;
      break;
    case 'tag':
      kind = ExternalKind.tag;
      break;
    default:
      kind = ExternalKind.global;
  }
  var i = 0;
  while (i < rest.length && rest[i].isKeywordList('export')) {
    final items = rest[i].asList()!;
    final nameExpr = expectGet(items, 1);
    if (nameExpr is SExprStr) {
      String name;
      try {
        name = utf8.decode(nameExpr.bytes, allowMalformed: false);
      } on FormatException {
        throw InvalidUtf8(nameExpr.pos);
      }
      ctx.module.exports.add(ExportEntry(name: name, kind: kind, index: idx));
    }
    i += 1;
  }
  return i;
}

/// Resolve a `func`/tag description's signature (`(type $t)`, inline
/// `(param...) (result...)`, or a mix) to a type-section index,
/// deduping an inline-only signature. Only scans the LEADING run of
/// `param`/`result`/`type`/`local` fields after an optional `$name`.
int _resolveFuncSignatureRef(List<SExpr> descRest, ModuleCtx ctx) {
  final start =
      descRest.isNotEmpty && descRest.first.asAtom()?.startsWith(r'$') == true
          ? 1
          : 0;
  var sigEnd = start;
  while (sigEnd < descRest.length && _isLeadingField(descRest[sigEnd])) {
    sigEnd += 1;
  }
  final leading = descRest.sublist(start, sigEnd);
  for (final e in leading) {
    if (e.isKeywordList('type')) {
      final items = e.asList()!;
      return _resolveIdx(ctx.typeNames, expectGet(items, 1), 'type');
    }
  }
  final ty = _parseFuncSignature(leading, ctx.typeNames, ctx.module);
  return _dedupType(ctx.module, ty);
}

/// `(tag $name? (export "e")* (param ...)*(result ...)* | (type $t))`.
/// [tagSpaceIdx] is the combined imports+defined index; [tagRealIdx]
/// the position among module-defined tags only.
void _buildTag(
    List<SExpr> fields, ModuleCtx ctx, int tagSpaceIdx, int tagRealIdx) {
  final afterExport = _handleInlineExport(fields, 'tag', tagSpaceIdx, ctx);
  final rest = fields.sublist(afterExport);
  final typeIdx = _resolveFuncSignatureRef(rest, ctx);
  ctx.module.tags[tagRealIdx] = typeIdx;
}

/// Whether [f] belongs to a function's leading
/// `param`/`result`/`type`/`local` region.
bool _isLeadingField(SExpr f) =>
    f.isKeywordList('param') ||
    f.isKeywordList('result') ||
    f.isKeywordList('type') ||
    f.isKeywordList('local');

/// Count how many params one `(param ...)` list declares, and the name
/// if it's the single-named form.
(int, String?) _countLiteralParam(List<SExpr> items) {
  if (items.length == 3 && items[1].asAtom()?.startsWith(r'$') == true) {
    return (1, items[1].asAtom()!);
  }
  return (items.length - 1, null);
}

/// [funcIdx] is this function's func-space index (imports counted in);
/// [codeIdx] indexes the real-bodies-only `code` array.
void _buildFunc(List<SExpr> fields, ModuleCtx ctx, int funcIdx, int codeIdx) {
  // Inline export shorthand: `(func $f (export "e") ...)`.
  final afterExport = _handleInlineExport(fields, 'func', funcIdx, ctx);
  fields = fields.sublist(afterExport);

  final typeIdx = _resolveFuncSignatureRef(fields, ctx);
  ctx.module.functions[codeIdx] = typeIdx;

  // The first declared local's index is the REAL param count (the
  // resolved type's params), never a re-walk of literal `(param ...)`
  // forms (absent entirely for `(type $sig)`-only functions).
  // `null` for an out-of-range numeric `(type N)` — deliberately NOT
  // rejected here (bounds-checking is the validator's job).
  final resolvedType = typeIdx >= 0 && typeIdx < ctx.module.types.length
      ? ctx.module.types[typeIdx]
      : null;
  final paramCount = resolvedType?.params.length ?? 0;

  // Reject a func giving BOTH `(type $sig)` AND literal `(param ...)`
  // forms of disagreeing arity — but only when the type actually
  // resolves (an unresolvable reference is the validator's problem).
  var literalParamCount = 0;
  var sawLiteralParam = false;
  for (final f in fields) {
    if (!_isLeadingField(f)) break;
    if (f.isKeywordList('param')) {
      sawLiteralParam = true;
      literalParamCount += _countLiteralParam(f.asList()!).$1;
    }
  }
  if (resolvedType != null &&
      sawLiteralParam &&
      literalParamCount != paramCount) {
    throw TypeUseParamCountMismatch(
        fields.isEmpty ? 0 : fields.first.pos, literalParamCount, paramCount);
  }

  final localNames = <String, int>{};
  var paramPosition = 0;
  // Seeded at the FIRST `(local ...)` actually reached, from the max
  // of the literal and resolved counts, so a declared local can never
  // alias a position either count considers a parameter.
  int? nextLocal;
  final localsDecl = <ValueType>[];
  var instrStart = 0;
  for (var i = 0; i < fields.length; i++) {
    final f = fields[i];
    if (f.isKeywordList('param')) {
      final (count, name) = _countLiteralParam(f.asList()!);
      if (name != null) localNames[name] = paramPosition;
      paramPosition += count;
      instrStart = i + 1;
    } else if (f.isKeywordList('result') || f.isKeywordList('type')) {
      instrStart = i + 1;
    } else if (f.isKeywordList('local')) {
      var nl = nextLocal ??
          (paramPosition > paramCount ? paramPosition : paramCount);
      final items = f.asList()!;
      final localName = items.length == 3 ? items[1].asAtom() : null;
      if (localName != null && localName.startsWith(r'$')) {
        localNames[localName] = nl;
        localsDecl.add(_parseValueType(items[2], ctx.typeNames, ctx.module));
        nl += 1;
      } else {
        for (final t in items.sublist(1)) {
          localsDecl.add(_parseValueType(t, ctx.typeNames, ctx.module));
          nl += 1;
        }
      }
      nextLocal = nl;
      instrStart = i + 1;
    } else {
      assert(!_isLeadingField(f),
          'is_leading_field and this dispatch must stay in sync');
      break;
    }
  }

  final icx = InstrCtx.empty(ctx, locals: localNames);
  final code = <int>[];
  _encodeInstrList(fields.sublist(instrStart), icx, code);
  code.add(0x0b);
  ctx.module.code[codeIdx] =
      FunctionBody(locals: localsDecl, code: Uint8List.fromList(code));
}

/// A `table` declaration's payload: `limits reftype` or the
/// `reftype (elem ...)` shorthand (size implied by the element list).
/// [tableIdx] is the table-space index; [storageIdx] the real-tables
/// position.
void _buildTableLimitsAndElements(
    List<SExpr> rest, int tableIdx, int storageIdx, ModuleCtx ctx) {
  final is64 = rest.isNotEmpty && rest.first.asAtom() == 'i64';
  if (is64) rest = rest.sublist(1);
  _setTableIs64(ctx.module, storageIdx, is64);

  final startsWithLimitNumber = rest.isNotEmpty &&
      rest.first.asAtom() != null &&
      _looksLikeUintLiteral(rest.first.asAtom()!);
  if (startsWithLimitNumber) {
    var digitCount = 0;
    while (digitCount < rest.length &&
        rest[digitCount].asAtom() != null &&
        _looksLikeUintLiteral(rest[digitCount].asAtom()!)) {
      digitCount += 1;
    }
    _setTableLimits(
        ctx.module,
        storageIdx,
        is64
            ? _parseLimits64(rest.sublist(0, digitCount))
            : _parseLimits(rest.sublist(0, digitCount)));
    final reftype = expectGet(rest, digitCount);
    ValueType vt;
    try {
      vt = _parseValueType(reftype, ctx.typeNames, ctx.module);
    } on WastParseError {
      throw UnexpectedToken(
          reftype.pos, reftype.asAtom() ?? 'list', 'a reference type');
    }
    if (vt == ValueType.funcref) {
      return; // already the default placeholder
    }
    if (vt == ValueType.externref) {
      _setTableElementType(ctx.module, storageIdx, externRef);
      return;
    }
    // Any richer reference type: funcref-family keeps FUNCREF,
    // everything else gets EXTERNREF (off the funcref fast path),
    // with the real type in table_concrete_element_types.
    final isFuncFamily =
        vt is ValueTypeConcreteFuncRef || vt is ValueTypeNonNullConcreteFuncRef;
    _setTableElementType(
        ctx.module, storageIdx, isFuncFamily ? funcRef : externRef);
    ctx.module.tableConcreteElementTypes[storageIdx] = vt;
    // A trailing inline initializer after a richer reftype is the
    // unsupported `limits reftype init_expr` form — reject loudly
    // rather than silently discarding it.
    if (rest.length > digitCount + 1) {
      throw UnexpectedToken(
          expectGet(rest, digitCount + 1).pos,
          'an inline table initializer expression',
          'nothing (the function-references proposal\'s `limits reftype init_expr` table form is not yet supported for a non-funcref/externref reftype)');
    }
    return;
  }

  // `[reftype, (elem e*)]`.
  final reftype = expectGet(rest, 0);
  ValueType vt;
  try {
    vt = _parseValueType(reftype, ctx.typeNames, ctx.module);
  } on WastParseError {
    throw UnexpectedToken(
        reftype.pos, reftype.asAtom() ?? 'list', 'a reference type');
  }
  if (vt == ValueType.externref) {
    _setTableElementType(ctx.module, storageIdx, externRef);
  } else if (vt != ValueType.funcref) {
    final isFuncFamily =
        vt is ValueTypeConcreteFuncRef || vt is ValueTypeNonNullConcreteFuncRef;
    _setTableElementType(
        ctx.module, storageIdx, isFuncFamily ? funcRef : externRef);
    ctx.module.tableConcreteElementTypes[storageIdx] = vt;
  }
  final elemItems = expectGet(rest, 1).asList();
  if (elemItems == null) throw const UnexpectedEof();
  if (expectGet(elemItems, 0).asAtom() != 'elem') {
    throw UnexpectedToken(elemItems[0].pos, 'list', 'an (elem ...) form');
  }
  final functionIndices = <int?>[];
  for (final f in elemItems.sublist(1)) {
    functionIndices.add(_resolveIdx(ctx.funcNames, f, 'func'));
  }
  final count = functionIndices.length;
  final itemExprs = <Uint8List>[
    for (final entry in functionIndices) _encodeRefFuncItemExpr(entry),
  ];
  _setTableLimits(ctx.module, storageIdx, Limits(min: count, max: count));
  ctx.module.elements.add(ElementSegment(
      tableIndex: tableIdx,
      offsetExpr: is64
          ? Uint8List.fromList([0x42, 0x00, 0x0b])
          : Uint8List.fromList([0x41, 0x00, 0x0b]),
      functionIndices: functionIndices,
      isPassive: false,
      isDeclarative: false,
      itemExprs: itemExprs,
      declaredType: ValueType.funcref));
}

void _setTableIs64(WasmModule module, int idx, bool is64) {
  final old = module.tables[idx];
  module.tables[idx] =
      TableType(elementType: old.elementType, limits: old.limits, is64: is64);
}

void _setTableLimits(WasmModule module, int idx, Limits limits) {
  final old = module.tables[idx];
  module.tables[idx] =
      TableType(elementType: old.elementType, limits: limits, is64: old.is64);
}

void _setTableElementType(WasmModule module, int idx, int elementType) {
  final old = module.tables[idx];
  module.tables[idx] =
      TableType(elementType: elementType, limits: old.limits, is64: old.is64);
}

/// Re-encode one funcidx-list entry as its own raw constant-expression
/// bytes (`ref.func`/`ref.null func`), keeping `item_exprs` populated
/// exactly like the text parser's exprs-list path does.
Uint8List _encodeRefFuncItemExpr(int? entry) {
  // Unreachable via current callers (funcidx lists always resolve);
  // kept for the nullable signature the reference shares.
  // coverage:ignore-start
  if (entry == null) {
    return Uint8List.fromList([0xd0, 0x70, 0x0b]); // ref.null func; end
  }
  // coverage:ignore-end
  return Uint8List.fromList([0xd2, ...encodeUnsigned(entry), 0x0b]);
}

/// `(memory ...)` after any name/inline-export: `limits shared?` or the
/// `(data ...)` inline-data abbreviation (size implied, active segment
/// at offset 0).
void _buildMemoryLimitsAndData(
    List<SExpr> rest, int memoryIdx, int storageIdx, ModuleCtx ctx) {
  final is64 = rest.isNotEmpty && rest.first.asAtom() == 'i64';
  if (is64) rest = rest.sublist(1);
  final startsWithLimitNumber = rest.isNotEmpty &&
      rest.first.asAtom() != null &&
      _looksLikeUintLiteral(rest.first.asAtom()!);
  if (startsWithLimitNumber) {
    final limits = is64 ? _parseLimits64(rest) : _parseLimits(rest);
    final shared = rest.any((e) => e.asAtom() == 'shared');
    final old = ctx.module.memories[storageIdx];
    ctx.module.memories[storageIdx] =
        MemoryType(limits, shared: old.shared || shared, is64: is64);
    return;
  }

  // `(data <string>*)` — the inline-data abbreviation.
  final dataForm = expectGet(rest, 0);
  final dataItems = dataForm.asList();
  if (dataItems == null) throw const UnexpectedEof();
  if (expectGet(dataItems, 0).asAtom() != 'data') {
    throw UnexpectedToken(dataItems[0].pos, 'list', 'a (data ...) form');
  }
  final data = <int>[];
  for (final f in dataItems.sublist(1)) {
    if (f is SExprStr) data.addAll(f.bytes);
  }
  const pageSize = 65536;
  final pageCount = (data.length + pageSize - 1) ~/ pageSize;
  final old = ctx.module.memories[storageIdx];
  ctx.module.memories[storageIdx] = MemoryType(
      Limits(min: pageCount, max: pageCount),
      shared: old.shared,
      is64: is64);
  ctx.module.data.add(DataSegment(
      memoryIndex: memoryIdx,
      offsetExpr: is64
          ? Uint8List.fromList([0x42, 0x00, 0x0b])
          : Uint8List.fromList([0x41, 0x00, 0x0b]),
      data: Uint8List.fromList(data),
      isPassive: false));
}

void _buildElem(List<SExpr> fields, ModuleCtx ctx) {
  var i = 0;
  // Optional leading `$id` (already registered in pass 1): skip only.
  if (fields.isNotEmpty && fields.first.asAtom()?.startsWith(r'$') == true) {
    i += 1;
  }
  // Declarative segment: names no table, never a table.init target.
  final isDeclarative = i < fields.length && fields[i].asAtom() == 'declare';
  if (isDeclarative) i += 1;
  final hasTableClause =
      !isDeclarative && i < fields.length && fields[i].isKeywordList('table');
  var tableIndex = 0;
  if (hasTableClause) {
    final tableForm = fields[i].asList()!;
    tableIndex = _resolveIdx(ctx.tableNames, expectGet(tableForm, 1), 'table');
    i += 1;
  }
  // Passive when declarative, or when (with no table clause) the next
  // field is the `func` keyword or a reftype tag rather than an offset.
  final next = i < fields.length ? fields[i] : null;
  final isPassive = isDeclarative ||
      (!hasTableClause &&
          (next?.asAtom() == 'func' || _elemReftypeTag(next, ctx) != null));
  final Uint8List offsetExpr;
  if (isPassive) {
    offsetExpr = Uint8List(0);
  } else {
    final offsetExprForm = expectGet(fields, i);
    final code = <int>[];
    if (offsetExprForm.isKeywordList('offset')) {
      final items = offsetExprForm.asList()!;
      _encodeInstrList(items.sublist(1), InstrCtx.empty(ctx), code);
    } else {
      // Shorthand: a single folded instruction, no wrapper.
      _encodeInstrList([offsetExprForm], InstrCtx.empty(ctx), code);
    }
    code.add(0x0b);
    offsetExpr = Uint8List.fromList(code);
    i += 1;
  }
  // A leading reftype tag means exprs-list entries; otherwise an
  // optional bare `func` keyword is skipped and entries are funcidx.
  final bool useExprs;
  final ValueType declaredType;
  final tag = _elemReftypeTag(i < fields.length ? fields[i] : null, ctx);
  if (tag != null) {
    i += 1;
    useExprs = true;
    declaredType = tag;
  } else {
    if (i < fields.length &&
        fields[i] is SExprAtom &&
        (fields[i] as SExprAtom).value == 'func') {
      i += 1;
    }
    useExprs = false;
    declaredType = ValueType.funcref;
  }
  final functionIndices = <int?>[];
  final itemExprs = <Uint8List>[];
  for (final f in (i <= fields.length ? fields.sublist(i) : const <SExpr>[])) {
    if (useExprs) {
      final (funcIdx, bytes) = _resolveElemExprEntry(f, ctx);
      functionIndices.add(funcIdx);
      itemExprs.add(bytes);
    } else {
      final idx = _resolveIdx(ctx.funcNames, f, 'func');
      functionIndices.add(idx);
      itemExprs.add(_encodeRefFuncItemExpr(idx));
    }
  }
  ctx.module.elements.add(ElementSegment(
      tableIndex: tableIndex,
      offsetExpr: offsetExpr,
      functionIndices: functionIndices,
      isPassive: isPassive,
      isDeclarative: isDeclarative,
      itemExprs: itemExprs,
      declaredType: declaredType));
}

/// Try to parse [expr] as a reference-type reftype tag, returning
/// `null` (not an error) for anything that isn't a successfully-parsed
/// NON-NUMERIC value type.
ValueType? _elemReftypeTag(SExpr? expr, ModuleCtx ctx) {
  if (expr == null) return null;
  ValueType vt;
  try {
    vt = _parseValueType(expr, ctx.typeNames, ctx.module);
  } on WastParseError {
    return null;
  }
  if (vt == ValueType.i32 ||
      vt == ValueType.i64 ||
      vt == ValueType.f32 ||
      vt == ValueType.f64 ||
      vt == ValueType.v128) {
    return null;
  }
  return vt;
}

/// Resolve one exprs-list element entry into
/// `(fastPathFuncIdx, rawConstantExprBytes)`: `(item instr*)` or a bare
/// folded instruction, encoded via the ordinary machinery.
(int?, Uint8List) _resolveElemExprEntry(SExpr expr, ModuleCtx ctx) {
  final List<SExpr> instrs;
  final items = expr.asList();
  if (items == null) {
    throw UnexpectedToken(expr.pos, 'atom', 'an element-segment item');
  }
  if (items.isNotEmpty && items.first.asAtom() == 'item') {
    instrs = items.sublist(1);
  } else {
    instrs = [expr];
  }
  // Fast-path funcidx: only a single top-level `(ref.func ...)` /
  // `(ref.null ...)` qualifies; anything else is still fully encoded
  // below but reports None.
  int? funcIdx;
  if (instrs.length == 1) {
    final list = instrs.single.asList();
    final head =
        list == null ? null : (list.isEmpty ? null : list.first.asAtom());
    if (head == 'ref.func') {
      funcIdx = _resolveIdx(ctx.funcNames, expectGet(list!, 1), 'func');
    } else if (head == 'ref.null') {
      // Heap type validated for shape but unused downstream.
      _parseRefNullHeapType(expectGet(list!, 1), ctx.typeNames);
      funcIdx = null;
    }
  }
  final bytes = <int>[];
  _encodeInstrList(instrs, InstrCtx.empty(ctx), bytes);
  bytes.add(0x0b);
  return (funcIdx, Uint8List.fromList(bytes));
}

void _buildData(List<SExpr> fields, ModuleCtx ctx) {
  var i = 0;
  // Optional leading `$id` (already registered in pass 1): skip only.
  if (fields.isNotEmpty && fields.first.asAtom()?.startsWith(r'$') == true) {
    i += 1;
  }
  final hasMemoryClause =
      i < fields.length && fields[i].isKeywordList('memory');
  var memoryIndex = 0;
  if (hasMemoryClause) {
    final memoryForm = fields[i].asList()!;
    memoryIndex =
        _resolveIdx(ctx.memoryNames, expectGet(memoryForm, 1), 'memory');
    i += 1;
  }
  // Passive when there is no memory clause and the next field is the
  // data payload itself (a string, or nothing) rather than an offset.
  final next = i < fields.length ? fields[i] : null;
  final isPassive = !hasMemoryClause && (next == null || next is SExprStr);
  final Uint8List offsetExpr;
  if (isPassive) {
    offsetExpr = Uint8List(0);
  } else {
    final offsetExprForm = expectGet(fields, i);
    final code = <int>[];
    if (offsetExprForm.isKeywordList('offset')) {
      final items = offsetExprForm.asList()!;
      _encodeInstrList(items.sublist(1), InstrCtx.empty(ctx), code);
    } else {
      _encodeInstrList([offsetExprForm], InstrCtx.empty(ctx), code);
    }
    code.add(0x0b);
    offsetExpr = Uint8List.fromList(code);
    i += 1;
  }
  final data = <int>[];
  for (final f in (i <= fields.length ? fields.sublist(i) : const <SExpr>[])) {
    if (f is SExprStr) data.addAll(f.bytes);
  }
  ctx.module.data.add(DataSegment(
      memoryIndex: memoryIndex,
      offsetExpr: offsetExpr,
      data: Uint8List.fromList(data),
      isPassive: isPassive));
}

// ─────────────────────────────────────────────────────────────────────────
// Instruction encoding — folded or flat, identical code path.
// ─────────────────────────────────────────────────────────────────────────

/// Nesting depth ceiling for [_encodeOne]'s own recursion (mirrors the
/// reference's empirically-calibrated `MAX_INSTR_NESTING_DEPTH = 60`).
const _maxInstrNestingDepth = 60;

class InstrCtx {
  InstrCtx.empty(this.module, {Map<String, int>? locals})
      : locals = locals ?? <String, int>{},
        labels = [],
        depth = 0;

  final ModuleCtx module;
  final Map<String, int> locals;

  /// Active label scope, innermost last. A named `block $l` pushes the
  /// name; unnamed pushes `null`.
  final List<String?> labels;

  /// Instruction-encoding recursion depth, counted once per [_encodeOne]
  /// call (every single instruction, not just structured ones).
  int depth;

  void enterBlock(int pos) {
    if (depth >= _maxInstrNestingDepth) {
      throw TooDeeplyNested(pos);
    }
    depth += 1;
  }

  void exitBlock() {
    depth -= 1;
  }

  int resolveLabel(SExpr expr) {
    if (expr is SExprAtom) {
      if (expr.value.startsWith(r'$')) {
        for (var i = labels.length - 1; i >= 0; i--) {
          if (labels[i] == expr.value) return labels.length - 1 - i;
        }
        throw UnknownIdentifier(expr.pos, expr.value, 'label');
      }
      return _parseU32Index(expr.value, expr.pos, 'a label');
    }
    throw UnexpectedToken(expr.pos, 'list', 'a label');
  }

  int resolveLocal(SExpr expr) => _resolveIdx(locals, expr, 'local');
}

/// Parse a bare index literal exactly like Rust's `u32::from_str`:
/// ASCII digits only (no sign, no underscores), range-checked.
int _parseU32Index(String s, int pos, [String expected = 'an index']) {
  if (s.isEmpty) {
    throw UnexpectedToken(pos, s, expected);
  }
  var value = 0;
  for (var i = 0; i < s.length; i++) {
    final unit = s.codeUnitAt(i);
    if (unit < 0x30 || unit > 0x39) {
      throw UnexpectedToken(pos, s, expected);
    }
    value = value * 10 + (unit - 0x30);
    if (value > 0xffffffff) {
      throw UnexpectedToken(pos, s, expected);
    }
  }
  return value;
}

int _trailingZeros(int n) {
  if (n == 0) return 32;
  var c = 0;
  while ((n & 1) == 0) {
    n >>= 1;
    c += 1;
  }
  return c;
}

bool _isPowerOfTwo(int n) => n != 0 && (n & (n - 1)) == 0;

/// The `0xFC` sub-opcode for a trunc_sat instruction, or `null`.
int? _truncSatSubOpcode(String name) {
  switch (name) {
    case 'i32.trunc_sat_f32_s':
      return 0x00;
    case 'i32.trunc_sat_f32_u':
      return 0x01;
    case 'i32.trunc_sat_f64_s':
      return 0x02;
    case 'i32.trunc_sat_f64_u':
      return 0x03;
    case 'i64.trunc_sat_f32_s':
      return 0x04;
    case 'i64.trunc_sat_f32_u':
      return 0x05;
    case 'i64.trunc_sat_f64_s':
      return 0x06;
    case 'i64.trunc_sat_f64_u':
      return 0x07;
    default:
      return null;
  }
}

/// `table.grow $t? (init)(delta)` — folded form.
void _encodeTableGrowFlat(List<SExpr> args, InstrCtx icx, List<int> out) {
  final int tableIdx;
  final List<SExpr> operands;
  if (args.isNotEmpty && args.first is SExprAtom) {
    tableIdx = _resolveIdx(icx.module.tableNames, args.first, 'table');
    operands = args.sublist(1);
  } else {
    tableIdx = 0;
    operands = args;
  }
  _encodeInstrList(operands, icx, out);
  out.add(0xfc);
  out.add(0x0f);
  out.addAll(encodeUnsigned(tableIdx));
}

/// `table.size $t?` — folded form.
void _encodeTableSizeFlat(List<SExpr> args, InstrCtx icx, List<int> out) {
  final tableIdx = args.isNotEmpty && args.first is SExprAtom
      ? _resolveIdx(icx.module.tableNames, args.first, 'table')
      : 0;
  out.add(0xfc);
  out.add(0x10);
  out.addAll(encodeUnsigned(tableIdx));
}

/// `table.fill $t? (dest)(value)(len)` — folded form.
void _encodeTableFillFlat(List<SExpr> args, InstrCtx icx, List<int> out) {
  final int tableIdx;
  final List<SExpr> operands;
  if (args.isNotEmpty && args.first is SExprAtom) {
    tableIdx = _resolveIdx(icx.module.tableNames, args.first, 'table');
    operands = args.sublist(1);
  } else {
    tableIdx = 0;
    operands = args;
  }
  _encodeInstrList(operands, icx, out);
  out.add(0xfc);
  out.add(0x11);
  out.addAll(encodeUnsigned(tableIdx));
}

/// `table.init $t $e (dest)(src)(len)` — folded form. The leading table
/// index is optional (defaults to 0); the elem index never is. Binary
/// order is elemidx FIRST, tableidx second.
void _encodeTableInitFlat(List<SExpr> args, InstrCtx icx, List<int> out) {
  final twoLeadingAtoms = args.isNotEmpty &&
      args.first is SExprAtom &&
      args.length > 1 &&
      args[1] is SExprAtom;
  final int tableIdx;
  final int elemIdx;
  final List<SExpr> operands;
  if (twoLeadingAtoms) {
    tableIdx = _resolveIdx(icx.module.tableNames, expectGet(args, 0), 'table');
    elemIdx = _resolveIdx(icx.module.elemNames, expectGet(args, 1), 'elem');
    operands = args.sublist(2);
  } else {
    elemIdx = _resolveIdx(icx.module.elemNames, expectGet(args, 0), 'elem');
    tableIdx = 0;
    operands = args.sublist(1);
  }
  _encodeInstrList(operands, icx, out);
  out.add(0xfc);
  out.add(0x0c);
  out.addAll(encodeUnsigned(elemIdx));
  out.addAll(encodeUnsigned(tableIdx));
}

/// `table.copy $dst $src (dest)(src)(len)` — folded form. Both indices
/// present or both absent (both default to 0).
void _encodeTableCopyFlat(List<SExpr> args, InstrCtx icx, List<int> out) {
  final int dstTableIdx;
  final int srcTableIdx;
  final List<SExpr> operands;
  if (args.isNotEmpty && args.first is SExprAtom) {
    dstTableIdx = _resolveIdx(icx.module.tableNames, args.first, 'table');
    srcTableIdx =
        _resolveIdx(icx.module.tableNames, expectGet(args, 1), 'table');
    operands = args.sublist(2);
  } else {
    dstTableIdx = 0;
    srcTableIdx = 0;
    operands = args;
  }
  _encodeInstrList(operands, icx, out);
  out.add(0xfc);
  out.add(0x0e);
  out.addAll(encodeUnsigned(dstTableIdx));
  out.addAll(encodeUnsigned(srcTableIdx));
}

/// `elem.drop $e` — folded form. No stack operands at all.
void _encodeElemDropFlat(List<SExpr> args, InstrCtx icx, List<int> out) {
  final elemIdx = _resolveIdx(icx.module.elemNames, expectGet(args, 0), 'elem');
  out.add(0xfc);
  out.add(0x0d);
  out.addAll(encodeUnsigned(elemIdx));
}

/// GC struct/array instructions (folded form only). Returns `true` if
/// [name] was one of them (bytes already pushed); `false` to let the
/// caller's dispatch continue.
///
/// Sub-opcode numbering intentionally mirrors the reference's own
/// repo-internal table (NOT byte-identical to the GC spec: `struct.set`
/// keeps pre-existing `0x04`, `struct.get_u` takes `0x05`).
bool _encodeGcStructArrayInstr(
    String name, List<SExpr> args, InstrCtx icx, List<int> out) {
  if (name == 'struct.new' || name == 'struct.new_default') {
    _encodeStructNew(name, args, icx, out);
    return true;
  }
  if (name == 'struct.get' ||
      name == 'struct.get_s' ||
      name == 'struct.get_u' ||
      name == 'struct.set') {
    _encodeStructGetSet(name, args, icx, out);
    return true;
  }
  if (name == 'array.new' || name == 'array.new_default') {
    _encodeArrayNew(name, args, icx, out);
    return true;
  }
  if (name == 'array.new_fixed') {
    _encodeArrayNewFixed(args, icx, out);
    return true;
  }
  if (name == 'array.get' ||
      name == 'array.get_s' ||
      name == 'array.get_u' ||
      name == 'array.set') {
    _encodeArrayGetSet(name, args, icx, out);
    return true;
  }
  if (name == 'array.len') {
    _encodeArrayLen(args, icx, out);
    return true;
  }
  if (name == 'array.fill') {
    _encodeArrayFill(args, icx, out);
    return true;
  }
  if (name == 'array.copy') {
    _encodeArrayCopy(args, icx, out);
    return true;
  }
  if (name == 'array.new_data' ||
      name == 'array.init_data' ||
      name == 'array.new_elem' ||
      name == 'array.init_elem') {
    _encodeArraySegmentSourced(name, args, icx, out);
    return true;
  }
  return false;
}

/// `struct.new $t` / `struct.new_default $t`.
void _encodeStructNew(
    String name, List<SExpr> args, InstrCtx icx, List<int> out) {
  if (args.isEmpty) throw const UnexpectedEof();
  final typeIdx = _resolveIdx(icx.module.typeNames, args.first, 'type');
  _encodeInstrList(args.sublist(1), icx, out);
  out.add(0xfb);
  out.add(name == 'struct.new' ? 0x00 : 0x01);
  out.addAll(encodeUnsigned(typeIdx));
}

/// `struct.get` / `struct.get_s` / `struct.get_u` / `struct.set`.
void _encodeStructGetSet(
    String name, List<SExpr> args, InstrCtx icx, List<int> out) {
  if (args.isEmpty) throw const UnexpectedEof();
  final typeIdx = _resolveIdx(icx.module.typeNames, args.first, 'type');
  final fieldExpr = args.length > 1 ? args[1] : null;
  if (fieldExpr == null) throw const UnexpectedEof();
  final int fieldIdx;
  if (fieldExpr is SExprAtom && fieldExpr.value.startsWith(r'$')) {
    final found = icx.module.structFieldNames[typeIdx]?[fieldExpr.value];
    if (found == null) {
      throw UnknownIdentifier(fieldExpr.pos, fieldExpr.value, 'field');
    }
    fieldIdx = found;
  } else if (fieldExpr is SExprAtom) {
    fieldIdx = _parseU32Index(fieldExpr.value, fieldExpr.pos, 'a field index');
  } else {
    throw UnexpectedToken(
        fieldExpr.pos, 'list', 'a field index or \$identifier');
  }
  _encodeInstrList(args.sublist(2), icx, out);
  out.add(0xfb);
  switch (name) {
    case 'struct.get':
      out.add(0x02);
      break;
    case 'struct.get_s':
      out.add(0x03);
      break;
    case 'struct.get_u':
      out.add(0x05);
      break;
    default: // struct.set
      out.add(0x04);
      break;
  }
  out.addAll(encodeUnsigned(typeIdx));
  out.addAll(encodeUnsigned(fieldIdx));
}

/// `array.new $t` / `array.new_default $t`.
void _encodeArrayNew(
    String name, List<SExpr> args, InstrCtx icx, List<int> out) {
  if (args.isEmpty) throw const UnexpectedEof();
  final typeIdx = _resolveIdx(icx.module.typeNames, args.first, 'type');
  _encodeInstrList(args.sublist(1), icx, out);
  out.add(0xfb);
  out.add(name == 'array.new' ? 0x06 : 0x07);
  out.addAll(encodeUnsigned(typeIdx));
}

/// `array.new_fixed $t N <elem>...` (`N` a literal element count; the
/// arity check against the operand count is the validator's job).
void _encodeArrayNewFixed(List<SExpr> args, InstrCtx icx, List<int> out) {
  if (args.isEmpty) throw const UnexpectedEof();
  final typeIdx = _resolveIdx(icx.module.typeNames, args.first, 'type');
  final countExpr = args.length > 1 ? args[1] : null;
  if (countExpr == null) throw const UnexpectedEof();
  int? count;
  final atom = countExpr.asAtom();
  if (atom != null) {
    try {
      count = _parseU32Index(atom, countExpr.pos);
    } on WastParseError {
      count = null;
    }
  }
  if (count == null) {
    throw UnexpectedToken(countExpr.pos, '', 'a literal element count');
  }
  _encodeInstrList(args.sublist(2), icx, out);
  out.add(0xfb);
  out.add(0x08);
  out.addAll(encodeUnsigned(typeIdx));
  out.addAll(encodeUnsigned(count));
}

/// `array.get` / `array.get_s` / `array.get_u` / `array.set`.
void _encodeArrayGetSet(
    String name, List<SExpr> args, InstrCtx icx, List<int> out) {
  if (args.isEmpty) throw const UnexpectedEof();
  final typeIdx = _resolveIdx(icx.module.typeNames, args.first, 'type');
  _encodeInstrList(args.sublist(1), icx, out);
  out.add(0xfb);
  switch (name) {
    case 'array.get':
      out.add(0x0b);
      break;
    case 'array.get_s':
      out.add(0x0c);
      break;
    case 'array.get_u':
      out.add(0x0d);
      break;
    default: // array.set
      out.add(0x0e);
      break;
  }
  out.addAll(encodeUnsigned(typeIdx));
}

/// `array.len` — no type immediate at all.
void _encodeArrayLen(List<SExpr> args, InstrCtx icx, List<int> out) {
  _encodeInstrList(args, icx, out);
  out.add(0xfb);
  out.add(0x0f);
}

/// `array.fill $t <arrayref> <i32 offset> <t value> <i32 count>`.
void _encodeArrayFill(List<SExpr> args, InstrCtx icx, List<int> out) {
  if (args.isEmpty) throw const UnexpectedEof();
  final typeIdx = _resolveIdx(icx.module.typeNames, args.first, 'type');
  _encodeInstrList(args.sublist(1), icx, out);
  out.add(0xfb);
  out.add(0x10);
  out.addAll(encodeUnsigned(typeIdx));
}

/// `array.copy $dest $src <destref> <i32 d> <srcref> <i32 s> <i32 n>`
/// (dest index encoded before src index).
void _encodeArrayCopy(List<SExpr> args, InstrCtx icx, List<int> out) {
  if (args.isEmpty) throw const UnexpectedEof();
  final destIdx = _resolveIdx(icx.module.typeNames, args.first, 'type');
  if (args.length < 2) throw const UnexpectedEof();
  final srcIdx = _resolveIdx(icx.module.typeNames, args[1], 'type');
  _encodeInstrList(args.sublist(2), icx, out);
  out.add(0xfb);
  out.add(0x11);
  out.addAll(encodeUnsigned(destIdx));
  out.addAll(encodeUnsigned(srcIdx));
}

/// `array.new_data` / `array.init_data` / `array.new_elem` /
/// `array.init_elem`: type index + segment index, then operands.
void _encodeArraySegmentSourced(
    String name, List<SExpr> args, InstrCtx icx, List<int> out) {
  if (args.isEmpty) throw const UnexpectedEof();
  final typeIdx = _resolveIdx(icx.module.typeNames, args.first, 'type');
  if (args.length < 2) throw const UnexpectedEof();
  final segmentExpr = args[1];
  final isDataSourced = name == 'array.new_data' || name == 'array.init_data';
  final segmentIdx = isDataSourced
      ? _resolveIdx(icx.module.dataNames, segmentExpr, 'data')
      : _resolveIdx(icx.module.elemNames, segmentExpr, 'elem');
  _encodeInstrList(args.sublist(2), icx, out);
  out.add(0xfb);
  switch (name) {
    case 'array.new_data':
      out.add(0x09);
      break;
    case 'array.new_elem':
      out.add(0x0a);
      break;
    case 'array.init_elem':
      out.add(0x13);
      break;
    default: // array.init_data
      out.add(0x12);
      break;
  }
  out.addAll(encodeUnsigned(typeIdx));
  out.addAll(encodeUnsigned(segmentIdx));
}

/// Parse a `ref.test`/`ref.cast`/`br_on_cast`/`br_on_cast_fail`
/// reftype immediate into its binary heap-type-immediate bytes plus
/// whether the reftype itself is nullable.
(List<int>, bool) _parseGcReftypeImmediate(SExpr tyExpr, InstrCtx icx) {
  ValueType? localAbstract;
  final items = tyExpr.asList();
  if (items != null) {
    if (items.length == 2 && items[0].asAtom() == 'ref') {
      switch (items[1].asAtom()) {
        case 'any':
          localAbstract = ValueType.anyref;
          break;
        case 'eq':
          localAbstract = ValueType.eqref;
          break;
        case 'struct':
          localAbstract = ValueType.structRefAny;
          break;
        case 'func':
          localAbstract = ValueType.funcref;
          break;
        case 'extern':
          localAbstract = ValueType.externref;
          break;
      }
    } else if (items.length == 3 &&
        items[0].asAtom() == 'ref' &&
        items[1].asAtom() == 'null') {
      switch (items[2].asAtom()) {
        case 'any':
          localAbstract = ValueType.anyref;
          break;
        case 'none':
          localAbstract = ValueType.nullRef;
          break;
        case 'nofunc':
          localAbstract = ValueType.nullFuncref;
          break;
        case 'noextern':
          localAbstract = ValueType.nullExternref;
          break;
        case 'noexn':
          localAbstract = ValueType.nullExnref;
          break;
      }
    }
  }
  final parsedTy = localAbstract ??
      _parseValueType(tyExpr, icx.module.typeNames, icx.module.module);
  switch (parsedTy) {
    case ValueTypeNonNullConcreteFuncRef(index: final idx):
      return (encodeUnsigned(idx).toList(), false);
    case ValueTypeConcreteFuncRef(index: final idx):
      return (encodeUnsigned(idx).toList(), true);
    case ValueTypeNonNullStructRef(index: final idx):
    case ValueTypeNonNullArrayRef(index: final idx):
      return (encodeUnsigned(idx).toList(), false);
    case ValueTypeStructRef(index: final idx):
    case ValueTypeArrayRef(index: final idx):
      return (encodeUnsigned(idx).toList(), true);
    case ValueTypeI31ref():
      return ([0x6c], _heapTypeExprIsNullable(tyExpr));
    case ValueTypeEqref():
      return ([0x6d], _heapTypeExprIsNullable(tyExpr));
    case ValueTypeStructRefAny():
      return ([0x6b], _heapTypeExprIsNullable(tyExpr));
    case ValueTypeAnyref():
      return ([0x6e], _heapTypeExprIsNullable(tyExpr));
    case ValueTypeFuncref():
      return ([0x70], _heapTypeExprIsNullable(tyExpr));
    case ValueTypeExternref():
      return ([0x6f], _heapTypeExprIsNullable(tyExpr));
    case ValueTypeExnref():
      return ([0x69], _heapTypeExprIsNullable(tyExpr));
    case ValueTypeArrayRefAny():
      return ([0x6a], true);
    case ValueTypeNonNullArrayAny():
      return ([0x6a], false);
    case ValueTypeNullRef():
      return ([0x71], true);
    case ValueTypeNullFuncref():
      return ([0x73], true);
    case ValueTypeNullExternref():
      return ([0x72], true);
    case ValueTypeNullExnref():
      return ([0x74], true);
    default:
      throw UnexpectedToken(tyExpr.pos, 'unsupported heap type',
          'a concrete or abstract (ref [null] ht) heap type');
  }
}

bool _isTypeOrParamOrResult(SExpr e) =>
    e.isKeywordList('type') ||
    e.isKeywordList('param') ||
    e.isKeywordList('result');

/// Parse and encode a `block`/`loop`/`if` header's blocktype.
/// Returns the encoded bytes and how many leading elements were
/// consumed.
(List<int>, int) _encodeBlocktype(List<SExpr> items, InstrCtx icx) {
  var sigEnd = 0;
  while (sigEnd < items.length && _isTypeOrParamOrResult(items[sigEnd])) {
    sigEnd += 1;
  }
  final sigFields = items.sublist(0, sigEnd);
  if (sigFields.isEmpty) return ([0x40], 0);
  for (final a in sigFields) {
    if (a.isKeywordList('type')) {
      final typeIdx =
          _resolveIdx(icx.module.typeNames, expectGet(a.asList()!, 1), 'type');
      return (encodeSigned(typeIdx).toList(), sigEnd);
    }
  }
  final ty =
      _parseFuncSignature(sigFields, icx.module.typeNames, icx.module.module);
  if (ty.params.isEmpty && ty.results.length <= 1) {
    if (ty.results.isEmpty) return ([0x40], sigEnd);
    final byte = ty.results.first.byteTag;
    if (byte != null) return ([byte], sigEnd);
    // A single result with no single-byte shorthand falls through to
    // the real type-section index below.
  }
  final typeIdx = _dedupType(icx.module.module, ty);
  return (encodeSigned(typeIdx).toList(), sigEnd);
}

(String, int) _literalText(SExpr? expr, int pos) {
  if (expr is SExprAtom) return (expr.value, expr.pos);
  throw UnexpectedToken(pos, '', 'a numeric literal');
}

/// `v128.const <shape> <lane0> ... <laneN-1>`. Returns the 16 bytes and
/// how many elements were consumed (`1 + lane_count`).
(Uint8List, int) parseV128Const(List<SExpr> operands, int pos) {
  final (shape, shapePos) =
      _literalText(operands.isEmpty ? null : operands.first, pos);
  final int laneCount;
  switch (shape) {
    case 'i8x16':
      laneCount = 16;
      break;
    case 'i16x8':
      laneCount = 8;
      break;
    case 'i32x4':
      laneCount = 4;
      break;
    case 'i64x2':
      laneCount = 2;
      break;
    case 'f32x4':
      laneCount = 4;
      break;
    case 'f64x2':
      laneCount = 2;
      break;
    default:
      throw UnexpectedToken(shapePos, shape,
          'a v128 shape (i8x16/i16x8/i32x4/i64x2/f32x4/f64x2)');
  }
  final lanes = operands.length > 1 ? operands.sublist(1) : const <SExpr>[];
  if (lanes.length < laneCount) throw const UnexpectedEof();
  final bytes = Uint8List(16);
  var offset = 0;
  for (final laneExpr in lanes.sublist(0, laneCount)) {
    final (text, lpos) = _literalText(laneExpr, pos);
    final List<int> laneBytes;
    switch (shape) {
      case 'i8x16':
        laneBytes = [parseI8(text, lpos) & 0xff];
        break;
      case 'i16x8':
        final v = parseI16(text, lpos);
        laneBytes = [v & 0xff, (v >> 8) & 0xff];
        break;
      case 'i32x4':
        final v = parseI32(text, lpos).toUnsigned(32);
        laneBytes = [
          v & 0xff,
          (v >> 8) & 0xff,
          (v >> 16) & 0xff,
          (v >> 24) & 0xff
        ];
        break;
      case 'i64x2':
        final v = parseI64(text, lpos).toUnsigned(64);
        laneBytes = [
          for (var i = 0; i < 8; i++) (v >> (8 * i)) & 0xff,
        ];
        break;
      case 'f32x4':
        final bits = parseF32Bits(text, lpos);
        laneBytes = [
          bits & 0xff,
          (bits >> 8) & 0xff,
          (bits >> 16) & 0xff,
          (bits >> 24) & 0xff
        ];
        break;
      default: // f64x2
        final bits = parseF64Bits(text, lpos).toUnsigned(64);
        laneBytes = [
          for (var i = 0; i < 8; i++) (bits >> (8 * i)) & 0xff,
        ];
        break;
    }
    bytes.setRange(offset, offset + laneBytes.length, laneBytes);
    offset += laneBytes.length;
  }
  return (bytes, 1 + laneCount);
}

/// Split an optional leading memory-index token off a memarg-carrying
/// load/store's folded argument list. Returns
/// `(memidx, wasPresent, remainingArgs)`.
(int, bool, List<SExpr>) _resolveLeadingMemidxToken(
    List<SExpr> args, InstrCtx icx) {
  if (args.isNotEmpty &&
      args.first is SExprAtom &&
      !(args.first as SExprAtom).value.startsWith('offset=') &&
      !(args.first as SExprAtom).value.startsWith('align=')) {
    return (
      _resolveIdx(icx.module.memoryNames, args.first, 'memory'),
      true,
      args.sublist(1)
    );
  }
  return (0, false, args);
}

/// Parse `select`'s zero-or-more leading `(result t*)` clauses.
/// Returns `(clauseEnd, resultTypes)` with all valtypes concatenated.
(int, List<ValueType>) _collectLeadingSelectResultTypes(
    List<SExpr> clauses, InstrCtx icx) {
  var clauseEnd = 0;
  while (clauseEnd < clauses.length &&
      clauses[clauseEnd].isKeywordList('result')) {
    clauseEnd += 1;
  }
  final resultTypes = <ValueType>[];
  for (final clause in clauses.sublist(0, clauseEnd)) {
    final items = clause.asList()!;
    for (final t in items.sublist(1)) {
      resultTypes
          .add(_parseValueType(t, icx.module.typeNames, icx.module.module));
    }
  }
  return (clauseEnd, resultTypes);
}

/// Folded-syntax `select`.
void _encodeSelectFolded(
    List<SExpr> args, OpcodeInfo info, InstrCtx icx, List<int> out) {
  final (clauseEnd, resultTypes) = _collectLeadingSelectResultTypes(args, icx);
  if (clauseEnd == 0) {
    _encodeInstrList(args, icx, out);
    out.add(info.opcode);
  } else {
    _encodeInstrList(args.sublist(clauseEnd), icx, out);
    // Typed select is a DISTINCT opcode (0x1C), not 0x1B + immediate.
    out.add(0x1c);
    out.addAll(encodeUnsigned(resultTypes.length));
    for (final t in resultTypes) {
      out.addAll(t.encode());
    }
  }
}

/// Flat/stream-syntax `select`. Returns elements of [following]
/// consumed.
int _encodeSelectStream(
    List<SExpr> following, OpcodeInfo info, InstrCtx icx, List<int> out) {
  final (clauseEnd, resultTypes) =
      _collectLeadingSelectResultTypes(following, icx);
  if (clauseEnd == 0) {
    out.add(info.opcode);
  } else {
    out.add(0x1c);
    out.addAll(encodeUnsigned(resultTypes.length));
    for (final t in resultTypes) {
      out.addAll(t.encode());
    }
  }
  return clauseEnd;
}

/// Atomic folded-form memarg.
void _encodeAtomicMemopFlat(
    AtomicOpInfo atomicOp, List<SExpr> args, InstrCtx icx, List<int> out) {
  final (memarg, operandStart) =
      _parseMemarg(args, _trailingZeros(atomicOp.naturalAlign));
  _encodeInstrList(args.sublist(operandStart), icx, out);
  out.add(0xfe);
  out.add(atomicOp.subOpcode);
  out.addAll(encodeUnsigned(memarg.$1));
  out.addAll(encodeUnsigned(memarg.$2));
}

/// SIMD folded-form memarg (load/store/splat/zero/extend families).
void _encodeSimdMemopFlat(
    int subOpcode, List<SExpr> args, InstrCtx icx, List<int> out) {
  final (memarg, operandStart) = _parseMemarg(args, 0);
  _encodeInstrList(args.sublist(operandStart), icx, out);
  out.add(0xfd);
  out.addAll(encodeUnsigned(subOpcode));
  out.addAll(encodeUnsigned(memarg.$1));
  out.addAll(encodeUnsigned(memarg.$2));
}

/// SIMD folded-form memarg PLUS trailing lane-index immediate
/// (loadN_lane/storeN_lane families).
void _encodeSimdMemopLaneFlat(
    int subOpcode, List<SExpr> args, int pos, InstrCtx icx, List<int> out) {
  final (memarg, operandStart) = _parseMemarg(args, 0);
  if (operandStart >= args.length) throw const UnexpectedEof();
  final (text, lpos) = _literalText(args[operandStart], pos);
  final lane = parseLaneIndex(text, lpos);
  _encodeInstrList(args.sublist(operandStart + 1), icx, out);
  out.add(0xfd);
  out.addAll(encodeUnsigned(subOpcode));
  out.addAll(encodeUnsigned(memarg.$1));
  out.addAll(encodeUnsigned(memarg.$2));
  out.add(lane);
}

/// Plain MVP load/store folded-form memarg (plus multi-memory leading
/// memidx token, flagged with 0x40 OR'd into the align byte).
void _encodeMemopFlat(
    int opcode, List<SExpr> args, InstrCtx icx, List<int> out) {
  final (memidx, hasMemidx, rest) = _resolveLeadingMemidxToken(args, icx);
  final (memarg, operandStart) = _parseMemarg(rest, 0);
  _encodeInstrList(rest.sublist(operandStart), icx, out);
  out.add(opcode);
  const multiMemoryFlag = 0x40;
  final flagByte = memarg.$1 | (hasMemidx ? multiMemoryFlag : 0);
  out.addAll(encodeUnsigned(flagByte));
  out.addAll(encodeUnsigned(memarg.$2));
  if (hasMemidx) {
    out.addAll(encodeUnsigned(memidx));
  }
}

/// Parse a memarg (`align=N offset=N`, either/both/neither, either
/// order). Returns `((alignLog2, offset), firstNonAttributeIndex).
/// An explicit `align=N` must be a power of two.
((int, int), int) _parseMemarg(List<SExpr> args, int defaultAlignLog2) {
  var alignLog2 = defaultAlignLog2;
  var offset = 0;
  var i = 0;
  while (i < args.length) {
    final e = args[i];
    if (e is! SExprAtom) break;
    final s = e.value;
    var consumedAttr = false;
    if (s.startsWith('offset=')) {
      final v = s.substring('offset='.length);
      try {
        offset = _parseU32Index(v, e.pos);
        i += 1;
        consumedAttr = true;
      } on WastParseError {
        // Unparseable value: not an attribute; stop scanning.
      }
      if (consumedAttr) continue;
      break;
    }
    if (s.startsWith('align=')) {
      final v = s.substring('align='.length);
      int? n;
      try {
        n = _parseU32Index(v, e.pos);
      } on WastParseError {
        n = null;
      }
      if (n == null) break;
      if (!_isPowerOfTwo(n)) {
        throw InvalidAlignment(e.pos, n);
      }
      alignLog2 = _trailingZeros(n);
      i += 1;
      continue;
    }
    break;
  }
  return ((alignLog2, offset), i);
}

/// `try_table`'s leading catch-clause list. Returns
/// `(clauseBytes, clauseCount, itemsConsumed)`; label depths resolve
/// BEFORE `try_table`'s own label is pushed (enclosing scope).
(Uint8List, int, int) _parseTryTableCatches(List<SExpr> items, InstrCtx icx) {
  final bytes = <int>[];
  var count = 0;
  var consumed = 0;
  while (consumed < items.length) {
    final item = items[consumed];
    final listItems = item.asList();
    if (listItems == null) break;
    final kindName = listItems.isEmpty ? null : listItems.first.asAtom();
    final int clauseByte;
    final bool needsTag;
    switch (kindName) {
      case 'catch':
        clauseByte = 0x00;
        needsTag = true;
        break;
      case 'catch_ref':
        clauseByte = 0x01;
        needsTag = true;
        break;
      case 'catch_all':
        clauseByte = 0x02;
        needsTag = false;
        break;
      case 'catch_all_ref':
        clauseByte = 0x03;
        needsTag = false;
        break;
      default:
        return (
          Uint8List.fromList(bytes),
          count,
          consumed,
        );
    }
    bytes.add(clauseByte);
    final SExpr labelExpr;
    if (needsTag) {
      final tagIdx =
          _resolveIdx(icx.module.tagNames, expectGet(listItems, 1), 'tag');
      bytes.addAll(encodeUnsigned(tagIdx));
      labelExpr = expectGet(listItems, 2);
    } else {
      labelExpr = expectGet(listItems, 1);
    }
    final labelDepth = icx.resolveLabel(labelExpr);
    bytes.addAll(encodeUnsigned(labelDepth));
    count += 1;
    consumed += 1;
  }
  return (Uint8List.fromList(bytes), count, consumed);
}

/// Encode a flat (bare-atom) instruction's opcode plus however many of
/// [following] it needs as immediates. Returns elements consumed.
int _encodeStreamInstr(
    String name, List<SExpr> following, int pos, InstrCtx icx, List<int> out) {
  final truncSub = _truncSatSubOpcode(name);
  if (truncSub != null) {
    out.add(0xfc);
    out.add(truncSub);
    return 0;
  }
  if (name == 'memory.copy') {
    out.add(0xfc);
    out.add(0x0a);
    out.add(0x00); // destination memory index
    out.add(0x00); // source memory index
    return 0;
  }
  if (name == 'memory.fill') {
    out.add(0xfc);
    out.add(0x0b);
    out.add(0x00); // memory index
    return 0;
  }
  if (name == 'memory.init') {
    if (following.isEmpty) throw const UnexpectedEof();
    final idx = _resolveIdx(icx.module.dataNames, following.first, 'data');
    out.add(0xfc);
    out.add(0x08);
    out.addAll(encodeUnsigned(idx));
    out.add(0x00); // memory index
    return 1;
  }
  if (name == 'data.drop') {
    if (following.isEmpty) throw const UnexpectedEof();
    final idx = _resolveIdx(icx.module.dataNames, following.first, 'data');
    out.add(0xfc);
    out.add(0x09);
    out.addAll(encodeUnsigned(idx));
    return 1;
  }
  if (name == 'table.grow') {
    out.add(0xfc);
    out.add(0x0f);
    out.addAll(encodeUnsigned(0));
    return 0;
  }
  if (name == 'table.size') {
    out.add(0xfc);
    out.add(0x10);
    out.addAll(encodeUnsigned(0));
    return 0;
  }
  if (name == 'table.fill') {
    out.add(0xfc);
    out.add(0x11);
    out.addAll(encodeUnsigned(0));
    return 0;
  }
  if (name == 'table.init') {
    if (following.isEmpty) throw const UnexpectedEof();
    final idx = _resolveIdx(icx.module.elemNames, following.first, 'elem');
    out.add(0xfc);
    out.add(0x0c);
    out.addAll(encodeUnsigned(idx));
    out.add(0x00); // table index
    return 1;
  }
  if (name == 'table.copy') {
    out.add(0xfc);
    out.add(0x0e);
    out.add(0x00); // destination table index
    out.add(0x00); // source table index
    return 0;
  }
  if (name == 'elem.drop') {
    if (following.isEmpty) throw const UnexpectedEof();
    final idx = _resolveIdx(icx.module.elemNames, following.first, 'elem');
    out.add(0xfc);
    out.add(0x0d);
    out.addAll(encodeUnsigned(idx));
    return 1;
  }
  if (name == 'ref.null') {
    if (following.isEmpty) throw const UnexpectedEof();
    final heapBytes =
        _parseRefNullHeapType(following.first, icx.module.typeNames);
    out.add(0xd0);
    out.addAll(heapBytes);
    return 1;
  }
  if (name == 'ref.is_null') {
    out.add(0xd1);
    return 0;
  }
  if (name == 'ref.eq') {
    out.add(0xd3);
    return 0;
  }
  if (name == 'ref.i31') {
    out.add(0xfb);
    out.add(0x1c);
    return 0;
  }
  if (name == 'i31.get_s') {
    out.add(0xfb);
    out.add(0x1d);
    return 0;
  }
  if (name == 'i31.get_u') {
    out.add(0xfb);
    out.add(0x1e);
    return 0;
  }
  if (name == 'any.convert_extern') {
    out.add(0xfb);
    out.add(0x1a);
    return 0;
  }
  if (name == 'extern.convert_any') {
    out.add(0xfb);
    out.add(0x1b);
    return 0;
  }
  if (name == 'atomic.fence') {
    out.add(0xfe);
    out.add(0x03);
    return 0;
  }
  final atomicOp = getAtomicOpByName(name);
  if (atomicOp != null) {
    final (memarg, consumed) =
        _parseMemarg(following, _trailingZeros(atomicOp.naturalAlign));
    out.add(0xfe);
    out.add(atomicOp.subOpcode);
    out.addAll(encodeUnsigned(memarg.$1));
    out.addAll(encodeUnsigned(memarg.$2));
    return consumed;
  }
  final simdOp = getSimdOpByName(name);
  if (simdOp != null) {
    switch (simdOp.kind) {
      case SimdOpKind.v128Const:
        final (bytes, consumed) = parseV128Const(following, pos);
        out.add(0xfd);
        out.addAll(encodeUnsigned(simdOp.subOpcode));
        out.addAll(bytes);
        return consumed;
      case SimdOpKind.extractLane ||
            SimdOpKind.extractLaneI8x16S ||
            SimdOpKind.extractLaneI8x16U ||
            SimdOpKind.extractLaneI16x8S ||
            SimdOpKind.extractLaneI16x8U ||
            SimdOpKind.extractLaneI64x2 ||
            SimdOpKind.extractLaneF32x4 ||
            SimdOpKind.extractLaneF64x2:
        final (text, lpos) =
            _literalText(following.isEmpty ? null : following.first, pos);
        final lane = parseLaneIndex(text, lpos);
        out.add(0xfd);
        out.addAll(encodeUnsigned(simdOp.subOpcode));
        out.add(lane);
        return 1;
      case SimdOpKind.replaceLaneI8x16 ||
            SimdOpKind.replaceLaneI16x8 ||
            SimdOpKind.replaceLaneI32x4 ||
            SimdOpKind.replaceLaneI64x2 ||
            SimdOpKind.replaceLaneF32x4 ||
            SimdOpKind.replaceLaneF64x2:
        final (text, lpos) =
            _literalText(following.isEmpty ? null : following.first, pos);
        final lane = parseLaneIndex(text, lpos);
        out.add(0xfd);
        out.addAll(encodeUnsigned(simdOp.subOpcode));
        out.add(lane);
        return 1;
      case SimdOpKind.shuffle:
        if (following.length < 16) throw const UnexpectedEof();
        final lanes = List<int>.filled(16, 0);
        for (var i = 0; i < 16; i++) {
          final (text, lpos) = _literalText(following[i], pos);
          lanes[i] = parseLaneIndex(text, lpos);
        }
        out.add(0xfd);
        out.addAll(encodeUnsigned(simdOp.subOpcode));
        out.addAll(lanes);
        return 16;
      case SimdOpKind.load ||
            SimdOpKind.store ||
            SimdOpKind.load8Splat ||
            SimdOpKind.load16Splat ||
            SimdOpKind.load32Splat ||
            SimdOpKind.load64Splat ||
            SimdOpKind.load32Zero ||
            SimdOpKind.load64Zero ||
            SimdOpKind.load8x8S ||
            SimdOpKind.load8x8U ||
            SimdOpKind.load16x4S ||
            SimdOpKind.load16x4U ||
            SimdOpKind.load32x2S ||
            SimdOpKind.load32x2U:
        final (memarg, consumed) = _parseMemarg(following, 0);
        out.add(0xfd);
        out.addAll(encodeUnsigned(simdOp.subOpcode));
        out.addAll(encodeUnsigned(memarg.$1));
        out.addAll(encodeUnsigned(memarg.$2));
        return consumed;
      case SimdOpKind.load8Lane ||
            SimdOpKind.store8Lane ||
            SimdOpKind.load16Lane ||
            SimdOpKind.store16Lane ||
            SimdOpKind.load32Lane ||
            SimdOpKind.store32Lane ||
            SimdOpKind.load64Lane ||
            SimdOpKind.store64Lane:
        final (memarg, memConsumed) = _parseMemarg(following, 0);
        final (text, lpos) = _literalText(
            memConsumed < following.length ? following[memConsumed] : null,
            pos);
        final lane = parseLaneIndex(text, lpos);
        out.add(0xfd);
        out.addAll(encodeUnsigned(simdOp.subOpcode));
        out.addAll(encodeUnsigned(memarg.$1));
        out.addAll(encodeUnsigned(memarg.$2));
        out.add(lane);
        return memConsumed + 1;
      case SimdOpKind.splat ||
            SimdOpKind.splatI8x16 ||
            SimdOpKind.splatI16x8 ||
            SimdOpKind.splatI64x2 ||
            SimdOpKind.splatF32x4 ||
            SimdOpKind.splatF64x2 ||
            SimdOpKind.add ||
            SimdOpKind.sub ||
            SimdOpKind.mul ||
            SimdOpKind.neg ||
            SimdOpKind.abs ||
            SimdOpKind.minS ||
            SimdOpKind.minU ||
            SimdOpKind.maxS ||
            SimdOpKind.maxU ||
            SimdOpKind.eq ||
            SimdOpKind.ne ||
            SimdOpKind.ltS ||
            SimdOpKind.ltU ||
            SimdOpKind.gtS ||
            SimdOpKind.gtU ||
            SimdOpKind.leS ||
            SimdOpKind.leU ||
            SimdOpKind.geS ||
            SimdOpKind.geU ||
            SimdOpKind.eqI16x8 ||
            SimdOpKind.neI16x8 ||
            SimdOpKind.ltSI16x8 ||
            SimdOpKind.ltUI16x8 ||
            SimdOpKind.gtSI16x8 ||
            SimdOpKind.gtUI16x8 ||
            SimdOpKind.leSI16x8 ||
            SimdOpKind.leUI16x8 ||
            SimdOpKind.geSI16x8 ||
            SimdOpKind.geUI16x8 ||
            SimdOpKind.eqI8x16 ||
            SimdOpKind.neI8x16 ||
            SimdOpKind.ltSI8x16 ||
            SimdOpKind.ltUI8x16 ||
            SimdOpKind.gtSI8x16 ||
            SimdOpKind.gtUI8x16 ||
            SimdOpKind.leSI8x16 ||
            SimdOpKind.leUI8x16 ||
            SimdOpKind.geSI8x16 ||
            SimdOpKind.geUI8x16 ||
            SimdOpKind.absI8x16 ||
            SimdOpKind.popcntI8x16 ||
            SimdOpKind.minSI8x16 ||
            SimdOpKind.minUI8x16 ||
            SimdOpKind.maxSI8x16 ||
            SimdOpKind.maxUI8x16 ||
            SimdOpKind.avgrUI8x16 ||
            SimdOpKind.absI16x8 ||
            SimdOpKind.minSI16x8 ||
            SimdOpKind.minUI16x8 ||
            SimdOpKind.maxSI16x8 ||
            SimdOpKind.maxUI16x8 ||
            SimdOpKind.avgrUI16x8 ||
            SimdOpKind.extaddPairwiseI8x16S ||
            SimdOpKind.extaddPairwiseI8x16U ||
            SimdOpKind.extmulLowI8x16S ||
            SimdOpKind.extmulHighI8x16S ||
            SimdOpKind.extmulLowI8x16U ||
            SimdOpKind.extmulHighI8x16U ||
            SimdOpKind.not ||
            SimdOpKind.and ||
            SimdOpKind.andNot ||
            SimdOpKind.or ||
            SimdOpKind.xor ||
            SimdOpKind.bitselect ||
            SimdOpKind.anyTrue ||
            SimdOpKind.allTrueI8x16 ||
            SimdOpKind.allTrueI16x8 ||
            SimdOpKind.allTrueI32x4 ||
            SimdOpKind.allTrueI64x2 ||
            SimdOpKind.bitmaskI8x16 ||
            SimdOpKind.bitmaskI16x8 ||
            SimdOpKind.bitmaskI32x4 ||
            SimdOpKind.bitmaskI64x2 ||
            SimdOpKind.absI64x2 ||
            SimdOpKind.negI64x2 ||
            SimdOpKind.addI64x2 ||
            SimdOpKind.subI64x2 ||
            SimdOpKind.mulI64x2 ||
            SimdOpKind.eqI64x2 ||
            SimdOpKind.neI64x2 ||
            SimdOpKind.ltSI64x2 ||
            SimdOpKind.gtSI64x2 ||
            SimdOpKind.leSI64x2 ||
            SimdOpKind.geSI64x2 ||
            SimdOpKind.shlI8x16 ||
            SimdOpKind.shrSI8x16 ||
            SimdOpKind.shrUI8x16 ||
            SimdOpKind.shlI16x8 ||
            SimdOpKind.shrSI16x8 ||
            SimdOpKind.shrUI16x8 ||
            SimdOpKind.shlI32x4 ||
            SimdOpKind.shrSI32x4 ||
            SimdOpKind.shrUI32x4 ||
            SimdOpKind.shlI64x2 ||
            SimdOpKind.shrSI64x2 ||
            SimdOpKind.shrUI64x2 ||
            SimdOpKind.extaddPairwiseI16x8S ||
            SimdOpKind.extaddPairwiseI16x8U ||
            SimdOpKind.dotI16x8S ||
            SimdOpKind.extmulLowI16x8S ||
            SimdOpKind.extmulHighI16x8S ||
            SimdOpKind.extmulLowI16x8U ||
            SimdOpKind.extmulHighI16x8U ||
            SimdOpKind.addI8x16 ||
            SimdOpKind.subI8x16 ||
            SimdOpKind.negI8x16 ||
            SimdOpKind.addI16x8 ||
            SimdOpKind.subI16x8 ||
            SimdOpKind.mulI16x8 ||
            SimdOpKind.negI16x8 ||
            SimdOpKind.q15mulrSatI16x8S ||
            SimdOpKind.swizzle ||
            SimdOpKind.absF32x4 ||
            SimdOpKind.mulF32x4 ||
            SimdOpKind.minF32x4 ||
            SimdOpKind.maxF32x4 ||
            SimdOpKind.pminF32x4 ||
            SimdOpKind.pmaxF32x4 ||
            SimdOpKind.negF32x4 ||
            SimdOpKind.sqrtF32x4 ||
            SimdOpKind.addF32x4 ||
            SimdOpKind.subF32x4 ||
            SimdOpKind.divF32x4 ||
            SimdOpKind.eqF32x4 ||
            SimdOpKind.neF32x4 ||
            SimdOpKind.ltF32x4 ||
            SimdOpKind.gtF32x4 ||
            SimdOpKind.leF32x4 ||
            SimdOpKind.geF32x4 ||
            SimdOpKind.truncSatF32x4S ||
            SimdOpKind.truncSatF32x4U ||
            SimdOpKind.convertI32x4S ||
            SimdOpKind.convertI32x4U ||
            SimdOpKind.extmulLowI64x2S ||
            SimdOpKind.extmulHighI64x2S ||
            SimdOpKind.extmulLowI64x2U ||
            SimdOpKind.extmulHighI64x2U ||
            SimdOpKind.truncSatF64x2SZero ||
            SimdOpKind.truncSatF64x2UZero ||
            SimdOpKind.extendLowI8x16S ||
            SimdOpKind.extendHighI8x16S ||
            SimdOpKind.extendLowI8x16U ||
            SimdOpKind.extendHighI8x16U ||
            SimdOpKind.extendLowI16x8S ||
            SimdOpKind.extendHighI16x8S ||
            SimdOpKind.extendLowI16x8U ||
            SimdOpKind.extendHighI16x8U ||
            SimdOpKind.extendLowI32x4S ||
            SimdOpKind.extendHighI32x4S ||
            SimdOpKind.extendLowI32x4U ||
            SimdOpKind.extendHighI32x4U ||
            SimdOpKind.narrowI16x8S ||
            SimdOpKind.narrowI16x8U ||
            SimdOpKind.narrowI32x4S ||
            SimdOpKind.narrowI32x4U ||
            SimdOpKind.demoteF64x2Zero ||
            SimdOpKind.promoteLowF32x4 ||
            SimdOpKind.convertLowI32x4S ||
            SimdOpKind.convertLowI32x4U ||
            SimdOpKind.negF64x2 ||
            SimdOpKind.sqrtF64x2 ||
            SimdOpKind.addF64x2 ||
            SimdOpKind.subF64x2 ||
            SimdOpKind.mulF64x2 ||
            SimdOpKind.divF64x2 ||
            SimdOpKind.eqF64x2 ||
            SimdOpKind.neF64x2 ||
            SimdOpKind.ltF64x2 ||
            SimdOpKind.gtF64x2 ||
            SimdOpKind.leF64x2 ||
            SimdOpKind.geF64x2 ||
            SimdOpKind.addSatI8x16S ||
            SimdOpKind.addSatI8x16U ||
            SimdOpKind.subSatI8x16S ||
            SimdOpKind.subSatI8x16U ||
            SimdOpKind.addSatI16x8S ||
            SimdOpKind.addSatI16x8U ||
            SimdOpKind.subSatI16x8S ||
            SimdOpKind.subSatI16x8U ||
            SimdOpKind.absF64x2 ||
            SimdOpKind.minF64x2 ||
            SimdOpKind.maxF64x2 ||
            SimdOpKind.pminF64x2 ||
            SimdOpKind.pmaxF64x2 ||
            SimdOpKind.ceilF32x4 ||
            SimdOpKind.floorF32x4 ||
            SimdOpKind.truncF32x4 ||
            SimdOpKind.nearestF32x4 ||
            SimdOpKind.ceilF64x2 ||
            SimdOpKind.floorF64x2 ||
            SimdOpKind.truncF64x2 ||
            SimdOpKind.nearestF64x2 ||
            SimdOpKind.relaxedSwizzle ||
            SimdOpKind.relaxedQ15mulrI16x8S ||
            SimdOpKind.relaxedMinF32x4 ||
            SimdOpKind.relaxedMaxF32x4 ||
            SimdOpKind.relaxedMinF64x2 ||
            SimdOpKind.relaxedMaxF64x2 ||
            SimdOpKind.relaxedLaneselectI8x16 ||
            SimdOpKind.relaxedLaneselectI16x8 ||
            SimdOpKind.relaxedLaneselectI32x4 ||
            SimdOpKind.relaxedLaneselectI64x2 ||
            SimdOpKind.relaxedMaddF32x4 ||
            SimdOpKind.relaxedNmaddF32x4 ||
            SimdOpKind.relaxedMaddF64x2 ||
            SimdOpKind.relaxedNmaddF64x2 ||
            SimdOpKind.relaxedDotI8x16I7x16S ||
            SimdOpKind.relaxedDotI8x16I7x16AddS:
        out.add(0xfd);
        out.addAll(encodeUnsigned(simdOp.subOpcode));
        return 0;
    }
  }
  final info = getOpcodeByName(name);
  if (info == null) throw UnknownInstruction(pos, name);
  switch (name) {
    case 'local.get':
    case 'local.set':
    case 'local.tee':
      if (following.isEmpty) throw const UnexpectedEof();
      final idx = icx.resolveLocal(following.first);
      out.add(info.opcode);
      out.addAll(encodeUnsigned(idx));
      return 1;
    case 'global.get':
    case 'global.set':
      if (following.isEmpty) throw const UnexpectedEof();
      final idx =
          _resolveIdx(icx.module.globalNames, following.first, 'global');
      out.add(info.opcode);
      out.addAll(encodeUnsigned(idx));
      return 1;
    case 'table.get':
    case 'table.set':
      if (following.isEmpty) throw const UnexpectedEof();
      final idx = _resolveIdx(icx.module.tableNames, following.first, 'table');
      out.add(info.opcode);
      out.addAll(encodeUnsigned(idx));
      return 1;
    case 'ref.func':
      if (following.isEmpty) throw const UnexpectedEof();
      final idx = _resolveIdx(icx.module.funcNames, following.first, 'func');
      out.add(info.opcode);
      out.addAll(encodeUnsigned(idx));
      return 1;
    case 'call':
    case 'return_call':
      if (following.isEmpty) throw const UnexpectedEof();
      final idx = _resolveIdx(icx.module.funcNames, following.first, 'func');
      out.add(info.opcode);
      out.addAll(encodeUnsigned(idx));
      return 1;
    case 'call_ref':
    case 'return_call_ref':
      if (following.isEmpty) throw const UnexpectedEof();
      final idx = _resolveIdx(icx.module.typeNames, following.first, 'type');
      out.add(info.opcode);
      out.addAll(encodeUnsigned(idx));
      return 1;
    case 'throw':
      if (following.isEmpty) throw const UnexpectedEof();
      final idx = _resolveIdx(icx.module.tagNames, following.first, 'tag');
      out.add(info.opcode);
      out.addAll(encodeUnsigned(idx));
      return 1;
    case 'call_indirect':
    case 'return_call_indirect':
      // Optional leading table token (content-checked: only a
      // successfully-resolving $name/numeral counts, never the next
      // instruction's bare name).
      var hasTableToken = false;
      if (following.isNotEmpty && following.first.asAtom() != null) {
        try {
          _resolveIdx(icx.module.tableNames, following.first, 'table');
          hasTableToken = true;
        } on WastParseError {
          hasTableToken = false;
        }
      }
      final tableIdx = hasTableToken
          ? _resolveIdx(icx.module.tableNames, following.first, 'table')
          : 0;
      final sigStart = hasTableToken ? 1 : 0;
      var sigEnd = sigStart;
      while (sigEnd < following.length &&
          _isTypeOrParamOrResult(following[sigEnd])) {
        sigEnd += 1;
      }
      final sigFields = following.sublist(sigStart, sigEnd);
      SExpr? typeForm;
      for (final a in sigFields) {
        if (a.isKeywordList('type')) {
          typeForm = a;
          break;
        }
      }
      final int typeIdx;
      if (typeForm != null) {
        typeIdx = _resolveIdx(
            icx.module.typeNames, expectGet(typeForm.asList()!, 1), 'type');
      } else {
        final ty = _parseFuncSignature(
            sigFields, icx.module.typeNames, icx.module.module);
        typeIdx = _dedupType(icx.module.module, ty);
      }
      out.add(info.opcode);
      out.addAll(encodeUnsigned(typeIdx));
      out.addAll(encodeUnsigned(tableIdx));
      return sigEnd;
    case 'br':
    case 'br_if':
      if (following.isEmpty) throw const UnexpectedEof();
      final depth = icx.resolveLabel(following.first);
      out.add(info.opcode);
      out.addAll(encodeUnsigned(depth));
      return 1;
    case 'br_table':
      // Every following bare-atom label belongs to this instruction.
      var labelEnd = 0;
      while (labelEnd < following.length && following[labelEnd] is SExprAtom) {
        labelEnd += 1;
      }
      if (labelEnd == 0) throw const UnexpectedEof();
      out.add(info.opcode);
      out.addAll(encodeUnsigned(labelEnd - 1));
      for (final l in following.sublist(0, labelEnd)) {
        final depth = icx.resolveLabel(l);
        out.addAll(encodeUnsigned(depth));
      }
      return labelEnd;
    case 'i32.load':
    case 'i64.load':
    case 'f32.load':
    case 'f64.load':
    case 'i32.load8_s':
    case 'i32.load8_u':
    case 'i32.load16_s':
    case 'i32.load16_u':
    case 'i64.load8_s':
    case 'i64.load8_u':
    case 'i64.load16_s':
    case 'i64.load16_u':
    case 'i64.load32_s':
    case 'i64.load32_u':
    case 'i32.store':
    case 'i64.store':
    case 'f32.store':
    case 'f64.store':
    case 'i32.store8':
    case 'i32.store16':
    case 'i64.store8':
    case 'i64.store16':
    case 'i64.store32':
      final (memarg, consumed) = _parseMemarg(following, 0);
      out.add(info.opcode);
      out.addAll(encodeUnsigned(memarg.$1));
      out.addAll(encodeUnsigned(memarg.$2));
      return consumed;
    case 'memory.size':
    case 'memory.grow':
      // No leading-memidx support in flat form (deferred scope
      // boundary): always memory 0.
      out.add(info.opcode);
      out.add(0x00);
      return 0;
    case 'i32.const':
      final (text, tpos) =
          _literalText(following.isEmpty ? null : following.first, pos);
      final v = parseI32(text, tpos);
      out.add(info.opcode);
      out.addAll(encodeSigned(v));
      return 1;
    case 'i64.const':
      final (text, tpos) =
          _literalText(following.isEmpty ? null : following.first, pos);
      final v = parseI64(text, tpos);
      out.add(info.opcode);
      out.addAll(encodeSigned(v));
      return 1;
    case 'f32.const':
      final (text, tpos) =
          _literalText(following.isEmpty ? null : following.first, pos);
      final bits = parseF32Bits(text, tpos);
      out.add(info.opcode);
      out.add(bits & 0xff);
      out.add((bits >> 8) & 0xff);
      out.add((bits >> 16) & 0xff);
      out.add((bits >> 24) & 0xff);
      return 1;
    case 'f64.const':
      final (text, tpos) =
          _literalText(following.isEmpty ? null : following.first, pos);
      final bits = parseF64Bits(text, tpos).toUnsigned(64);
      out.add(info.opcode);
      for (var i = 0; i < 8; i++) {
        out.add((bits >> (8 * i)) & 0xff);
      }
      return 1;
    case 'select':
      return _encodeSelectStream(following, info, icx, out);
    default:
      // Every other opcode takes no immediates in either syntax.
      out.add(info.opcode);
      return 0;
  }
}

/// Encode a folded instruction (`(name args...)`).
void _encodeFlatInstr(
    String name, List<SExpr> args, int pos, InstrCtx icx, List<int> out) {
  final truncSub = _truncSatSubOpcode(name);
  if (truncSub != null) {
    _encodeInstrList(args, icx, out);
    out.add(0xfc);
    out.add(truncSub);
    return;
  }
  if (name == 'memory.copy') {
    _encodeInstrList(args, icx, out);
    out.add(0xfc);
    out.add(0x0a);
    out.add(0x00); // destination memory index
    out.add(0x00); // source memory index
    return;
  }
  if (name == 'memory.fill') {
    // Optional leading memidx token.
    final (memidx, _, rest) = _resolveLeadingMemidxToken(args, icx);
    _encodeInstrList(rest, icx, out);
    out.add(0xfc);
    out.add(0x0b);
    out.addAll(encodeUnsigned(memidx));
    return;
  }
  if (name == 'memory.init') {
    // One leading atom means just the required dataidx (memidx 0);
    // two means memidx then dataidx.
    var leadingAtoms = 0;
    while (leadingAtoms < args.length && args[leadingAtoms] is SExprAtom) {
      leadingAtoms += 1;
    }
    if (leadingAtoms == 0) throw const UnexpectedEof();
    final int memidx;
    final SExpr idxExpr;
    final List<SExpr> rest;
    if (leadingAtoms == 1) {
      memidx = 0;
      idxExpr = args[0];
      rest = args.sublist(1);
    } else {
      memidx = _resolveIdx(icx.module.memoryNames, args[0], 'memory');
      idxExpr = args[1];
      rest = args.sublist(2);
    }
    _encodeInstrList(rest, icx, out);
    final idx = _resolveIdx(icx.module.dataNames, idxExpr, 'data');
    out.add(0xfc);
    out.add(0x08);
    out.addAll(encodeUnsigned(idx));
    out.addAll(encodeUnsigned(memidx));
    return;
  }
  if (name == 'data.drop') {
    if (args.isEmpty) throw const UnexpectedEof();
    final idx = _resolveIdx(icx.module.dataNames, args.first, 'data');
    out.add(0xfc);
    out.add(0x09);
    out.addAll(encodeUnsigned(idx));
    return;
  }
  if (name == 'table.grow') {
    return _encodeTableGrowFlat(args, icx, out);
  }
  if (name == 'table.size') {
    return _encodeTableSizeFlat(args, icx, out);
  }
  if (name == 'table.fill') {
    return _encodeTableFillFlat(args, icx, out);
  }
  if (name == 'table.init') {
    return _encodeTableInitFlat(args, icx, out);
  }
  if (name == 'table.copy') {
    return _encodeTableCopyFlat(args, icx, out);
  }
  if (name == 'elem.drop') {
    return _encodeElemDropFlat(args, icx, out);
  }
  if (name == 'ref.null') {
    if (args.isEmpty) throw const UnexpectedEof();
    final heapBytes = _parseRefNullHeapType(args.first, icx.module.typeNames);
    out.add(0xd0);
    out.addAll(heapBytes);
    return;
  }
  if (name == 'ref.is_null') {
    _encodeInstrList(args, icx, out);
    out.add(0xd1);
    return;
  }
  if (name == 'ref.eq') {
    _encodeInstrList(args, icx, out);
    out.add(0xd3);
    return;
  }
  if (name == 'ref.i31') {
    _encodeInstrList(args, icx, out);
    out.add(0xfb);
    out.add(0x1c);
    return;
  }
  if (name == 'i31.get_s') {
    _encodeInstrList(args, icx, out);
    out.add(0xfb);
    out.add(0x1d);
    return;
  }
  if (name == 'i31.get_u') {
    _encodeInstrList(args, icx, out);
    out.add(0xfb);
    out.add(0x1e);
    return;
  }
  if (name == 'any.convert_extern') {
    _encodeInstrList(args, icx, out);
    out.add(0xfb);
    out.add(0x1a);
    return;
  }
  if (name == 'extern.convert_any') {
    _encodeInstrList(args, icx, out);
    out.add(0xfb);
    out.add(0x1b);
    return;
  }
  if (name == 'ref.test' || name == 'ref.cast') {
    if (args.isEmpty) throw const UnexpectedEof();
    final (immediate, nullable) = _parseGcReftypeImmediate(args.first, icx);
    _encodeInstrList(args.sublist(1), icx, out);
    out.add(0xfb);
    if (name == 'ref.test') {
      out.add(nullable ? 0x15 : 0x14);
    } else {
      out.add(nullable ? 0x17 : 0x16);
    }
    out.addAll(immediate);
    return;
  }
  if (name == 'br_on_cast' || name == 'br_on_cast_fail') {
    if (args.isEmpty) throw const UnexpectedEof();
    final labelExpr = args.first;
    if (args.length < 2) throw const UnexpectedEof();
    final rt1Expr = args[1];
    if (args.length < 3) throw const UnexpectedEof();
    final rt2Expr = args[2];
    final (ht1, null1) = _parseGcReftypeImmediate(rt1Expr, icx);
    final (ht2, null2) = _parseGcReftypeImmediate(rt2Expr, icx);
    final valueArgs = args.length > 3 ? args.sublist(3) : const <SExpr>[];
    _encodeInstrList(valueArgs, icx, out);
    out.add(0xfb);
    out.add(name == 'br_on_cast' ? 0x18 : 0x19);
    final flags = (null1 ? 1 : 0) | ((null2 ? 1 : 0) << 1);
    out.add(flags);
    final depth = icx.resolveLabel(labelExpr);
    out.addAll(encodeUnsigned(depth));
    out.addAll(ht1);
    out.addAll(ht2);
    return;
  }
  if (_encodeGcStructArrayInstr(name, args, icx, out)) return;
  if (name == 'atomic.fence') {
    out.add(0xfe);
    out.add(0x03);
    return;
  }
  final atomicOp = getAtomicOpByName(name);
  if (atomicOp != null) {
    return _encodeAtomicMemopFlat(atomicOp, args, icx, out);
  }
  final simdOp = getSimdOpByName(name);
  if (simdOp != null) {
    switch (simdOp.kind) {
      case SimdOpKind.v128Const:
        final (bytes, consumed) = parseV128Const(args, pos);
        if (consumed != args.length) {
          throw UnexpectedToken(
              pos,
              consumed < args.length ? (args[consumed].asAtom() ?? '') : '',
              'no extra v128.const lane literals');
        }
        out.add(0xfd);
        out.addAll(encodeUnsigned(simdOp.subOpcode));
        out.addAll(bytes);
        return;
      case SimdOpKind.extractLane ||
            SimdOpKind.extractLaneI8x16S ||
            SimdOpKind.extractLaneI8x16U ||
            SimdOpKind.extractLaneI16x8S ||
            SimdOpKind.extractLaneI16x8U ||
            SimdOpKind.extractLaneI64x2 ||
            SimdOpKind.extractLaneF32x4 ||
            SimdOpKind.extractLaneF64x2:
        if (args.isEmpty) throw const UnexpectedEof();
        final laneExpr = args.first;
        _encodeInstrList(args.sublist(1), icx, out);
        final (text, lpos) = _literalText(laneExpr, pos);
        final lane = parseLaneIndex(text, lpos);
        out.add(0xfd);
        out.addAll(encodeUnsigned(simdOp.subOpcode));
        out.add(lane);
        return;
      case SimdOpKind.replaceLaneI8x16 ||
            SimdOpKind.replaceLaneI16x8 ||
            SimdOpKind.replaceLaneI32x4 ||
            SimdOpKind.replaceLaneI64x2 ||
            SimdOpKind.replaceLaneF32x4 ||
            SimdOpKind.replaceLaneF64x2:
        if (args.isEmpty) throw const UnexpectedEof();
        final laneExpr = args.first;
        _encodeInstrList(args.sublist(1), icx, out);
        final (text, lpos) = _literalText(laneExpr, pos);
        final lane = parseLaneIndex(text, lpos);
        out.add(0xfd);
        out.addAll(encodeUnsigned(simdOp.subOpcode));
        out.add(lane);
        return;
      case SimdOpKind.shuffle:
        if (args.length < 16) throw const UnexpectedEof();
        final lanes = List<int>.filled(16, 0);
        for (var i = 0; i < 16; i++) {
          final (text, lpos) = _literalText(args[i], pos);
          lanes[i] = parseLaneIndex(text, lpos);
        }
        _encodeInstrList(args.sublist(16), icx, out);
        out.add(0xfd);
        out.addAll(encodeUnsigned(simdOp.subOpcode));
        out.addAll(lanes);
        return;
      case SimdOpKind.load ||
            SimdOpKind.store ||
            SimdOpKind.load8Splat ||
            SimdOpKind.load16Splat ||
            SimdOpKind.load32Splat ||
            SimdOpKind.load64Splat ||
            SimdOpKind.load32Zero ||
            SimdOpKind.load64Zero ||
            SimdOpKind.load8x8S ||
            SimdOpKind.load8x8U ||
            SimdOpKind.load16x4S ||
            SimdOpKind.load16x4U ||
            SimdOpKind.load32x2S ||
            SimdOpKind.load32x2U:
        return _encodeSimdMemopFlat(simdOp.subOpcode, args, icx, out);
      case SimdOpKind.load8Lane ||
            SimdOpKind.store8Lane ||
            SimdOpKind.load16Lane ||
            SimdOpKind.store16Lane ||
            SimdOpKind.load32Lane ||
            SimdOpKind.store32Lane ||
            SimdOpKind.load64Lane ||
            SimdOpKind.store64Lane:
        return _encodeSimdMemopLaneFlat(simdOp.subOpcode, args, pos, icx, out);
      case SimdOpKind.splat ||
            SimdOpKind.splatI8x16 ||
            SimdOpKind.splatI16x8 ||
            SimdOpKind.splatI64x2 ||
            SimdOpKind.splatF32x4 ||
            SimdOpKind.splatF64x2 ||
            SimdOpKind.add ||
            SimdOpKind.sub ||
            SimdOpKind.mul ||
            SimdOpKind.neg ||
            SimdOpKind.abs ||
            SimdOpKind.minS ||
            SimdOpKind.minU ||
            SimdOpKind.maxS ||
            SimdOpKind.maxU ||
            SimdOpKind.eq ||
            SimdOpKind.ne ||
            SimdOpKind.ltS ||
            SimdOpKind.ltU ||
            SimdOpKind.gtS ||
            SimdOpKind.gtU ||
            SimdOpKind.leS ||
            SimdOpKind.leU ||
            SimdOpKind.geS ||
            SimdOpKind.geU ||
            SimdOpKind.eqI16x8 ||
            SimdOpKind.neI16x8 ||
            SimdOpKind.ltSI16x8 ||
            SimdOpKind.ltUI16x8 ||
            SimdOpKind.gtSI16x8 ||
            SimdOpKind.gtUI16x8 ||
            SimdOpKind.leSI16x8 ||
            SimdOpKind.leUI16x8 ||
            SimdOpKind.geSI16x8 ||
            SimdOpKind.geUI16x8 ||
            SimdOpKind.eqI8x16 ||
            SimdOpKind.neI8x16 ||
            SimdOpKind.ltSI8x16 ||
            SimdOpKind.ltUI8x16 ||
            SimdOpKind.gtSI8x16 ||
            SimdOpKind.gtUI8x16 ||
            SimdOpKind.leSI8x16 ||
            SimdOpKind.leUI8x16 ||
            SimdOpKind.geSI8x16 ||
            SimdOpKind.geUI8x16 ||
            SimdOpKind.absI8x16 ||
            SimdOpKind.popcntI8x16 ||
            SimdOpKind.minSI8x16 ||
            SimdOpKind.minUI8x16 ||
            SimdOpKind.maxSI8x16 ||
            SimdOpKind.maxUI8x16 ||
            SimdOpKind.avgrUI8x16 ||
            SimdOpKind.absI16x8 ||
            SimdOpKind.minSI16x8 ||
            SimdOpKind.minUI16x8 ||
            SimdOpKind.maxSI16x8 ||
            SimdOpKind.maxUI16x8 ||
            SimdOpKind.avgrUI16x8 ||
            SimdOpKind.extaddPairwiseI8x16S ||
            SimdOpKind.extaddPairwiseI8x16U ||
            SimdOpKind.extmulLowI8x16S ||
            SimdOpKind.extmulHighI8x16S ||
            SimdOpKind.extmulLowI8x16U ||
            SimdOpKind.extmulHighI8x16U ||
            SimdOpKind.not ||
            SimdOpKind.and ||
            SimdOpKind.andNot ||
            SimdOpKind.or ||
            SimdOpKind.xor ||
            SimdOpKind.bitselect ||
            SimdOpKind.anyTrue ||
            SimdOpKind.allTrueI8x16 ||
            SimdOpKind.allTrueI16x8 ||
            SimdOpKind.allTrueI32x4 ||
            SimdOpKind.allTrueI64x2 ||
            SimdOpKind.bitmaskI8x16 ||
            SimdOpKind.bitmaskI16x8 ||
            SimdOpKind.bitmaskI32x4 ||
            SimdOpKind.bitmaskI64x2 ||
            SimdOpKind.absI64x2 ||
            SimdOpKind.negI64x2 ||
            SimdOpKind.addI64x2 ||
            SimdOpKind.subI64x2 ||
            SimdOpKind.mulI64x2 ||
            SimdOpKind.eqI64x2 ||
            SimdOpKind.neI64x2 ||
            SimdOpKind.ltSI64x2 ||
            SimdOpKind.gtSI64x2 ||
            SimdOpKind.leSI64x2 ||
            SimdOpKind.geSI64x2 ||
            SimdOpKind.shlI8x16 ||
            SimdOpKind.shrSI8x16 ||
            SimdOpKind.shrUI8x16 ||
            SimdOpKind.shlI16x8 ||
            SimdOpKind.shrSI16x8 ||
            SimdOpKind.shrUI16x8 ||
            SimdOpKind.shlI32x4 ||
            SimdOpKind.shrSI32x4 ||
            SimdOpKind.shrUI32x4 ||
            SimdOpKind.shlI64x2 ||
            SimdOpKind.shrSI64x2 ||
            SimdOpKind.shrUI64x2 ||
            SimdOpKind.extaddPairwiseI16x8S ||
            SimdOpKind.extaddPairwiseI16x8U ||
            SimdOpKind.dotI16x8S ||
            SimdOpKind.extmulLowI16x8S ||
            SimdOpKind.extmulHighI16x8S ||
            SimdOpKind.extmulLowI16x8U ||
            SimdOpKind.extmulHighI16x8U ||
            SimdOpKind.addI8x16 ||
            SimdOpKind.subI8x16 ||
            SimdOpKind.negI8x16 ||
            SimdOpKind.addI16x8 ||
            SimdOpKind.subI16x8 ||
            SimdOpKind.mulI16x8 ||
            SimdOpKind.negI16x8 ||
            SimdOpKind.q15mulrSatI16x8S ||
            SimdOpKind.swizzle ||
            SimdOpKind.absF32x4 ||
            SimdOpKind.mulF32x4 ||
            SimdOpKind.minF32x4 ||
            SimdOpKind.maxF32x4 ||
            SimdOpKind.pminF32x4 ||
            SimdOpKind.pmaxF32x4 ||
            SimdOpKind.negF32x4 ||
            SimdOpKind.sqrtF32x4 ||
            SimdOpKind.addF32x4 ||
            SimdOpKind.subF32x4 ||
            SimdOpKind.divF32x4 ||
            SimdOpKind.eqF32x4 ||
            SimdOpKind.neF32x4 ||
            SimdOpKind.ltF32x4 ||
            SimdOpKind.gtF32x4 ||
            SimdOpKind.leF32x4 ||
            SimdOpKind.geF32x4 ||
            SimdOpKind.truncSatF32x4S ||
            SimdOpKind.truncSatF32x4U ||
            SimdOpKind.convertI32x4S ||
            SimdOpKind.convertI32x4U ||
            SimdOpKind.extmulLowI64x2S ||
            SimdOpKind.extmulHighI64x2S ||
            SimdOpKind.extmulLowI64x2U ||
            SimdOpKind.extmulHighI64x2U ||
            SimdOpKind.truncSatF64x2SZero ||
            SimdOpKind.truncSatF64x2UZero ||
            SimdOpKind.extendLowI8x16S ||
            SimdOpKind.extendHighI8x16S ||
            SimdOpKind.extendLowI8x16U ||
            SimdOpKind.extendHighI8x16U ||
            SimdOpKind.extendLowI16x8S ||
            SimdOpKind.extendHighI16x8S ||
            SimdOpKind.extendLowI16x8U ||
            SimdOpKind.extendHighI16x8U ||
            SimdOpKind.extendLowI32x4S ||
            SimdOpKind.extendHighI32x4S ||
            SimdOpKind.extendLowI32x4U ||
            SimdOpKind.extendHighI32x4U ||
            SimdOpKind.narrowI16x8S ||
            SimdOpKind.narrowI16x8U ||
            SimdOpKind.narrowI32x4S ||
            SimdOpKind.narrowI32x4U ||
            SimdOpKind.demoteF64x2Zero ||
            SimdOpKind.promoteLowF32x4 ||
            SimdOpKind.convertLowI32x4S ||
            SimdOpKind.convertLowI32x4U ||
            SimdOpKind.negF64x2 ||
            SimdOpKind.sqrtF64x2 ||
            SimdOpKind.addF64x2 ||
            SimdOpKind.subF64x2 ||
            SimdOpKind.mulF64x2 ||
            SimdOpKind.divF64x2 ||
            SimdOpKind.eqF64x2 ||
            SimdOpKind.neF64x2 ||
            SimdOpKind.ltF64x2 ||
            SimdOpKind.gtF64x2 ||
            SimdOpKind.leF64x2 ||
            SimdOpKind.geF64x2 ||
            SimdOpKind.addSatI8x16S ||
            SimdOpKind.addSatI8x16U ||
            SimdOpKind.subSatI8x16S ||
            SimdOpKind.subSatI8x16U ||
            SimdOpKind.addSatI16x8S ||
            SimdOpKind.addSatI16x8U ||
            SimdOpKind.subSatI16x8S ||
            SimdOpKind.subSatI16x8U ||
            SimdOpKind.absF64x2 ||
            SimdOpKind.minF64x2 ||
            SimdOpKind.maxF64x2 ||
            SimdOpKind.pminF64x2 ||
            SimdOpKind.pmaxF64x2 ||
            SimdOpKind.ceilF32x4 ||
            SimdOpKind.floorF32x4 ||
            SimdOpKind.truncF32x4 ||
            SimdOpKind.nearestF32x4 ||
            SimdOpKind.ceilF64x2 ||
            SimdOpKind.floorF64x2 ||
            SimdOpKind.truncF64x2 ||
            SimdOpKind.nearestF64x2 ||
            SimdOpKind.relaxedSwizzle ||
            SimdOpKind.relaxedQ15mulrI16x8S ||
            SimdOpKind.relaxedMinF32x4 ||
            SimdOpKind.relaxedMaxF32x4 ||
            SimdOpKind.relaxedMinF64x2 ||
            SimdOpKind.relaxedMaxF64x2 ||
            SimdOpKind.relaxedLaneselectI8x16 ||
            SimdOpKind.relaxedLaneselectI16x8 ||
            SimdOpKind.relaxedLaneselectI32x4 ||
            SimdOpKind.relaxedLaneselectI64x2 ||
            SimdOpKind.relaxedMaddF32x4 ||
            SimdOpKind.relaxedNmaddF32x4 ||
            SimdOpKind.relaxedMaddF64x2 ||
            SimdOpKind.relaxedNmaddF64x2 ||
            SimdOpKind.relaxedDotI8x16I7x16S ||
            SimdOpKind.relaxedDotI8x16I7x16AddS:
        _encodeInstrList(args, icx, out);
        out.add(0xfd);
        out.addAll(encodeUnsigned(simdOp.subOpcode));
        return;
    }
  }
  final info = getOpcodeByName(name);
  if (info == null) throw UnknownInstruction(pos, name);
  switch (name) {
    case 'local.get':
    case 'local.set':
    case 'local.tee':
      if (args.isEmpty) throw const UnexpectedEof();
      final idxExpr = args.first;
      _encodeInstrList(args.sublist(1), icx, out);
      out.add(info.opcode);
      final idx = icx.resolveLocal(idxExpr);
      out.addAll(encodeUnsigned(idx));
      return;
    case 'global.get':
    case 'global.set':
      if (args.isEmpty) throw const UnexpectedEof();
      final idxExpr = args.first;
      _encodeInstrList(args.sublist(1), icx, out);
      out.add(info.opcode);
      final idx = _resolveIdx(icx.module.globalNames, idxExpr, 'global');
      out.addAll(encodeUnsigned(idx));
      return;
    case 'table.get':
    case 'table.set':
      // The table-index immediate is optional (defaults to 0); an
      // explicit index is always a bare atom, operands always lists.
      final int idx;
      final List<SExpr> operands;
      if (args.isNotEmpty && args.first is SExprAtom) {
        idx = _resolveIdx(icx.module.tableNames, args.first, 'table');
        operands = args.sublist(1);
      } else {
        idx = 0;
        operands = args;
      }
      _encodeInstrList(operands, icx, out);
      out.add(info.opcode);
      out.addAll(encodeUnsigned(idx));
      return;
    case 'ref.func':
      if (args.isEmpty) throw const UnexpectedEof();
      final idxExpr = args.first;
      _encodeInstrList(args.sublist(1), icx, out);
      out.add(info.opcode);
      final idx = _resolveIdx(icx.module.funcNames, idxExpr, 'func');
      out.addAll(encodeUnsigned(idx));
      return;
    case 'call':
    case 'return_call':
      if (args.isEmpty) throw const UnexpectedEof();
      final idxExpr = args.first;
      _encodeInstrList(args.sublist(1), icx, out);
      out.add(info.opcode);
      final idx = _resolveIdx(icx.module.funcNames, idxExpr, 'func');
      out.addAll(encodeUnsigned(idx));
      return;
    case 'call_ref':
    case 'return_call_ref':
      if (args.isEmpty) throw const UnexpectedEof();
      final idxExpr = args.first;
      _encodeInstrList(args.sublist(1), icx, out);
      out.add(info.opcode);
      final idx = _resolveIdx(icx.module.typeNames, idxExpr, 'type');
      out.addAll(encodeUnsigned(idx));
      return;
    case 'throw':
      if (args.isEmpty) throw const UnexpectedEof();
      final idxExpr = args.first;
      _encodeInstrList(args.sublist(1), icx, out);
      out.add(info.opcode);
      final idx = _resolveIdx(icx.module.tagNames, idxExpr, 'tag');
      out.addAll(encodeUnsigned(idx));
      return;
    case 'call_indirect':
    case 'return_call_indirect':
      // Optional leading table token: any bare atom before the
      // type/param/result fields.
      final hasTableToken = args.isNotEmpty && args.first is SExprAtom;
      final tableIdx = hasTableToken
          ? _resolveIdx(icx.module.tableNames, args[0], 'table')
          : 0;
      final sigStart = hasTableToken ? 1 : 0;
      SExpr? typeForm;
      for (final a in args.sublist(sigStart)) {
        if (a.isKeywordList('type')) {
          typeForm = a;
          break;
        }
      }
      var operandStart = sigStart;
      while (operandStart < args.length &&
          _isTypeOrParamOrResult(args[operandStart])) {
        operandStart += 1;
      }
      _encodeInstrList(args.sublist(operandStart), icx, out);
      out.add(info.opcode);
      final int typeIdx;
      if (typeForm != null) {
        typeIdx = _resolveIdx(
            icx.module.typeNames, expectGet(typeForm.asList()!, 1), 'type');
      } else {
        final ty = _parseFuncSignature(args.sublist(sigStart, operandStart),
            icx.module.typeNames, icx.module.module);
        typeIdx = _dedupType(icx.module.module, ty);
      }
      out.addAll(encodeUnsigned(typeIdx));
      out.addAll(encodeUnsigned(tableIdx));
      return;
    case 'br':
    case 'br_if':
      if (args.isEmpty) throw const UnexpectedEof();
      final labelExpr = args.first;
      _encodeInstrList(args.sublist(1), icx, out);
      out.add(info.opcode);
      final depth = icx.resolveLabel(labelExpr);
      out.addAll(encodeUnsigned(depth));
      return;
    case 'br_table':
      // Labels first (bare atoms), then an optional folded index
      // operand last.
      var labelEnd = 0;
      while (labelEnd < args.length && args[labelEnd] is SExprAtom) {
        labelEnd += 1;
      }
      final labels = args.sublist(0, labelEnd);
      if (labels.isEmpty) throw const UnexpectedEof();
      _encodeInstrList(args.sublist(labelEnd), icx, out);
      out.add(info.opcode);
      out.addAll(encodeUnsigned(labels.length - 1));
      for (final l in labels) {
        final depth = icx.resolveLabel(l);
        out.addAll(encodeUnsigned(depth));
      }
      return;
    case 'i32.load':
    case 'i64.load':
    case 'f32.load':
    case 'f64.load':
    case 'i32.load8_s':
    case 'i32.load8_u':
    case 'i32.load16_s':
    case 'i32.load16_u':
    case 'i64.load8_s':
    case 'i64.load8_u':
    case 'i64.load16_s':
    case 'i64.load16_u':
    case 'i64.load32_s':
    case 'i64.load32_u':
    case 'i32.store':
    case 'i64.store':
    case 'f32.store':
    case 'f64.store':
    case 'i32.store8':
    case 'i32.store16':
    case 'i64.store8':
    case 'i64.store16':
    case 'i64.store32':
      return _encodeMemopFlat(info.opcode, args, icx, out);
    case 'memory.size':
    case 'memory.grow':
      // Optional leading memory-index token (any bare atom).
      final int memidx;
      final List<SExpr> operands;
      if (args.isNotEmpty && args.first is SExprAtom) {
        memidx = _resolveIdx(icx.module.memoryNames, args.first, 'memory');
        operands = args.sublist(1);
      } else {
        memidx = 0;
        operands = args;
      }
      _encodeInstrList(operands, icx, out);
      out.add(info.opcode);
      out.addAll(encodeUnsigned(memidx));
      return;
    case 'i32.const':
      final imm =
          args.isEmpty ? const <SExpr>[] : args.sublist(args.length - 1);
      final (text, tpos) = _literalText(imm.isEmpty ? null : imm.first, pos);
      final v = parseI32(text, tpos);
      out.add(info.opcode);
      out.addAll(encodeSigned(v));
      return;
    case 'i64.const':
      final (text, tpos) = _literalText(args.isEmpty ? null : args.first, pos);
      final v = parseI64(text, tpos);
      out.add(info.opcode);
      out.addAll(encodeSigned(v));
      return;
    case 'f32.const':
      final (text, tpos) = _literalText(args.isEmpty ? null : args.first, pos);
      final bits = parseF32Bits(text, tpos);
      out.add(info.opcode);
      out.add(bits & 0xff);
      out.add((bits >> 8) & 0xff);
      out.add((bits >> 16) & 0xff);
      out.add((bits >> 24) & 0xff);
      return;
    case 'f64.const':
      final (text, tpos) = _literalText(args.isEmpty ? null : args.first, pos);
      final bits = parseF64Bits(text, tpos).toUnsigned(64);
      out.add(info.opcode);
      for (var i = 0; i < 8; i++) {
        out.add((bits >> (8 * i)) & 0xff);
      }
      return;
    case 'return':
    case 'unreachable':
    case 'nop':
    case 'drop':
      _encodeInstrList(args, icx, out);
      out.add(info.opcode);
      return;
    case 'select':
      return _encodeSelectFolded(args, info, icx, out);
    default:
      // Every other opcode: recurse into folded operands, then the
      // bare opcode byte.
      _encodeInstrList(args, icx, out);
      out.add(info.opcode);
      return;
  }
}

/// Encode a folded `block`/`loop`/`if`/`try_table`.
void _encodeStructuredInstr(
    String name, List<SExpr> args, int pos, InstrCtx icx, List<int> out) {
  final opcode = getOpcodeByName(name)!.opcode;
  var i = 0;
  String? labelName;
  if (args.isNotEmpty &&
      args.first is SExprAtom &&
      (args.first as SExprAtom).value.startsWith(r'$')) {
    labelName = (args.first as SExprAtom).value;
    i += 1;
  }
  final (blocktypeByte, consumed) = _encodeBlocktype(args.sublist(i), icx);
  i += consumed;

  if (name == 'try_table') {
    final (catchBytes, catchCount, catchConsumed) =
        _parseTryTableCatches(args.sublist(i), icx);
    final bodyStart = i + catchConsumed;
    out.add(opcode);
    out.addAll(blocktypeByte);
    out.addAll(encodeUnsigned(catchCount));
    out.addAll(catchBytes);
    icx.labels.add(labelName);
    final body = args.sublist(bodyStart);
    var endPos = body.length;
    for (var j = 0; j < body.length; j++) {
      if (body[j] is SExprAtom && (body[j] as SExprAtom).value == 'end') {
        endPos = j;
        break;
      }
    }
    _encodeInstrList(body.sublist(0, endPos), icx, out);
    icx.labels.removeLast();
    out.add(0x0b);
    return;
  }

  if (name == 'if') {
    // Leading non-block operands are the condition.
    int? thenStart;
    for (var j = i; j < args.length; j++) {
      if (args[j].isKeywordList('then')) {
        thenStart = j;
        break;
      }
    }
    final condEnd = thenStart ?? args.length;
    _encodeInstrList(args.sublist(i, condEnd), icx, out);
    out.add(opcode);
    out.addAll(blocktypeByte);
    icx.labels.add(labelName);
    if (thenStart != null) {
      final thenItems = args[thenStart].asList()!;
      _encodeInstrList(thenItems.sublist(1), icx, out);
      if (thenStart + 1 < args.length &&
          args[thenStart + 1].isKeywordList('else')) {
        out.add(0x05); // else
        final elseItems = args[thenStart + 1].asList()!;
        _encodeInstrList(elseItems.sublist(1), icx, out);
      }
    } else {
      // Flat `if ... else ... end` at this level.
      final body = args.sublist(i);
      int? elsePos;
      var endPos = body.length;
      for (var j = 0; j < body.length; j++) {
        if (body[j] is SExprAtom) {
          final v = (body[j] as SExprAtom).value;
          if (v == 'else' && elsePos == null) elsePos = j;
          if (v == 'end') {
            endPos = j;
            break;
          }
        }
      }
      if (elsePos != null && elsePos < endPos) {
        _encodeInstrList(body.sublist(0, elsePos), icx, out);
        out.add(0x05);
        _encodeInstrList(body.sublist(elsePos + 1, endPos), icx, out);
      } else {
        _encodeInstrList(body.sublist(0, endPos), icx, out);
      }
    }
    icx.labels.removeLast();
    out.add(0x0b);
    return;
  }

  // block / loop.
  out.add(opcode);
  out.addAll(blocktypeByte);
  icx.labels.add(labelName);
  final body = args.sublist(i);
  var endPos = body.length;
  for (var j = 0; j < body.length; j++) {
    if (body[j] is SExprAtom && (body[j] as SExprAtom).value == 'end') {
      endPos = j;
      break;
    }
  }
  _encodeInstrList(body.sublist(0, endPos), icx, out);
  icx.labels.removeLast();
  out.add(0x0b);
}

/// Encode a flat `block`/`loop`/`if ... end` whose body is a run of
/// bare stream elements terminated by a matching `end` atom at this
/// same level. Returns elements of [following] consumed.
int _encodeStreamStructuredInstr(
    String name, List<SExpr> following, int pos, InstrCtx icx, List<int> out) {
  final opcode = getOpcodeByName(name)!.opcode;
  var i = 0;
  String? labelName;
  if (following.isNotEmpty &&
      following.first is SExprAtom &&
      (following.first as SExprAtom).value.startsWith(r'$')) {
    labelName = (following.first as SExprAtom).value;
    i += 1;
  }
  final (blocktypeByte, consumed) = _encodeBlocktype(following.sublist(i), icx);
  i += consumed;

  if (name == 'try_table') {
    final (catchBytes, catchCount, catchConsumed) =
        _parseTryTableCatches(following.sublist(i), icx);
    i += catchConsumed;
    out.add(opcode);
    out.addAll(blocktypeByte);
    out.addAll(encodeUnsigned(catchCount));
    out.addAll(catchBytes);
    icx.labels.add(labelName);
    while (true) {
      if (i >= following.length) throw const UnexpectedEof();
      final e = following[i];
      if (e is SExprAtom && e.value == 'end') {
        i += 1;
        break;
      }
      i = _encodeOne(following, i, icx, out);
    }
    icx.labels.removeLast();
    out.add(0x0b);
    return i;
  }

  out.add(opcode);
  out.addAll(blocktypeByte);
  icx.labels.add(labelName);

  if (name == 'if') {
    while (true) {
      if (i >= following.length) throw const UnexpectedEof();
      final e = following[i];
      if (e is SExprAtom && e.value == 'else') {
        i += 1;
        out.add(0x05);
        while (true) {
          if (i >= following.length) throw const UnexpectedEof();
          final e2 = following[i];
          if (e2 is SExprAtom && e2.value == 'end') {
            i += 1;
            break;
          }
          i = _encodeOne(following, i, icx, out);
        }
        break;
      }
      if (e is SExprAtom && e.value == 'end') {
        i += 1;
        break;
      }
      i = _encodeOne(following, i, icx, out);
    }
  } else {
    while (true) {
      if (i >= following.length) throw const UnexpectedEof();
      final e = following[i];
      if (e is SExprAtom && e.value == 'end') {
        i += 1;
        break;
      }
      i = _encodeOne(following, i, icx, out);
    }
  }

  icx.labels.removeLast();
  out.add(0x0b);
  return i;
}

/// Encode `exprs[i]` (plus following elements for flat immediates).
/// Returns the index just past what was consumed. The single point
/// every instruction form funnels through — and the one place the
/// depth guard lives.
int _encodeOne(List<SExpr> exprs, int i, InstrCtx icx, List<int> out) {
  icx.enterBlock(exprs[i].pos);
  final result = _encodeOneInner(exprs, i, icx, out);
  icx.exitBlock();
  return result;
}

int _encodeOneInner(List<SExpr> exprs, int i, InstrCtx icx, List<int> out) {
  final e = exprs[i];
  final items = e.asList();
  if (items != null) {
    final name = items.isEmpty ? null : items.first.asAtom();
    if (name == null) {
      throw UnexpectedToken(e.pos, '', 'an instruction name');
    }
    final rest = items.sublist(1);
    if (name == 'block' ||
        name == 'loop' ||
        name == 'if' ||
        name == 'try_table') {
      _encodeStructuredInstr(name, rest, e.pos, icx, out);
    } else {
      _encodeFlatInstr(name, rest, e.pos, icx, out);
    }
    return i + 1;
  }
  if (e is SExprAtom) {
    if (e.value == 'block' ||
        e.value == 'loop' ||
        e.value == 'if' ||
        e.value == 'try_table') {
      final consumed = _encodeStreamStructuredInstr(
          e.value, exprs.sublist(i + 1), e.pos, icx, out);
      return i + 1 + consumed;
    }
    final consumed =
        _encodeStreamInstr(e.value, exprs.sublist(i + 1), e.pos, icx, out);
    return i + 1 + consumed;
  }
  throw UnexpectedToken(e.pos, 'string', 'an instruction');
}

/// Encode a flat list of instruction forms in order.
void _encodeInstrList(List<SExpr> exprs, InstrCtx icx, List<int> out) {
  var i = 0;
  while (i < exprs.length) {
    i = _encodeOne(exprs, i, icx, out);
  }
}
