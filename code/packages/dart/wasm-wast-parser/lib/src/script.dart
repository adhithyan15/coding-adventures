/// `.wast` script directives: `(module ...)`, `(register ...)`, actions,
/// and every `assert_*` form.
library;

import 'dart:convert';
import 'dart:typed_data';

import 'package:coding_adventures_wasm_module_parser/wasm_module_parser.dart';
import 'package:coding_adventures_wasm_types/wasm_types.dart';

import 'errors.dart';
import 'module.dart';
import 'numeric.dart';
import 'sexpr.dart';

/// An action inside an assertion: invoking an export or reading a global.
sealed class Action {
  const Action();
}

final class ActionInvoke extends Action {
  const ActionInvoke({this.module, required this.name, required this.args});
  final String? module;
  final String name;
  final List<ConstValue> args;

  @override
  bool operator ==(Object other) =>
      other is ActionInvoke &&
      other.module == module &&
      other.name == name &&
      _constListEquals(other.args, args);

  @override
  int get hashCode => Object.hash(module, name, Object.hashAll(args));
}

final class ActionGet extends Action {
  const ActionGet({this.module, required this.name});
  final String? module;
  final String name;

  @override
  bool operator ==(Object other) =>
      other is ActionGet && other.module == module && other.name == name;

  @override
  int get hashCode => Object.hash(module, name);
}

bool _constListEquals(List<ConstValue> a, List<ConstValue> b) {
  if (identical(a, b)) return true;
  if (a.length != b.length) return false;
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) return false;
  }
  return true;
}

/// A concrete constant value — either a literal argument to `invoke`, or
/// an exact expected result in `assert_return`.
sealed class ConstValue {
  const ConstValue();
}

final class ConstValueI32 extends ConstValue {
  const ConstValueI32(this.value);
  final int value;
  @override
  bool operator ==(Object other) =>
      other is ConstValueI32 && other.value == value;
  @override
  int get hashCode => Object.hash('i32', value);
}

final class ConstValueI64 extends ConstValue {
  const ConstValueI64(this.value);
  final int value;
  @override
  bool operator ==(Object other) =>
      other is ConstValueI64 && other.value == value;
  @override
  int get hashCode => Object.hash('i64', value);
}

/// Stored as raw bits, not `double` — `PartialEq` on floats is the wrong
/// notion of equality for conformance grading (NaN != NaN, but two NaNs
/// with the same bit pattern ARE the same test outcome).
final class ConstValueF32Bits extends ConstValue {
  const ConstValueF32Bits(this.bits);
  final int bits;
  @override
  bool operator ==(Object other) =>
      other is ConstValueF32Bits && other.bits == bits;
  @override
  int get hashCode => Object.hash('f32', bits);
}

final class ConstValueF64Bits extends ConstValue {
  const ConstValueF64Bits(this.bits);
  final int bits;
  @override
  bool operator ==(Object other) =>
      other is ConstValueF64Bits && other.bits == bits;
  @override
  int get hashCode => Object.hash('f64', bits);
}

/// A reference value: `null` for an exact `(ref.null func)` /
/// `(ref.null extern)` literal, `Some(n)` for a `(ref.extern n)`
/// literal.
final class ConstValueRef extends ConstValue {
  const ConstValueRef(this.externIndex);
  final int? externIndex;
  @override
  bool operator ==(Object other) =>
      other is ConstValueRef && other.externIndex == externIndex;
  @override
  int get hashCode => Object.hash('ref', externIndex);
}

/// A `v128.const` literal's raw 16 bytes, already packed by
/// [parseV128Const] regardless of which of the 6 text shapes wrote them.
final class ConstValueV128 extends ConstValue {
  const ConstValueV128(this.bytes);
  final Uint8List bytes;
  @override
  bool operator ==(Object other) =>
      other is ConstValueV128 && _bytesEqual(other.bytes, bytes);
  @override
  int get hashCode => Object.hashAll(bytes);
}

