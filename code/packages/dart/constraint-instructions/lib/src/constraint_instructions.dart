/// The Constraint-VM IR: instructions, programs, and text
/// serialiser/parser.
///
/// Pure-data shape for one constraint-program instruction stream.
/// No solver, no I/O.
library;

import 'dart:convert';

import 'package:coding_adventures_constraint_core/constraint_core.dart' as core;

// ---------------------------------------------------------------------------
// OptionValue
// ---------------------------------------------------------------------------

/// Values carried by the [SetOption] opcode.
sealed class OptionValue {
  const OptionValue();
}

/// Boolean option (`:produce-models`, …).
final class OptionBool extends OptionValue {
  const OptionBool(this.value);

  final bool value;

  @override
  bool operator ==(Object other) => other is OptionBool && other.value == value;

  @override
  int get hashCode => value.hashCode;

  @override
  String toString() => '$value';
}

/// Integer option (`:random-seed`, …).
final class OptionInt extends OptionValue {
  const OptionInt(this.value);

  final int value;

  @override
  bool operator ==(Object other) => other is OptionInt && other.value == value;

  @override
  int get hashCode => value.hashCode;

  @override
  String toString() => '$value';
}

/// String option (`:logic`, …).
final class OptionStr extends OptionValue {
  const OptionStr(this.value);

  final String value;

  @override
  bool operator ==(Object other) => other is OptionStr && other.value == value;

  @override
  int get hashCode => value.hashCode;

  @override
  String toString() => '"${_escapeString(value)}"';
}

// ---------------------------------------------------------------------------
// ConstraintInstr
// ---------------------------------------------------------------------------

/// One constraint-VM instruction (12 opcodes).
///
/// Equality is structural; [hashCode] exists only for Dart's `==`
/// contract — the reference does not hash instructions.
sealed class ConstraintInstr {
  const ConstraintInstr();

  /// The opcode's name as it appears in the text format.
  String mnemonic() {
    if (this is DeclareVar) {
      return 'declare-var';
    }
    if (this is DeclareFn) {
      return 'declare-fn';
    }
    if (this is Assert) {
      return 'assert';
    }
    if (this is CheckSat) {
      return 'check-sat';
    }
    if (this is GetModel) {
      return 'get-model';
    }
    if (this is GetUnsatCore) {
      return 'get-unsat-core';
    }
    if (this is PushScope) {
      return 'push';
    }
    if (this is PopScope) {
      return 'pop';
    }
    if (this is Reset) {
      return 'reset';
    }
    if (this is SetLogic) {
      return 'set-logic';
    }
    if (this is Echo) {
      return 'echo';
    }
    return 'set-option';
  }
}

/// Introduces a variable of the given sort.
final class DeclareVar extends ConstraintInstr {
  const DeclareVar({required this.name, required this.sort});

  /// Variable name (must be unique within scope).
  final String name;

  /// Variable sort.
  final core.Sort sort;

  @override
  bool operator ==(Object other) =>
      other is DeclareVar && other.name == name && other.sort == sort;

  @override
  int get hashCode => Object.hash(name, sort);

  @override
  String toString() => '(declare-var $name ${_writeSort(sort)})';
}

/// Introduces an uninterpreted function symbol.
final class DeclareFn extends ConstraintInstr {
  DeclareFn({
    required this.name,
    required List<core.Sort> argSorts,
    required this.retSort,
  }) : argSorts = List<core.Sort>.of(argSorts);

  /// Function name (must be unique within scope).
  final String name;

  /// Argument sorts in declared order.
  final List<core.Sort> argSorts;

  /// Return sort.
  final core.Sort retSort;

  @override
  bool operator ==(Object other) =>
      other is DeclareFn &&
      other.name == name &&
      _sortsEqual(other.argSorts, argSorts) &&
      other.retSort == retSort;

  @override
  int get hashCode => Object.hash(name, Object.hashAll(argSorts), retSort);

  @override
  String toString() {
    final out = StringBuffer('(declare-fn $name (');
    for (var i = 0; i < argSorts.length; i++) {
      if (i > 0) {
        out.write(' ');
      }
      out.write(_writeSort(argSorts[i]));
    }
    out.write(') ${_writeSort(retSort)})');
    return out.toString();
  }
}