bool _bytesEqual(List<int> a, List<int> b) {
  if (identical(a, b)) return true;
  if (a.length != b.length) return false;
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) return false;
  }
  return true;
}

/// One `f32` lane of a `v128.const f32x4` expected value — either an
/// exact bit pattern, or a NaN *class*.
sealed class F32LaneExpected {
  const F32LaneExpected();
}

final class F32LaneExact extends F32LaneExpected {
  const F32LaneExact(this.bits);
  final int bits;
  @override
  bool operator ==(Object other) => other is F32LaneExact && other.bits == bits;
  @override
  int get hashCode => Object.hash('exact32', bits);
}

final class F32LaneNanCanonical extends F32LaneExpected {
  const F32LaneNanCanonical();
  @override
  bool operator ==(Object other) => other is F32LaneNanCanonical;
  @override
  int get hashCode => 3201;
}

final class F32LaneNanArithmetic extends F32LaneExpected {
  const F32LaneNanArithmetic();
  @override
  bool operator ==(Object other) => other is F32LaneNanArithmetic;
  @override
  int get hashCode => 3202;
}

/// The `f64`-lane counterpart of [F32LaneExpected].
sealed class F64LaneExpected {
  const F64LaneExpected();
}

final class F64LaneExact extends F64LaneExpected {
  const F64LaneExact(this.bits);
  final int bits;
  @override
  bool operator ==(Object other) => other is F64LaneExact && other.bits == bits;
  @override
  int get hashCode => Object.hash('exact64', bits);
}

final class F64LaneNanCanonical extends F64LaneExpected {
  const F64LaneNanCanonical();
  @override
  bool operator ==(Object other) => other is F64LaneNanCanonical;
  @override
  int get hashCode => 6401;
}

final class F64LaneNanArithmetic extends F64LaneExpected {
  const F64LaneNanArithmetic();
  @override
  bool operator ==(Object other) => other is F64LaneNanArithmetic;
  @override
  int get hashCode => 6402;
}

/// One expected result slot in `assert_return`.
sealed class Expected {
  const Expected();
}

final class ExpectedValue extends Expected {
  const ExpectedValue(this.value);
  final ConstValue value;
  @override
  bool operator ==(Object other) =>
      other is ExpectedValue && other.value == value;
  @override
  int get hashCode => Object.hash('value', value);
}

final class ExpectedNanCanonicalF32 extends Expected {
  const ExpectedNanCanonicalF32();
  @override
  bool operator ==(Object other) => other is ExpectedNanCanonicalF32;
  @override
  int get hashCode => 101;
}

final class ExpectedNanArithmeticF32 extends Expected {
  const ExpectedNanArithmeticF32();
  @override
  bool operator ==(Object other) => other is ExpectedNanArithmeticF32;
  @override
  int get hashCode => 102;
}

final class ExpectedNanCanonicalF64 extends Expected {
  const ExpectedNanCanonicalF64();
  @override
  bool operator ==(Object other) => other is ExpectedNanCanonicalF64;
  @override
  int get hashCode => 103;
}

final class ExpectedNanArithmeticF64 extends Expected {
  const ExpectedNanArithmeticF64();
  @override
  bool operator ==(Object other) => other is ExpectedNanArithmeticF64;
  @override
  int get hashCode => 104;
}

/// `(v128.const f32x4 ...)` expected value with AT LEAST ONE NaN-class
/// lane (all-exact literals still use the plain byte-exact path).
final class ExpectedV128F32x4 extends Expected {
  const ExpectedV128F32x4(this.lanes);
  final List<F32LaneExpected> lanes;
  @override
  bool operator ==(Object other) =>
      other is ExpectedV128F32x4 && _listEquals(other.lanes, lanes);
  @override
  int get hashCode => Object.hashAll(lanes);
}

/// The 2-lane `f64x2` counterpart of [ExpectedV128F32x4].
final class ExpectedV128F64x2 extends Expected {
  const ExpectedV128F64x2(this.lanes);
  final List<F64LaneExpected> lanes;
  @override
  bool operator ==(Object other) =>
      other is ExpectedV128F64x2 && _listEquals(other.lanes, lanes);
  @override
  int get hashCode => Object.hashAll(lanes);
}

/// Bare `(ref.null)` — matches the null reference of ANY type.
final class ExpectedRefNullAny extends Expected {
  const ExpectedRefNullAny();
  @override
  bool operator ==(Object other) => other is ExpectedRefNullAny;
  @override
  int get hashCode => 105;
}

/// Bare `(ref.func)` — matches ANY non-null `funcref`.
final class ExpectedRefFuncAny extends Expected {
  const ExpectedRefFuncAny();
  @override
  bool operator ==(Object other) => other is ExpectedRefFuncAny;
  @override
  int get hashCode => 106;
}

/// Bare `(ref.i31)` — matches ANY `i31ref`.
final class ExpectedRefI31Any extends Expected {
  const ExpectedRefI31Any();
  @override
  bool operator ==(Object other) => other is ExpectedRefI31Any;
  @override
  int get hashCode => 107;
}

/// Bare `(ref.array)` — matches SOME non-null array reference.
final class ExpectedRefArrayAny extends Expected {
  const ExpectedRefArrayAny();
  @override
  bool operator ==(Object other) => other is ExpectedRefArrayAny;
  @override
  int get hashCode => 108;
}

/// Bare `(ref.struct)` — matches SOME non-null struct reference.
final class ExpectedRefStructAny extends Expected {
  const ExpectedRefStructAny();
  @override
  bool operator ==(Object other) => other is ExpectedRefStructAny;
  @override
  int get hashCode => 109;
}

/// Bare `(ref.eq)` — matches anything `eqref` can hold.
final class ExpectedRefEqAny extends Expected {
  const ExpectedRefEqAny();
  @override
  bool operator ==(Object other) => other is ExpectedRefEqAny;
  @override
  int get hashCode => 110;
}

/// `(either A B ...)` — the actual result must match one alternative.
/// N children fold into a right-leaning chain of nested binary Eithers.
final class ExpectedEither extends Expected {
  const ExpectedEither(this.first, this.second);
  final Expected first;
  final Expected second;
  @override
  bool operator ==(Object other) =>
      other is ExpectedEither && other.first == first && other.second == second;
  @override
  int get hashCode => Object.hash(first, second);
}

bool _listEquals<T>(List<T> a, List<T> b) {
  if (identical(a, b)) return true;
  if (a.length != b.length) return false;
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) return false;
  }
  return true;
}

/// The three ways a script can embed a module for `assert_invalid` /
/// `assert_malformed` / `assert_unlinkable` — captured RAW, not built.
sealed class ModuleSource {
  const ModuleSource();
}

/// The original `(module ...)` S-expression (shared reference; SExpr
/// trees are treated as immutable throughout this package).
final class ModuleSourceText extends ModuleSource {
  const ModuleSourceText(this.expr);
  final SExpr expr;
  @override
  bool operator ==(Object other) =>
      other is ModuleSourceText && other.expr == expr;
  @override
  int get hashCode => expr.hashCode;
}

final class ModuleSourceBinary extends ModuleSource {
  const ModuleSourceBinary(this.bytes);
  final Uint8List bytes;
  @override
  bool operator ==(Object other) =>
      other is ModuleSourceBinary && _bytesEqual(other.bytes, bytes);
  @override
  int get hashCode => Object.hashAll(bytes);
}

final class ModuleSourceQuote extends ModuleSource {
  const ModuleSourceQuote(this.bytes);
  final Uint8List bytes;
  @override
  bool operator ==(Object other) =>
      other is ModuleSourceQuote && _bytesEqual(other.bytes, bytes);
  @override
  int get hashCode => Object.hashAll(bytes);
}