bool _sortsEqual(List<core.Sort> a, List<core.Sort> b) {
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

/// Asserts that [pred] holds. Multiple `Assert`s conjoin.
final class Assert extends ConstraintInstr {
  const Assert({required this.pred});

  /// The predicate to add to the assertion stack.
  final core.Predicate pred;

  @override
  bool operator ==(Object other) => other is Assert && other.pred == pred;

  @override
  int get hashCode => pred.hashCode;

  @override
  String toString() => '(assert ${_writePredicate(pred)})';
}

/// Asks the engine: is the conjunction satisfiable?
final class CheckSat extends ConstraintInstr {
  const CheckSat();

  @override
  bool operator ==(Object other) => other is CheckSat;

  @override
  int get hashCode => 0xc3c5a7;

  @override
  String toString() => '(check-sat)';
}

/// After SAT, extracts the satisfying assignment.
final class GetModel extends ConstraintInstr {
  const GetModel();

  @override
  bool operator ==(Object other) => other is GetModel;

  @override
  int get hashCode => 0x9e7e1;

  @override
  String toString() => '(get-model)';
}

/// After UNSAT, extracts the minimal explaining subset.
final class GetUnsatCore extends ConstraintInstr {
  const GetUnsatCore();

  @override
  bool operator ==(Object other) => other is GetUnsatCore;

  @override
  int get hashCode => 0x9e7c0e;

  @override
  String toString() => '(get-unsat-core)';
}

/// Pushes a new scope; later `Assert`s can be undone by [PopScope].
final class PushScope extends ConstraintInstr {
  const PushScope();

  @override
  bool operator ==(Object other) => other is PushScope;

  @override
  int get hashCode => 0x9e51;

  @override
  String toString() => '(push)';
}

/// Pops the most recent scope. Errors at validation time if
/// unmatched.
final class PopScope extends ConstraintInstr {
  const PopScope();

  @override
  bool operator ==(Object other) => other is PopScope;

  @override
  int get hashCode => 0x9e50;

  @override
  String toString() => '(pop)';
}

/// Clears all assertions. Equivalent to SMT-LIB `(reset)`.
final class Reset extends ConstraintInstr {
  const Reset();

  @override
  bool operator ==(Object other) => other is Reset;

  @override
  int get hashCode => 0xe5e7;

  @override
  String toString() => '(reset)';
}

/// Declares which theory family the program uses.
final class SetLogic extends ConstraintInstr {
  const SetLogic({required this.logic});

  /// The active logic family.
  final core.Logic logic;

  @override
  bool operator ==(Object other) => other is SetLogic && other.logic == logic;

  @override
  int get hashCode => logic.hashCode;

  @override
  String toString() => '(set-logic $logic)';
}

/// Prints a diagnostic to the trace channel.
final class Echo extends ConstraintInstr {
  const Echo({required this.msg});

  /// Diagnostic message.
  final String msg;

  @override
  bool operator ==(Object other) => other is Echo && other.msg == msg;

  @override
  int get hashCode => msg.hashCode;

  @override
  String toString() => '(echo "${_escapeString(msg)}")';
}

/// Tunes solver behaviour: timeout, random seed, etc.
final class SetOption extends ConstraintInstr {
  const SetOption({required this.key, required this.value});

  /// Option key (stored verbatim).
  ///
  /// Mirrors the reference, which also skips identifier validation for
  /// `SetOption` (`check_instr_identifiers` has an explicit empty arm).
  /// The key is emitted as a bare atom, so a key containing
  /// whitespace or parens produces text that does not re-parse to the
  /// same program. Callers must only use trusted keys (e.g. option
  /// names like `:produce-models`) or validate with the same
  /// identifier rule as names; see `trust_boundary_test.dart`.
  final String key;

  /// Option value.
  final OptionValue value;

  @override
  bool operator ==(Object other) =>
      other is SetOption && other.key == key && other.value == value;

  @override
  int get hashCode => Object.hash(key, value);

  @override
  String toString() => '(set-option $key $value)';
}

// ---------------------------------------------------------------------------
// Custom text serialiser
// ---------------------------------------------------------------------------
//
// The reference deliberately does not reuse `Predicate`'s and
// `Sort`'s `Display` impls: those conflate `Iff`/`Eq` (both `(=`),
// print reals bare (`3/4` would tokenize as one symbol), and write
// `BitVec` with a leading underscore. This format is round-trip
// exact instead: `Iff` is `(iff a b)`, reals are `(/ num den)` (or
// just `num`), and bit-vectors are `(BitVec w)`.

String _writeSort(core.Sort sort) {
  if (sort is core.SortBool) {
    return 'Bool';
  }
  if (sort is core.SortInt) {
    return 'Int';
  }
  if (sort is core.SortReal) {
    return 'Real';
  }
  if (sort is core.SortBitVec) {
    return '(BitVec ${sort.width})';
  }
  if (sort is core.SortArray) {
    return '(Array ${_writeSort(sort.idx)} ${_writeSort(sort.val)})';
  }
  // SortUninterpreted (the only remaining shape).
  // ignore: unnecessary_cast
  return (sort as core.SortUninterpreted).name;
}

String _writePredicate(core.Predicate p) {
  if (p is core.PBool) {
    return p.value ? 'true' : 'false';
  }
  if (p is core.PVar) {
    return p.name;
  }
  if (p is core.PInt) {
    return '${p.value}';
  }
  if (p is core.PReal) {
    final r = p.value;
    // Round-trip-friendly: integer rational becomes a plain int,
    // others become `(/ num den)`.
    return r.den == BigInt.one ? '${r.num}' : '(/ ${r.num} ${r.den})';
  }
  if (p is core.PApply) {
    return _writeApp(p.f, p.args);
  }
  if (p is core.PAnd) {
    return _writeApp('and', p.parts);
  }
  if (p is core.POr) {
    return _writeApp('or', p.parts);
  }
  if (p is core.PNot) {
    return '(not ${_writePredicate(p.inner)})';
  }
  if (p is core.PImplies) {
    return _writeBinary('=>', p.a, p.b);
  }
  if (p is core.PIff) {
    return _writeBinary('iff', p.a, p.b);
  }
  if (p is core.PEq) {
    return _writeBinary('=', p.a, p.b);
  }
  if (p is core.PNEq) {
    return _writeBinary('distinct', p.a, p.b);
  }
  if (p is core.PAdd) {
    return _writeApp('+', p.parts);
  }
  if (p is core.PSub) {
    return _writeBinary('-', p.a, p.b);
  }
  if (p is core.PMul) {
    return '(* ${p.coef} ${_writePredicate(p.term)})';
  }
  if (p is core.PLe) {
    return _writeBinary('<=', p.a, p.b);
  }
  if (p is core.PLt) {
    return _writeBinary('<', p.a, p.b);
  }
  if (p is core.PGe) {
    return _writeBinary('>=', p.a, p.b);
  }
  if (p is core.PGt) {
    return _writeBinary('>', p.a, p.b);
  }
  if (p is core.PIte) {
    return '(ite ${_writePredicate(p.c)} ${_writePredicate(p.t)} ${_writePredicate(p.e)})';
  }
  if (p is core.PForall) {
    return _writeQuantifier('forall', p.variable, p.sort, p.body);
  }
  if (p is core.PExists) {
    return _writeQuantifier('exists', p.variable, p.sort, p.body);
  }
  if (p is core.PSelect) {
    return '(select ${_writePredicate(p.arr)} ${_writePredicate(p.idx)})';
  }
  // PStore (the only remaining shape).
  // ignore: unnecessary_cast
  final store = p as core.PStore;
  return '(store ${_writePredicate(store.arr)} ${_writePredicate(store.idx)} ${_writePredicate(store.val)})';
}

String _writeApp(String head, List<core.Predicate> args) {
  final out = StringBuffer('($head');
  for (final a in args) {
    out.write(' ${_writePredicate(a)}');
  }
  out.write(')');
  return out.toString();
}

String _writeBinary(String op, core.Predicate a, core.Predicate b) =>
    '($op ${_writePredicate(a)} ${_writePredicate(b)})';

String _writeQuantifier(
  String kind,
  String variable,
  core.Sort sort,
  core.Predicate body,
) =>
    '($kind (($variable ${_writeSort(sort)})) ${_writePredicate(body)})';

// ---------------------------------------------------------------------------
// Program + validation
// ---------------------------------------------------------------------------

/// A validated sequence of [ConstraintInstr].
///
/// Construction via [Program.new] enforces scope balance
/// (`PopScope` never exceeds the count of prior `PushScope`s;
/// trailing pushes are allowed) and identifier safety.
class Program {
  /// Constructs a `Program` after running structural validation.
  /// Throws [ProgramError] on violation.
  factory Program(List<ConstraintInstr> instrs) {
    var depth = 0;
    for (var idx = 0; idx < instrs.length; idx++) {
      final instr = instrs[idx];
      if (instr is PushScope) {
        depth += 1;
      } else if (instr is PopScope) {
        depth -= 1;
        if (depth < 0) {
          throw UnmatchedPop(index: idx);
        }
      } else if (instr is Reset) {
        // (reset) clears the scope stack as well.
        depth = 0;
      }
      _checkInstrIdentifiers(idx, instr);
    }
    return Program._internal(instrs);
  }

  /// Constructs a `Program` *without* running validation. For
  /// callers that have already validated.
  Program.unchecked(List<ConstraintInstr> instrs)
      : _instrs = List<ConstraintInstr>.of(instrs);

  Program._internal(List<ConstraintInstr> instrs)
      : _instrs = List<ConstraintInstr>.of(instrs);

  final List<ConstraintInstr> _instrs;

  /// The underlying instructions (read-only view).
  List<ConstraintInstr> instructions() =>
      List<ConstraintInstr>.unmodifiable(_instrs);

  /// The instructions as a list.
  List<ConstraintInstr> intoInstructions() => List<ConstraintInstr>.of(_instrs);

  /// Number of instructions.
  int get length => _instrs.length;

  /// Whether the program contains zero instructions.
  bool get isEmpty => _instrs.isEmpty;

  @override
  bool operator ==(Object other) =>
      other is Program &&
      other._instrs.length == _instrs.length &&
      _instrsEqual(other._instrs, _instrs);

  @override
  int get hashCode => Object.hashAll(_instrs);

  @override
  String toString() => _instrs.join('\n');
}

bool _instrsEqual(List<ConstraintInstr> a, List<ConstraintInstr> b) {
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

/// Structural-validation errors raised by [Program.new].
sealed class ProgramError implements Exception {
  const ProgramError();
}

/// `PopScope` at instruction [index] had no matching prior
/// `PushScope`.
final class UnmatchedPop extends ProgramError {
  const UnmatchedPop({required this.index});

  /// Zero-based instruction index where the unmatched pop occurred.
  final int index;

  @override
  bool operator ==(Object other) =>
      other is UnmatchedPop && other.index == index;

  @override
  int get hashCode => index.hashCode;

  @override
  String toString() => 'unmatched (pop) at instruction index $index';
}

/// An identifier is not safe to round-trip through the text format.
final class BadIdentifier extends ProgramError {
  const BadIdentifier({
    required this.index,
    required this.name,
    required this.reason,
  });

  /// Zero-based instruction index where the offender appeared.
  final int index;

  /// The offending name (truncated for very long inputs).
  final String name;

  /// Why it was rejected.
  final String reason;

  @override
  bool operator ==(Object other) =>
      other is BadIdentifier &&
      other.index == index &&
      other.name == name &&
      other.reason == reason;

  @override
  int get hashCode => Object.hash(index, name, reason);

  @override
  String toString() =>
      'bad identifier `$name` at instruction index $index: $reason';
}

// ---------------------------------------------------------------------------
// Identifier validation (round-trip safety)
// ---------------------------------------------------------------------------

/// Tokens reserved by this crate's text format.
const List<String> _reservedTokens = [
  // Predicate combinators
  'and',
  'or',
  'not',
  '=>',
  'iff',
  '<=>',
  '=',
  'distinct',
  '!=',
  '+',
  '-',
  '*',
  '/',
  '<=',
  '<',
  '>=',
  '>',
  'ite',
  'forall',
  'exists',
  'select',
  'store',
  // Boolean literals
  'true',
  'false',
  // Sort tokens
  'Bool',
  'Int',
  'Real',
  'BitVec',
  'Array',
];

/// Checks that [name] can be safely emitted as a bare symbol and
/// re-parsed as the same identifier. Returns the reason it cannot,
/// or null when it can.
String? _validateIdentifier(String name) {
  if (name.isEmpty) {
    return 'identifier must be non-empty';
  }
  if (_reservedTokens.contains(name)) {
    return 'identifier collides with a reserved token';
  }
  if (_parseInt(name) != null) {
    return 'identifier looks like an integer literal';
  }
  for (final rune in name.runes) {
    if (rune == 0x20 ||
        rune == 0x09 ||
        rune == 0x0A ||
        rune == 0x0D ||
        rune == 0x28 ||
        rune == 0x29 ||
        rune == 0x3B ||
        rune == 0x22) {
      return 'identifier contains a whitespace or s-expression delimiter';
    }
  }
  return null;
}

void _checkId(int idx, String name) {
  final reason = _validateIdentifier(name);
  if (reason != null) {
    throw BadIdentifier(
      index: idx,
      name: _truncateForDiag(name),
      reason: reason,
    );
  }
}

String _truncateForDiag(String name) {
  const limit = 64;
  final runes = name.runes.toList();
  if (runes.length <= limit) {
    return name;
  }
  return '${String.fromCharCodes(runes.take(limit))}…';
}

void _checkInstrIdentifiers(int idx, ConstraintInstr instr) {
  if (instr is DeclareVar) {
    _checkId(idx, instr.name);
    _checkSortIdentifiers(idx, instr.sort);
  } else if (instr is DeclareFn) {
    _checkId(idx, instr.name);
    for (final s in instr.argSorts) {
      _checkSortIdentifiers(idx, s);
    }
    _checkSortIdentifiers(idx, instr.retSort);
  } else if (instr is Assert) {
    _checkPredicateIdentifiers(idx, instr.pred);
  }
  // Nullary / setter opcodes have no identifier to validate.
  // (Mirrors the reference `SetOption { .. } => {}` skip exactly.)
}

void _checkSortIdentifiers(int idx, core.Sort sort) {
  if (sort is core.SortBool ||
      sort is core.SortInt ||
      sort is core.SortReal ||
      sort is core.SortBitVec) {
    return;
  }
  if (sort is core.SortArray) {
    _checkSortIdentifiers(idx, sort.idx);
    _checkSortIdentifiers(idx, sort.val);
    return;
  }
  // ignore: unnecessary_cast
  _checkId(idx, (sort as core.SortUninterpreted).name);
}

void _checkPredicateIdentifiers(int idx, core.Predicate pred) {
  if (pred is core.PBool || pred is core.PInt || pred is core.PReal) {
    return;
  }
  if (pred is core.PVar) {
    _checkId(idx, pred.name);
    return;
  }
  if (pred is core.PApply) {
    _checkId(idx, pred.f);
    for (final a in pred.args) {
      _checkPredicateIdentifiers(idx, a);
    }
    return;
  }
  if (pred is core.PAnd || pred is core.POr || pred is core.PAdd) {
    final List<core.Predicate> parts;
    if (pred is core.PAnd) {
      parts = pred.parts;
    } else if (pred is core.POr) {
      parts = pred.parts;
    } else {
      // ignore: unnecessary_cast
      parts = (pred as core.PAdd).parts;
    }
    for (final p in parts) {
      _checkPredicateIdentifiers(idx, p);
    }
    return;
  }
  if (pred is core.PNot) {
    _checkPredicateIdentifiers(idx, pred.inner);
    return;
  }
  if (pred is core.PMul) {
    _checkPredicateIdentifiers(idx, pred.term);
    return;
  }
  if (pred is core.PImplies ||
      pred is core.PIff ||
      pred is core.PEq ||
      pred is core.PNEq ||
      pred is core.PSub ||
      pred is core.PLe ||
      pred is core.PLt ||
      pred is core.PGe ||
      pred is core.PGt) {
    final (core.Predicate, core.Predicate) ab = _pairOf(pred);
    _checkPredicateIdentifiers(idx, ab.$1);
    _checkPredicateIdentifiers(idx, ab.$2);
    return;
  }
  if (pred is core.PIte) {
    _checkPredicateIdentifiers(idx, pred.c);
    _checkPredicateIdentifiers(idx, pred.t);
    _checkPredicateIdentifiers(idx, pred.e);
    return;
  }
  if (pred is core.PForall || pred is core.PExists) {
    final String variable;
    final core.Sort sort;
    final core.Predicate body;
    if (pred is core.PForall) {
      variable = pred.variable;
      sort = pred.sort;
      body = pred.body;
    } else {
      // ignore: unnecessary_cast
      final exists = pred as core.PExists;
      variable = exists.variable;
      sort = exists.sort;
      body = exists.body;
    }
    _checkId(idx, variable);
    _checkSortIdentifiers(idx, sort);
    _checkPredicateIdentifiers(idx, body);
    return;
  }
  if (pred is core.PSelect) {
    _checkPredicateIdentifiers(idx, pred.arr);
    _checkPredicateIdentifiers(idx, pred.idx);
    return;
  }
  // ignore: unnecessary_cast
  final store = pred as core.PStore;
  _checkPredicateIdentifiers(idx, store.arr);
  _checkPredicateIdentifiers(idx, store.idx);
  _checkPredicateIdentifiers(idx, store.val);
}

(core.Predicate, core.Predicate) _pairOf(core.Predicate p) {
  if (p is core.PImplies) {
    return (p.a, p.b);
  }
  if (p is core.PIff) {
    return (p.a, p.b);
  }
  if (p is core.PEq) {
    return (p.a, p.b);
  }
  if (p is core.PNEq) {
    return (p.a, p.b);
  }
  if (p is core.PSub) {
    return (p.a, p.b);
  }
  if (p is core.PLe) {
    return (p.a, p.b);
  }
  if (p is core.PLt) {
    return (p.a, p.b);
  }
  if (p is core.PGe) {
    return (p.a, p.b);
  }
  // ignore: unnecessary_cast
  final gt = p as core.PGt;
  return (gt.a, gt.b);
}

// ---------------------------------------------------------------------------
// Text format — escape helpers
// ---------------------------------------------------------------------------

String _escapeString(String s) {
  final out = StringBuffer();
  for (final rune in s.runes) {
    if (rune == 0x22) {
      out.write('\\"');
    } else if (rune == 0x5C) {
      out.write('\\\\');
    } else if (rune == 0x0A) {
      out.write(r'\n');
    } else if (rune == 0x09) {
      out.write(r'\t');
    } else {
      out.writeCharCode(rune);
    }
  }
  return out.toString();
}

// ---------------------------------------------------------------------------
// Text parser — s-expression tokenizer + recursive-descent parser
// ---------------------------------------------------------------------------

/// Errors raised by [parseProgram].
sealed class ParseError implements Exception {
  const ParseError();
}

/// Unexpected end of input partway through a form.
final class UnexpectedEof extends ParseError {
  const UnexpectedEof();

  @override
  bool operator ==(Object other) => other is UnexpectedEof;

  @override
  int get hashCode => 0xe0f;

  @override
  String toString() => 'unexpected end of input';
}

/// Saw an unmatched `)`.
final class UnexpectedCloseParen extends ParseError {
  const UnexpectedCloseParen({required this.offset});

  /// Byte offset of the offending paren.
  final int offset;

  @override
  bool operator ==(Object other) =>
      other is UnexpectedCloseParen && other.offset == offset;

  @override
  int get hashCode => offset.hashCode;

  @override
  String toString() => 'unexpected `)` at byte offset $offset';
}

/// Encountered an unknown opcode mnemonic.
final class UnknownOpcode extends ParseError {
  const UnknownOpcode(this.opcode);

  final String opcode;

  @override
  bool operator ==(Object other) =>
      other is UnknownOpcode && other.opcode == opcode;

  @override
  int get hashCode => opcode.hashCode;

  @override
  String toString() => 'unknown opcode `$opcode`';
}

/// An opcode was given the wrong number / shape of arguments.
final class BadArgs extends ParseError {
  const BadArgs({required this.opcode, required this.detail});

  /// Opcode mnemonic.
  final String opcode;

  /// Diagnostic detail.
  final String detail;

  @override
  bool operator ==(Object other) =>
      other is BadArgs && other.opcode == opcode && other.detail == detail;

  @override
  int get hashCode => Object.hash(opcode, detail);

  @override
  String toString() => 'bad arguments to `$opcode`: $detail';
}

/// A string literal was unterminated or malformed.
final class BadString extends ParseError {
  const BadString(this.detail);

  final String detail;

  @override
  bool operator ==(Object other) =>
      other is BadString && other.detail == detail;

  @override
  int get hashCode => detail.hashCode;

  @override
  String toString() => 'bad string literal: $detail';
}

/// An integer literal failed to parse.
final class BadInt extends ParseError {
  const BadInt(this.text);

  final String text;

  @override
  bool operator ==(Object other) => other is BadInt && other.text == text;

  @override
  int get hashCode => text.hashCode;

  @override
  String toString() => 'bad integer literal `$text`';
}

/// A `Sort` token was unrecognised.
final class BadSort extends ParseError {
  const BadSort(this.detail);

  final String detail;

  @override
  bool operator ==(Object other) => other is BadSort && other.detail == detail;

  @override
  int get hashCode => detail.hashCode;

  @override
  String toString() => 'unknown sort `$detail`';
}

/// A `Logic` token was unrecognised.
final class BadLogic extends ParseError {
  const BadLogic(this.token);

  final String token;

  @override
  bool operator ==(Object other) => other is BadLogic && other.token == token;

  @override
  int get hashCode => token.hashCode;

  @override
  String toString() => 'unknown logic `$token`';
}

/// Validation failed after parsing.
final class ProgramParseError extends ParseError {
  const ProgramParseError(this.error);

  final ProgramError error;

  @override
  bool operator ==(Object other) =>
      other is ProgramParseError && other.error == error;

  @override
  int get hashCode => error.hashCode;

  @override
  String toString() => '$error';
}

/// Parses a textual constraint program back into a [Program].
///
/// Round-trip with [Program]'s `toString` is exact for programs whose
/// identifiers are all valid (see [SetOption.key] for the key boundary).
///
/// The parser recurses on parenthesis depth with no internal cap
/// (mirroring the reference advisory): callers parsing untrusted text
/// should bound the input length / depth at the boundary.
Program parseProgram(String input) {
  final tokens = _tokenize(input);
  final parser = _Parser(tokens);
  final instrs = <ConstraintInstr>[];
  while (!parser.atEnd()) {
    instrs.add(_formToInstr(parser.parseForm()));
  }
  try {
    return Program(instrs);
  } on ProgramError catch (e) {
    throw ProgramParseError(e);
  }
}

sealed class _Token {
  const _Token();
}

final class _Open extends _Token {
  const _Open(this.offset);

  final int offset;
}

final class _Close extends _Token {
  const _Close(this.offset);

  final int offset;
}

final class _Symbol extends _Token {
  const _Symbol(this.text);

  final String text;
}

final class _Int extends _Token {
  const _Int(this.value);

  final BigInt value;
}

final class _Str extends _Token {
  const _Str(this.value);

  final String value;
}

List<_Token> _tokenize(String input) {
  // Byte-level, like the reference: offsets are byte offsets.
  final bytes = utf8.encode(input);
  final out = <_Token>[];
  var i = 0;
  while (i < bytes.length) {
    final b = bytes[i];
    if (b == 0x20 || b == 0x09 || b == 0x0A || b == 0x0D) {
      i += 1;
    } else if (b == 0x3B) {
      // Comment — skip to end of line.
      while (i < bytes.length && bytes[i] != 0x0A) {
        i += 1;
      }
    } else if (b == 0x28) {
      out.add(_Open(i));
      i += 1;
    } else if (b == 0x29) {
      out.add(_Close(i));
      i += 1;
    } else if (b == 0x22) {
      final (s, end) = _readString(bytes, i);
      out.add(_Str(s));
      i = end;
    } else {
      final (s, end) = _readAtom(bytes, i);
      final n = _parseInt(s);
      out.add(n == null ? _Symbol(s) : _Int(n));
      i = end;
    }
  }
  return out;
}

(String, int) _readString(List<int> bytes, int start) {
  // Collect raw bytes — escapes append one byte each, non-escapes
  // pass through verbatim. Decode as UTF-8 *once* at the end.
  final buf = <int>[];
  var i = start + 1;
  while (i < bytes.length) {
    final b = bytes[i];
    if (b == 0x22) {
      try {
        return (_decodeUtf8(buf), i + 1);
        // coverage:ignore-start
        // Unreachable: the input is a valid-Unicode String, so its
        // bytes (and every ASCII-delimited slice) always decode.
      } on FormatException catch (e) {
        throw BadString('invalid UTF-8: $e');
        // coverage:ignore-end
      }
    }
    if (b == 0x5C) {
      if (i + 1 >= bytes.length) {
        throw const BadString('unterminated escape');
      }
      final e = bytes[i + 1];
      if (e == 0x22) {
        buf.add(0x22);
      } else if (e == 0x5C) {
        buf.add(0x5C);
      } else if (e == 0x6E) {
        buf.add(0x0A);
      } else if (e == 0x74) {
        buf.add(0x09);
      } else {
        throw BadString('unknown escape `\\${String.fromCharCode(e)}`');
      }
      i += 2;
    } else {
      buf.add(b);
      i += 1;
    }
  }
  throw const BadString('unterminated string literal');
}

(String, int) _readAtom(List<int> bytes, int start) {
  var i = start;
  while (i < bytes.length) {
    final b = bytes[i];
    if (b == 0x20 ||
        b == 0x09 ||
        b == 0x0A ||
        b == 0x0D ||
        b == 0x28 ||
        b == 0x29 ||
        b == 0x3B ||
        b == 0x22) {
      break;
    }
    i += 1;
  }
  // The slice splits valid UTF-8 on ASCII delimiters only, so it is
  // always valid UTF-8 itself.
  return (_decodeUtf8(bytes.sublist(start, i)), i);
}

/// UTF-8 decodes [bytes], preserving a leading BOM.
///
/// Dart's [utf8.decode] strips one leading BOM; the reference's
/// `from_utf8` keeps it (it is an ordinary atom character there),
/// so a leading BOM is decoded explicitly.
String _decodeUtf8(List<int> bytes) {
  if (bytes.length >= 3 &&
      bytes[0] == 0xEF &&
      bytes[1] == 0xBB &&
      bytes[2] == 0xBF) {
    return '﻿${utf8.decode(bytes.sublist(3))}';
  }
  return utf8.decode(bytes);
}

final BigInt _maxI128 = (BigInt.one << 127) - BigInt.one;
final BigInt _minI128 = -(BigInt.one << 127);

/// Optional leading sign, then all digits, in i128 range.
BigInt? _parseInt(String s) {
  if (s.isEmpty) {
    return null;
  }
  final first = s.codeUnitAt(0);
  final restStartsAt = (first == 0x2D || first == 0x2B) ? 1 : 0;
  if (restStartsAt == s.length) {
    return null;
  }
  for (var i = restStartsAt; i < s.length; i++) {
    final c = s.codeUnitAt(i);
    if (c < 0x30 || c > 0x39) {
      return null;
    }
  }
  final v = BigInt.parse(s);
  if (v < _minI128 || v > _maxI128) {
    return null;
  }
  return v;
}

sealed class _Form {
  const _Form();
}

final class _Atom extends _Form {
  const _Atom(this.token);

  final _Token token;
}

final class _List extends _Form {
  const _List(this.items);

  final List<_Form> items;
}

class _Parser {
  _Parser(this.tokens);

  final List<_Token> tokens;
  int pos = 0;

  bool atEnd() => pos >= tokens.length;

  _Token? peek() => pos < tokens.length ? tokens[pos] : null;

  _Token? advance() {
    if (pos >= tokens.length) {
      return null;
    }
    return tokens[pos++];
  }

  _Form parseForm() {
    final t = advance();
    if (t == null) {
      throw const UnexpectedEof();
    }
    if (t is _Open) {
      final items = <_Form>[];
      while (true) {
        final p = peek();
        if (p == null) {
          throw const UnexpectedEof();
        }
        if (p is _Close) {
          advance();
          return _List(items);
        }
        items.add(parseForm());
      }
    }
    if (t is _Close) {
      throw UnexpectedCloseParen(offset: t.offset);
    }
    return _Atom(t);
  }
}

ConstraintInstr _formToInstr(_Form form) {
  if (form is! _List) {
    throw const BadArgs(opcode: '<top-level>', detail: 'expected a list');
  }
  final items = form.items;
  if (items.isEmpty) {
    throw const UnexpectedEof();
  }
  final head = items[0];
  if (head is! _Atom || head.token is! _Symbol) {
    throw const BadArgs(
      opcode: '<unknown>',
      detail: 'first element must be an opcode symbol',
    );
  }
  final opcode = (head.token as _Symbol).text;
  final args = items.sublist(1);
  switch (opcode) {
    case 'declare-var':
      return _parseDeclareVar(args);
    case 'declare-fn':
      return _parseDeclareFn(args);
    case 'assert':
      return _parseAssert(args);
    case 'check-sat':
      return _parseNullary('check-sat', args, const CheckSat());
    case 'get-model':
      return _parseNullary('get-model', args, const GetModel());
    case 'get-unsat-core':
      return _parseNullary('get-unsat-core', args, const GetUnsatCore());
    case 'push':
      return _parseNullary('push', args, const PushScope());
    case 'pop':
      return _parseNullary('pop', args, const PopScope());
    case 'reset':
      return _parseNullary('reset', args, const Reset());
    case 'set-logic':
      return _parseSetLogic(args);
    case 'echo':
      return _parseEcho(args);
    case 'set-option':
      return _parseSetOption(args);
    default:
      throw UnknownOpcode(opcode);
  }
}

ConstraintInstr _parseNullary(
  String op,
  List<_Form> args,
  ConstraintInstr instr,
) {
  if (args.isNotEmpty) {
    throw BadArgs(opcode: op, detail: 'expected 0 args, got ${args.length}');
  }
  return instr;
}

ConstraintInstr _parseDeclareVar(List<_Form> args) {
  if (args.length != 2) {
    throw BadArgs(
      opcode: 'declare-var',
      detail: 'expected 2 args (name sort), got ${args.length}',
    );
  }
  final name = _atomToSymbol(args[0], 'declare-var');
  final sort = _parseSort(args[1]);
  return DeclareVar(name: name, sort: sort);
}

ConstraintInstr _parseDeclareFn(List<_Form> args) {
  if (args.length != 3) {
    throw BadArgs(
      opcode: 'declare-fn',
      detail: 'expected 3 args (name (arg-sorts) ret-sort), got ${args.length}',
    );
  }
  final name = _atomToSymbol(args[0], 'declare-fn');
  if (args[1] is! _List) {
    throw const BadArgs(
      opcode: 'declare-fn',
      detail: 'second arg must be a (sort sort ...) list',
    );
  }
  final argSorts = [for (final f in (args[1] as _List).items) _parseSort(f)];
  final retSort = _parseSort(args[2]);
  return DeclareFn(name: name, argSorts: argSorts, retSort: retSort);
}

ConstraintInstr _parseAssert(List<_Form> args) {
  if (args.length != 1) {
    throw BadArgs(
      opcode: 'assert',
      detail: 'expected 1 arg (predicate), got ${args.length}',
    );
  }
  return Assert(pred: _parsePredicate(args[0]));
}

ConstraintInstr _parseSetLogic(List<_Form> args) {
  if (args.length != 1) {
    throw BadArgs(
      opcode: 'set-logic',
      detail: 'expected 1 arg (logic), got ${args.length}',
    );
  }
  final sym = _atomToSymbol(args[0], 'set-logic');
  final core.Logic logic;
  switch (sym) {
    case 'QF_Bool':
      logic = core.Logic.QF_Bool;
    case 'QF_LIA':
      logic = core.Logic.QF_LIA;
    case 'QF_LRA':
      logic = core.Logic.QF_LRA;
    case 'QF_BV':
      logic = core.Logic.QF_BV;
    case 'QF_AUFLIA':
      logic = core.Logic.QF_AUFLIA;
    case 'LIA':
      logic = core.Logic.LIA;
    case 'ALL':
      logic = core.Logic.ALL;
    default:
      throw BadLogic(sym);
  }
  return SetLogic(logic: logic);
}

ConstraintInstr _parseEcho(List<_Form> args) {
  if (args.length != 1) {
    throw BadArgs(
      opcode: 'echo',
      detail: 'expected 1 arg (string), got ${args.length}',
    );
  }
  final a = args[0];
  if (a is _Atom && a.token is _Str) {
    return Echo(msg: (a.token as _Str).value);
  }
  throw const BadArgs(
    opcode: 'echo',
    detail: 'argument must be a string literal',
  );
}

const int _maxInt64 = 0x7FFFFFFFFFFFFFFF;
const int _minInt64 = -0x8000000000000000;

ConstraintInstr _parseSetOption(List<_Form> args) {
  if (args.length != 2) {
    throw BadArgs(
      opcode: 'set-option',
      detail: 'expected 2 args (key value), got ${args.length}',
    );
  }
  final key = _atomToSymbol(args[0], 'set-option');
  final v = args[1];
  if (v is _Atom && v.token is _Symbol) {
    final s = (v.token as _Symbol).text;
    if (s == 'true') {
      return SetOption(key: key, value: const OptionBool(true));
    }
    if (s == 'false') {
      return SetOption(key: key, value: const OptionBool(false));
    }
  }
  if (v is _Atom && v.token is _Int) {
    final n = (v.token as _Int).value;
    // i128 → i64 conversion may overflow; reject explicitly rather
    // than silently truncating.
    if (n < BigInt.from(_minInt64) || n > BigInt.from(_maxInt64)) {
      throw BadArgs(
        opcode: 'set-option',
        detail: "integer value $n doesn't fit in i64",
      );
    }
    return SetOption(key: key, value: OptionInt(n.toInt()));
  }
  if (v is _Atom && v.token is _Str) {
    return SetOption(key: key, value: OptionStr((v.token as _Str).value));
  }
  throw const BadArgs(
    opcode: 'set-option',
    detail: 'value must be bool / int / string',
  );
}

String _atomToSymbol(_Form form, String opcode) {
  if (form is _Atom && form.token is _Symbol) {
    return (form.token as _Symbol).text;
  }
  throw BadArgs(opcode: opcode, detail: 'expected a symbol');
}

core.Sort _parseSort(_Form form) {
  if (form is _Atom && form.token is _Symbol) {
    switch ((form.token as _Symbol).text) {
      case 'Bool':
        return const core.SortBool();
      case 'Int':
        return const core.SortInt();
      case 'Real':
        return const core.SortReal();
      default:
        // Bare `Uninterpreted(name)` shorthand: any unrecognised
        // bare symbol becomes an uninterpreted sort.
        return core.SortUninterpreted((form.token as _Symbol).text);
    }
  }
  if (form is _List) {
    final items = form.items;
    if (items.isEmpty) {
      throw const BadSort('()');
    }
    final head = _atomToSymbol(items[0], 'sort');
    final rest = items.sublist(1);
    if (head == 'BitVec') {
      if (rest.isEmpty) {
        throw const BadSort('(BitVec) needs width');
      }
      if (rest.length > 1) {
        throw const BadSort('(BitVec) takes 1 arg');
      }
      final wf = rest[0];
      if (wf is! _Atom || wf.token is! _Int) {
        throw const BadSort('(BitVec) width must be an integer');
      }
      final n = (wf.token as _Int).value;
      if (n < BigInt.zero || n > BigInt.from(0xFFFFFFFF)) {
        throw BadSort('(BitVec) width $n out of u32 range');
      }
      return core.SortBitVec(n.toInt());
    }
    if (head == 'Array') {
      if (rest.isEmpty) {
        throw const BadSort('(Array) needs idx sort');
      }
      if (rest.length == 1) {
        throw const BadSort('(Array) needs val sort');
      }
      if (rest.length > 2) {
        throw const BadSort('(Array) takes 2 args');
      }
      return core.SortArray(idx: _parseSort(rest[0]), val: _parseSort(rest[1]));
    }
    throw BadSort(head);
  }
  throw const BadSort('non-symbol atom');
}

core.Predicate _parsePredicate(_Form form) {
  if (form is _Atom) {
    final t = form.token;
    if (t is _Symbol) {
      switch (t.text) {
        case 'true':
          return const core.PBool(true);
        case 'false':
          return const core.PBool(false);
        default:
          return core.PVar(t.text);
      }
    }
    if (t is _Int) {
      return core.PInt(t.value);
    }
    if (t is _Str) {
      throw const BadArgs(
        opcode: '<predicate>',
        detail: "string literals aren't predicates",
      );
    }
    throw const BadArgs(opcode: '<predicate>', detail: 'unexpected atom shape');
  }
  return _parsePredicateList((form as _List).items);
}

core.Predicate _parsePredicateList(List<_Form> items) {
  if (items.isEmpty) {
    throw const BadArgs(opcode: '<predicate>', detail: 'empty list');
  }
  final op = _atomToSymbol(items[0], '<predicate>');
  final args = items.sublist(1);

  List<core.Predicate> parseArgs() => [
        for (final a in args) _parsePredicate(a),
      ];

  (core.Predicate, core.Predicate) binary(List<core.Predicate> ps, String op) {
    if (ps.length != 2) {
      throw BadArgs(opcode: op, detail: 'expected 2 args, got ${ps.length}');
    }
    return (ps[0], ps[1]);
  }

  switch (op) {
    case 'and':
      return core.PAnd(parseArgs());
    case 'or':
      return core.POr(parseArgs());
    case 'not':
      final ps = parseArgs();
      if (ps.length != 1) {
        throw BadArgs(
          opcode: 'not',
          detail: 'expected 1 arg, got ${ps.length}',
        );
      }
      return core.PNot(ps[0]);
    case '=>':
      final (a, b) = binary(parseArgs(), '=>');
      return core.PImplies(a, b);
    case 'iff':
    case '<=>':
      final (a, b) = binary(parseArgs(), 'iff');
      return core.PIff(a, b);
    case '=':
      final (a, b) = binary(parseArgs(), '=');
      return core.PEq(a, b);
    case 'distinct':
    case '!=':
      final (a, b) = binary(parseArgs(), 'distinct');
      return core.PNEq(a, b);
    case '+':
      return core.PAdd(parseArgs());
    case '-':
      final (a, b) = binary(parseArgs(), '-');
      return core.PSub(a, b);
    case '*':
      // Linear-arith product: (* coef term). Coef must be an int
      // literal.
      if (args.length != 2) {
        throw BadArgs(
          opcode: '*',
          detail: 'expected 2 args, got ${args.length}',
        );
      }
      final coefForm = args[0];
      if (coefForm is! _Atom || coefForm.token is! _Int) {
        throw const BadArgs(
          opcode: '*',
          detail: 'first arg to (*) must be an integer literal (linear)',
        );
      }
      final coef = (coefForm.token as _Int).value;
      final term = _parsePredicate(args[1]);
      return core.PMul(coef: coef, term: term);
    case '<=':
      final (a, b) = binary(parseArgs(), '<=');
      return core.PLe(a, b);
    case '<':
      final (a, b) = binary(parseArgs(), '<');
      return core.PLt(a, b);
    case '>=':
      final (a, b) = binary(parseArgs(), '>=');
      return core.PGe(a, b);
    case '>':
      final (a, b) = binary(parseArgs(), '>');
      return core.PGt(a, b);
    case 'ite':
      final ps = parseArgs();
      if (ps.length != 3) {
        throw BadArgs(
          opcode: 'ite',
          detail: 'expected 3 args (cond then else), got ${ps.length}',
        );
      }
      return core.PIte(ps[0], ps[1], ps[2]);
    case 'forall':
    case 'exists':
      // (forall ((x Sort)) body)
      if (args.length != 2) {
        throw BadArgs(
          opcode: op,
          detail: 'expected 2 args (binders body), got ${args.length}',
        );
      }
      if (args[0] is! _List) {
        throw BadArgs(opcode: op, detail: 'binders must be a list');
      }
      final binders = (args[0] as _List).items;
      // Single-binder support — multi-binder lowers to nested
      // quantifiers.
      if (binders.length != 1) {
        throw BadArgs(
          opcode: op,
          detail: 'expected exactly 1 binder (got ${binders.length}); '
              'multi-binder writes as nested quantifiers',
        );
      }
      if (binders[0] is! _List || (binders[0] as _List).items.length != 2) {
        throw BadArgs(opcode: op, detail: 'binder must be (name sort)');
      }
      final binder = (binders[0] as _List).items;
      final variable = _atomToSymbol(binder[0], op);
      final sort = _parseSort(binder[1]);
      final body = _parsePredicate(args[1]);
      return op == 'forall'
          ? core.PForall(variable: variable, sort: sort, body: body)
          : core.PExists(variable: variable, sort: sort, body: body);
    case 'select':
      final (a, i) = binary(parseArgs(), 'select');
      return core.PSelect(arr: a, idx: i);
    case 'store':
      final ps = parseArgs();
      if (ps.length != 3) {
        throw BadArgs(
          opcode: 'store',
          detail: 'expected 3 args (arr idx val), got ${ps.length}',
        );
      }
      return core.PStore(arr: ps[0], idx: ps[1], val: ps[2]);
    case '/':
      final (a, b) = binary(parseArgs(), '/');
      // Both sides must be Int literals (we don't model arbitrary
      // rational arithmetic here).
      if (a is core.PInt && b is core.PInt) {
        return core.PReal(core.Rational.of(a.value, b.value));
      }
      throw const BadArgs(
        opcode: '/',
        detail: 'both args must be integer literals (rational literal only)',
      );
    default:
      // Anything else: application of a declared function.
      return core.PApply(f: op, args: parseArgs());
  }
}