/// The outcome of eagerly building a `(module ...)` directive: either
/// a usable [WasmModule] or the captured build-failure message (which
/// does NOT abort parsing the rest of the script).
sealed class ModuleBuildResult {
  const ModuleBuildResult();
  bool get isOk => this is ModuleBuildOk;
  bool get isErr => this is ModuleBuildErr;
}

final class ModuleBuildOk extends ModuleBuildResult {
  const ModuleBuildOk(this.module);
  final WasmModule module;
}

final class ModuleBuildErr extends ModuleBuildResult {
  const ModuleBuildErr(this.message);
  final String message;
}

sealed class Directive {
  const Directive();
}

final class DirectiveModule extends Directive {
  const DirectiveModule({this.id, required this.result});
  final String? id;
  final ModuleBuildResult result;
}

final class DirectiveModuleDefinition extends Directive {
  const DirectiveModuleDefinition({this.id, required this.result});
  final String? id;
  final ModuleBuildResult result;
}

final class DirectiveModuleInstance extends Directive {
  const DirectiveModuleInstance({this.id, required this.definitionId});
  final String? id;
  final String definitionId;
}

final class DirectiveRegister extends Directive {
  const DirectiveRegister({required this.name, this.moduleName});
  final String name;
  final String? moduleName;

  @override
  bool operator ==(Object other) =>
      other is DirectiveRegister &&
      other.name == name &&
      other.moduleName == moduleName;

  @override
  int get hashCode => Object.hash(name, moduleName);
}

final class DirectiveAction extends Directive {
  const DirectiveAction(this.action);
  final Action action;
}

final class DirectiveAssertReturn extends Directive {
  const DirectiveAssertReturn({required this.action, required this.expected});
  final Action action;
  final List<Expected> expected;
}

final class DirectiveAssertTrap extends Directive {
  const DirectiveAssertTrap({required this.action, required this.message});
  final Action action;
  final String message;
}

final class DirectiveAssertException extends Directive {
  const DirectiveAssertException({required this.action});
  final Action action;
}

final class DirectiveAssertExhaustion extends Directive {
  const DirectiveAssertExhaustion(
      {required this.action, required this.message});
  final Action action;
  final String message;
}

final class DirectiveAssertInvalid extends Directive {
  const DirectiveAssertInvalid({required this.module, required this.message});
  final ModuleSource module;
  final String message;
}

final class DirectiveAssertMalformed extends Directive {
  const DirectiveAssertMalformed({required this.module, required this.message});
  final ModuleSource module;
  final String message;
}

final class DirectiveAssertUnlinkable extends Directive {
  const DirectiveAssertUnlinkable(
      {required this.module, required this.message});
  final ModuleSource module;
  final String message;
}

/// Parses [src] into directives. Only fails as a whole for a genuine
/// tokenizer/S-expression *syntax* error; a well-formed `(module ...)`
/// whose own build fails is captured as a [ModuleBuildErr] instead.
List<Directive> parseScript(String src) {
  final exprs = parseSource(src);
  if (exprs.isNotEmpty && exprs.every(_isBareModuleField)) {
    final synthetic = SExprList([SExprAtom('module', 0), ...exprs], 0);
    String? message;
    WasmModule? module;
    try {
      module = _buildModuleDirective(synthetic);
    } on WastParseError catch (e) {
      message = e.toString();
    }
    return [
      DirectiveModule(
          result:
              module != null ? ModuleBuildOk(module) : ModuleBuildErr(message!))
    ];
  }
  return [for (final e in exprs) _parseDirective(e)];
}

/// Does this top-level item look like a `.wat` module FIELD rather than
/// a script-directive keyword?
bool _isBareModuleField(SExpr e) {
  final head = e.asList()?.firstOrNull?.asAtom();
  return const {
    'type',
    'import',
    'func',
    'table',
    'memory',
    'global',
    'export',
    'start',
    'elem',
    'data',
    'tag'
  }.contains(head);
}

Directive _parseDirective(SExpr e) {
  final items = e.asList();
  if (items == null) {
    throw UnexpectedToken(e.pos, 'atom', 'a top-level script form');
  }
  final head = items.isEmpty ? null : items.first.asAtom();
  if (head == null) {
    throw UnexpectedToken(e.pos, '', 'a directive keyword');
  }
  final second = items.length > 1 ? items[1].asAtom() : null;
  if (head == 'module' && second == 'definition') {
    final third = items.length > 2 ? items[2] : null;
    final String? name;
    final int fieldsStart;
    if (third is SExprAtom && third.value.startsWith(r'$')) {
      name = third.value;
      fieldsStart = 3;
    } else {
      name = null;
      fieldsStart = 2;
    }
    final synthetic = SExprList([
      SExprAtom('module', e.pos),
      if (name != null) SExprAtom(name, e.pos),
      ...items.sublist(fieldsStart)
    ], e.pos);
    return DirectiveModuleDefinition(
        id: name, result: _tryBuildModule(synthetic));
  }
  if (head == 'module' && second == 'instance') {
    final names = <String>[];
    for (final item in items.sublist(2)) {
      final atom = item.asAtom();
      if (atom == null || !atom.startsWith(r'$')) {
        throw UnexpectedToken(e.pos, '', "a \$name after 'module instance'");
      }
      names.add(atom);
    }
    if (names.length == 2) {
      return DirectiveModuleInstance(id: names[0], definitionId: names[1]);
    }
    if (names.length == 1) {
      return DirectiveModuleInstance(definitionId: names[0]);
    }
    throw UnexpectedToken(e.pos, '',
        "'(module instance \$definition)' or '(module instance \$instance \$definition)'");
  }
  switch (head) {
    case 'module':
      return DirectiveModule(
          id: _extractModuleId(e), result: _tryBuildModule(e));
    case 'register':
      final name = _expectStr(expectGet(items, 1));
      final moduleName = items.length > 2 ? items[2].asAtom() : null;
      return DirectiveRegister(name: name, moduleName: moduleName);
    case 'invoke':
    case 'get':
      return DirectiveAction(_parseAction(e));
    case 'assert_return':
      final action = _parseAction(expectGet(items, 1));
      final expected = [
        for (final x in (items.length > 2 ? items.sublist(2) : const <SExpr>[]))
          _parseExpected(x)
      ];
      return DirectiveAssertReturn(action: action, expected: expected);
    case 'assert_trap':
      final (thing, message) = _parseAssertWithMessage(items);
      if (thing is _ActionHeld) {
        return DirectiveAssertTrap(action: thing.action, message: message);
      } else {
        return DirectiveAssertUnlinkable(
            module: (thing as _ModuleHeld).module, message: message);
      }
    case 'assert_exhaustion':
      final action = _parseAction(expectGet(items, 1));
      final message = _expectStr(expectGet(items, 2));
      return DirectiveAssertExhaustion(action: action, message: message);
    case 'assert_exception':
      final action = _parseAction(expectGet(items, 1));
      return DirectiveAssertException(action: action);
    case 'assert_invalid':
      final module = _parseModuleSource(expectGet(items, 1));
      final message = _expectStr(expectGet(items, 2));
      return DirectiveAssertInvalid(module: module, message: message);
    case 'assert_malformed':
      final module = _parseModuleSource(expectGet(items, 1));
      final message = _expectStr(expectGet(items, 2));
      return DirectiveAssertMalformed(module: module, message: message);
    case 'assert_unlinkable':
      final module = _parseModuleSource(expectGet(items, 1));
      final message = _expectStr(expectGet(items, 2));
      return DirectiveAssertUnlinkable(module: module, message: message);
    default:
      throw UnexpectedToken(e.pos, head, 'a known directive');
  }
}

ModuleBuildResult _tryBuildModule(SExpr e) {
  try {
    return ModuleBuildOk(_buildModuleDirective(e));
  } on WastParseError catch (err) {
    return ModuleBuildErr(err.toString());
  }
}

sealed class _AssertThing {
  const _AssertThing();
}

final class _ActionHeld extends _AssertThing {
  const _ActionHeld(this.action);
  final Action action;
}

final class _ModuleHeld extends _AssertThing {
  const _ModuleHeld(this.module);
  final ModuleSource module;
}

/// `assert_trap` takes either `(invoke/get ...)` or a `(module ...)`
/// form (a link-time trap, graded as unlinkable).
(_AssertThing, String) _parseAssertWithMessage(List<SExpr> items) {
  final thing = expectGet(items, 1);
  final message = _expectStr(expectGet(items, 2));
  if (thing.isKeywordList('invoke') || thing.isKeywordList('get')) {
    return (_ActionHeld(_parseAction(thing)), message);
  } else {
    return (_ModuleHeld(_parseModuleSource(thing)), message);
  }
}

Action _parseAction(SExpr e) {
  final items = e.asList();
  if (items == null) {
    throw UnexpectedToken(e.pos, '', 'an action');
  }
  final kind = items.isEmpty ? null : items.first.asAtom();
  if (kind == 'invoke') {
    var i = 1;
    String? module;
    if (i < items.length &&
        items[i] is SExprAtom &&
        (items[i] as SExprAtom).value.startsWith(r'$')) {
      module = (items[i] as SExprAtom).value;
      i += 1;
    }
    final name = _expectStr(expectGet(items, i));
    i += 1;
    final args = [
      for (final a in (i <= items.length ? items.sublist(i) : const <SExpr>[]))
        _parseConstValue(a)
    ];
    return ActionInvoke(module: module, name: name, args: args);
  }
  if (kind == 'get') {
    var i = 1;
    String? module;
    if (i < items.length &&
        items[i] is SExprAtom &&
        (items[i] as SExprAtom).value.startsWith(r'$')) {
      module = (items[i] as SExprAtom).value;
      i += 1;
    }
    final name = _expectStr(expectGet(items, i));
    return ActionGet(module: module, name: name);
  }
  throw UnexpectedToken(e.pos, kind ?? '', "'invoke' or 'get'");
}

/// Parse a `(i32.const 1)`-shaped const expression to a [ConstValue].
ConstValue _parseConstValue(SExpr e) {
  final items = e.asList();
  if (items == null) {
    throw UnexpectedToken(e.pos, '', 'a const expression');
  }
  final head = expectGet(items, 0);
  final kind = head.asAtom() ?? '';
  final pos = head.pos;
  final lit = items.length > 1 ? items[1].asAtom() : null;
  if (lit == null) throw const UnexpectedEof();
  switch (kind) {
    case 'i32.const':
      return ConstValueI32(parseI32(lit, pos));
    case 'i64.const':
      return ConstValueI64(parseI64(lit, pos));
    case 'f32.const':
      return ConstValueF32Bits(parseF32Bits(lit, pos));
    case 'f64.const':
      return ConstValueF64Bits(parseF64Bits(lit, pos));
    case 'v128.const':
      final operands = items.sublist(1);
      final (bytes, consumed) = parseV128Const(operands, pos);
      if (consumed != operands.length) {
        throw UnexpectedToken(
            pos,
            consumed < operands.length
                ? (operands[consumed].asAtom() ?? '')
                : '',
            'no extra v128.const lane literals');
      }
      return ConstValueV128(bytes);
    case 'ref.null':
      switch (lit) {
        case 'func':
        case 'extern':
        case 'any':
        case 'exn':
        case 'none':
        case 'nofunc':
        case 'noextern':
        case 'noexn':
          return const ConstValueRef(null);
        default:
          throw UnexpectedToken(pos, lit,
              'func, extern, any, exn, none, nofunc, noextern, or noexn');
      }
    case 'ref.extern':
      final n = _parseU32Strict(lit, pos);
      if (n == null) {
        throw UnexpectedToken(pos, lit, 'an integer');
      }
      return ConstValueRef(n);
    default:
      throw UnexpectedToken(pos, kind, 'a *.const expression');
  }
}

/// Strict `u32::from_str` (ASCII digits, range-checked), or `null`.
/// (Twin of module.dart's index parser, which reports errors instead.)
int? _parseU32Strict(String s, int pos) {
  if (s.isEmpty) return null;
  var value = 0;
  for (var i = 0; i < s.length; i++) {
    final unit = s.codeUnitAt(i);
    if (unit < 0x30 || unit > 0x39) return null;
    value = value * 10 + (unit - 0x30);
    if (value > 0xffffffff) return null;
  }
  return value;
}

/// Does this lane token denote a NaN *class* (leading `-` stripped)?
bool _laneIsNanClass(String text) {
  final stripped = text.startsWith('-') ? text.substring(1) : text;
  return stripped == 'nan:canonical' || stripped == 'nan:arithmetic';
}

F32LaneExpected _parseF32LaneExpected(String text, int pos) {
  final stripped = text.startsWith('-') ? text.substring(1) : text;
  switch (stripped) {
    case 'nan:canonical':
      return const F32LaneNanCanonical();
    case 'nan:arithmetic':
      return const F32LaneNanArithmetic();
    default:
      return F32LaneExact(parseF32Bits(text, pos));
  }
}

F64LaneExpected _parseF64LaneExpected(String text, int pos) {
  final stripped = text.startsWith('-') ? text.substring(1) : text;
  switch (stripped) {
    case 'nan:canonical':
      return const F64LaneNanCanonical();
    case 'nan:arithmetic':
      return const F64LaneNanArithmetic();
    default:
      return F64LaneExact(parseF64Bits(text, pos));
  }
}

/// Parse `v128.const f32x4`/`f64x2` expected lanes (at least one
/// NaN-class lane, guaranteed by the caller's guard).
Expected _parseV128ExpectedLanes(String shape, List<SExpr> lanes, int pos) {
  if (shape == 'f32x4') {
    if (lanes.length < 4) throw const UnexpectedEof();
    final out = <F32LaneExpected>[];
    for (final lane in lanes.sublist(0, 4)) {
      final text = lane.asAtom();
      if (text == null) {
        throw UnexpectedToken(pos, '', 'a numeric literal');
      }
      out.add(_parseF32LaneExpected(text, lane.pos));
    }
    return ExpectedV128F32x4(out);
  }
  if (shape == 'f64x2') {
    if (lanes.length < 2) throw const UnexpectedEof();
    final out = <F64LaneExpected>[];
    for (final lane in lanes.sublist(0, 2)) {
      final text = lane.asAtom();
      if (text == null) {
        throw UnexpectedToken(pos, '', 'a numeric literal');
      }
      out.add(_parseF64LaneExpected(text, lane.pos));
    }
    return ExpectedV128F64x2(out);
  }
  // Unreachable: the caller only invokes this for f32x4/f64x2 shapes.
  // coverage:ignore-start
  throw StateError('shape already validated as f32x4/f64x2 by the match guard');
  // coverage:ignore-end
}

Expected _parseExpected(SExpr e) {
  final items = e.asList();
  if (items == null) {
    throw UnexpectedToken(e.pos, '', 'an expected result');
  }
  final kind = expectGet(items, 0).asAtom() ?? '';
  final lit = items.length > 1 ? items[1].asAtom() : null;
  if (kind == 'f32.const' && lit == 'nan:canonical') {
    return const ExpectedNanCanonicalF32();
  }
  if (kind == 'f32.const' && lit == 'nan:arithmetic') {
    return const ExpectedNanArithmeticF32();
  }
  if (kind == 'f64.const' && lit == 'nan:canonical') {
    return const ExpectedNanCanonicalF64();
  }
  if (kind == 'f64.const' && lit == 'nan:arithmetic') {
    return const ExpectedNanArithmeticF64();
  }
  if ((kind == 'v128.const') &&
      (lit == 'f32x4' || lit == 'f64x2') &&
      (items.length > 2 ? items.sublist(2) : const <SExpr>[]).any((l) {
        final t = l.asAtom();
        return t != null && _laneIsNanClass(t);
      })) {
    return _parseV128ExpectedLanes(
        lit!, items.length > 2 ? items.sublist(2) : const [], e.pos);
  }
  if (kind == 'ref.null' && lit == null) {
    return const ExpectedRefNullAny();
  }
  if (kind == 'ref.func' && lit == null) {
    return const ExpectedRefFuncAny();
  }
  if (kind == 'ref.i31' && lit == null) {
    return const ExpectedRefI31Any();
  }
  if (kind == 'ref.array' && lit == null) {
    return const ExpectedRefArrayAny();
  }
  if (kind == 'ref.struct' && lit == null) {
    return const ExpectedRefStructAny();
  }
  if (kind == 'ref.eq' && lit == null) {
    return const ExpectedRefEqAny();
  }
  if (kind == 'either') {
    final rest = items.length > 1 ? items.sublist(1) : const <SExpr>[];
    if (rest.isEmpty) throw const UnexpectedEof();
    var acc = _parseExpected(rest.first);
    for (final alt in rest.sublist(1)) {
      acc = ExpectedEither(acc, _parseExpected(alt));
    }
    return acc;
  }
  return ExpectedValue(_parseConstValue(e));
}

/// Build a real [WasmModule] for an eagerly-built `(module ...)`
/// directive (text, quote, or binary source).
WasmModule _buildModuleDirective(SExpr e) {
  final source = _parseModuleSource(e);
  switch (source) {
    case ModuleSourceText(expr: final expr):
      return parseModuleExpr(expr);
    case ModuleSourceQuote(bytes: final bytes):
      String text;
      try {
        text = utf8.decode(bytes, allowMalformed: false);
      } on FormatException {
        throw InvalidUtf8(e.pos);
      }
      return parseModule(text);
    case ModuleSourceBinary(bytes: final bytes):
      try {
        return WasmModuleParser().parse(bytes);
      } on WasmParseException catch (err) {
        throw EmbeddedBinaryModuleError(e.pos, err.toString());
      }
  }
}

/// A `(module $name ...)` directive's own `$name`, if given.
String? _extractModuleId(SExpr e) {
  final items = e.asList();
  if (items == null || items.length < 2) return null;
  final second = items[1];
  if (second is SExprAtom && second.value.startsWith(r'$')) {
    return second.value;
  }
  return null;
}

ModuleSource _parseModuleSource(SExpr e) {
  final items = e.asList();
  if (items == null) {
    throw UnexpectedToken(e.pos, '', 'a module form');
  }
  var i = 1;
  if (i < items.length &&
      items[i] is SExprAtom &&
      (items[i] as SExprAtom).value.startsWith(r'$')) {
    i += 1;
  }
  final tag = i < items.length ? items[i].asAtom() : null;
  if (tag == 'binary') {
    return ModuleSourceBinary(_concatStrings(items.sublist(i + 1)));
  }
  if (tag == 'quote') {
    return ModuleSourceQuote(_concatStrings(items.sublist(i + 1)));
  }
  return ModuleSourceText(e);
}

Uint8List _concatStrings(List<SExpr> items) {
  final out = <int>[];
  for (final it in items) {
    if (it is SExprStr) {
      out.addAll(it.bytes);
    } else {
      throw UnexpectedToken(it.pos, '', 'a string literal');
    }
  }
  return Uint8List.fromList(out);
}

String _expectStr(SExpr e) {
  if (e is SExprStr) {
    try {
      return utf8.decode(e.bytes, allowMalformed: false);
    } on FormatException {
      throw InvalidUtf8(e.pos);
    }
  }
  throw UnexpectedToken(e.pos, '', 'a string literal');
}

extension _FirstOrNullX<T> on List<T> {
  T? get firstOrNull => isEmpty ? null : first;
}
