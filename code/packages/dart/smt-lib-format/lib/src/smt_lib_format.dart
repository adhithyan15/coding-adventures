/// Strict SMT-LIB v2 reader/writer over the Constraint-VM IR.
///
/// The Dart lane of the Rust `smt-lib-format` crate: [read] parses
/// strict SMT-LIB v2 text into a validated [ins.Program], and [write]
/// renders a program back, one command per line.
///
/// Port notes (behavior-preserving by construction):
/// - The reference's `Result<_, SmtLibError>` becomes throwing
///   [SmtLibError] (which implements [Exception]), matching the
///   sibling `constraint-instructions` lane's error style.
/// - The reference tokenizes bytes and can fail UTF-8 decoding.
///   Dart's [String] is always valid Unicode and every tokenizer
///   slice lands on a character boundary, so those failure arms are
///   absent here; everything else is byte-faithful (offsets are
///   UTF-8 byte offsets).
/// - The reference's `<unsupported-…>` writer placeholders exist
///   because its input types are `#[non_exhaustive]`. Dart's
///   hierarchies are closed, so those arms cannot occur and are
///   omitted.
library;

import 'dart:convert';

import 'package:coding_adventures_constraint_core/constraint_core.dart' as core;
import 'package:coding_adventures_constraint_instructions/constraint_instructions.dart'
    as ins;

// ---------------------------------------------------------------------------
// Errors
// ---------------------------------------------------------------------------

/// Errors raised by [read].
///
/// Mirrors the reference `SmtLibError` (including its `Display`
/// texts, reproduced verbatim by [toString]).
sealed class SmtLibError implements Exception {
  const SmtLibError();
}

/// Unexpected end of input partway through a form.
final class SmtLibUnexpectedEof extends SmtLibError {
  const SmtLibUnexpectedEof();

  @override
  bool operator ==(Object other) => other is SmtLibUnexpectedEof;

  @override
  int get hashCode => 0xE0F;

  @override
  String toString() => 'unexpected end of input';
}

/// Saw an unmatched `)`.
final class SmtLibUnexpectedCloseParen extends SmtLibError {
  const SmtLibUnexpectedCloseParen({required this.offset});

  /// Byte offset of the offending paren.
  final int offset;

  @override
  bool operator ==(Object other) =>
      other is SmtLibUnexpectedCloseParen && other.offset == offset;

  @override
  int get hashCode => Object.hash(0xC10E, offset);

  @override
  String toString() => 'unexpected `)` at byte offset $offset';
}

/// A string literal was unterminated or malformed.
final class SmtLibBadString extends SmtLibError {
  const SmtLibBadString(this.message);

  final String message;

  @override
  bool operator ==(Object other) =>
      other is SmtLibBadString && other.message == message;

  @override
  int get hashCode => message.hashCode;

  @override
  String toString() => 'bad string literal: $message';
}

/// An integer literal failed to parse.
final class SmtLibBadInt extends SmtLibError {
  const SmtLibBadInt(this.message);

  final String message;

  @override
  bool operator ==(Object other) =>
      other is SmtLibBadInt && other.message == message;

  @override
  int get hashCode => message.hashCode;

  @override
  String toString() => 'bad integer literal `$message`';
}

/// A SMT-LIB command was given the wrong number / shape of arguments.
final class SmtLibBadCommand extends SmtLibError {
  const SmtLibBadCommand({required this.command, required this.detail});

  /// Command name (e.g. `"declare-fun"`).
  final String command;

  /// Diagnostic detail.
  final String detail;

  @override
  bool operator ==(Object other) =>
      other is SmtLibBadCommand &&
      other.command == command &&
      other.detail == detail;

  @override
  int get hashCode => Object.hash(command, detail);

  @override
  String toString() => 'bad arguments to `$command`: $detail';
}

/// An unrecognised top-level command.
final class SmtLibUnknownCommand extends SmtLibError {
  const SmtLibUnknownCommand(this.command);

  final String command;

  @override
  bool operator ==(Object other) =>
      other is SmtLibUnknownCommand && other.command == command;

  @override
  int get hashCode => command.hashCode;

  @override
  String toString() => 'unknown command `$command`';
}

/// A `Sort` token was unrecognised.
final class SmtLibBadSort extends SmtLibError {
  const SmtLibBadSort(this.message);

  final String message;

  @override
  bool operator ==(Object other) =>
      other is SmtLibBadSort && other.message == message;

  @override
  int get hashCode => message.hashCode;

  @override
  String toString() => 'unknown sort `$message`';
}

/// A `Logic` token was unrecognised.
final class SmtLibBadLogic extends SmtLibError {
  const SmtLibBadLogic(this.message);

  final String message;

  @override
  bool operator ==(Object other) =>
      other is SmtLibBadLogic && other.message == message;

  @override
  int get hashCode => message.hashCode;

  @override
  String toString() => 'unknown logic `$message`';
}

/// A predicate term was malformed.
final class SmtLibBadTerm extends SmtLibError {
  const SmtLibBadTerm(this.message);

  final String message;

  @override
  bool operator ==(Object other) =>
      other is SmtLibBadTerm && other.message == message;

  @override
  int get hashCode => message.hashCode;

  @override
  String toString() => 'bad term: $message';
}

/// Validation failed after parsing.
final class SmtLibProgram extends SmtLibError {
  const SmtLibProgram(this.error);

  final ins.ProgramError error;

  @override
  bool operator ==(Object other) =>
      other is SmtLibProgram && other.error == error;

  @override
  int get hashCode => error.hashCode;

  @override
  String toString() => '$error';
}

/// Parenthesis nesting exceeded the configured depth cap.
final class SmtLibTooDeep extends SmtLibError {
  const SmtLibTooDeep({required this.depth, required this.max});

  /// Depth that triggered the rejection.
  final int depth;

  /// Configured cap.
  final int max;

  @override
  bool operator ==(Object other) =>
      other is SmtLibTooDeep && other.depth == depth && other.max == max;

  @override
  int get hashCode => Object.hash(depth, max);

  @override
  String toString() => 'parenthesis nesting depth $depth exceeds cap $max';
}

// ---------------------------------------------------------------------------
// Public API: read / write
// ---------------------------------------------------------------------------

/// Default maximum parenthesis-nesting depth for [read].
const int defaultMaxDepth = 1024;

final BigInt _minI128 = -(BigInt.one << 127);
final BigInt _maxI128 = (BigInt.one << 127) - BigInt.one;
final BigInt _maxU32 = BigInt.from(0xFFFFFFFF);
final BigInt _minI64 = -(BigInt.one << 63);
final BigInt _maxI64 = (BigInt.one << 63) - BigInt.one;

/// Read a strict SMT-LIB v2 program and return a validated
/// [ins.Program]. Throws [SmtLibError] on any failure.
ins.Program read(String input) => readWithLimit(input, defaultMaxDepth);

/// Like [read] but with a caller-supplied parenthesis-nesting cap.
///
/// Throws [SmtLibBadString] on lone surrogates (unrepresentable in
/// the reference's `&str` input; failing closed beats `utf8.encode`'s
/// silent U+FFFD substitution).
ins.Program readWithLimit(String input, int maxDepth) {
  for (final rune in input.runes) {
    if (rune >= 0xD800 && rune <= 0xDFFF) {
      throw SmtLibBadString(
          'lone surrogate U+${rune.toRadixString(16).toUpperCase()} in input');
    }
  }
  final tokens = _tokenize(input);
  final parser = _Parser(tokens: tokens, maxDepth: maxDepth);
  final instrs = <ins.ConstraintInstr>[];
  while (!parser.atEnd) {
    final form = parser.parseForm();
    _pushCommand(form, instrs);
  }
  try {
    return ins.Program(instrs);
  } on ins.ProgramError catch (e) {
    throw SmtLibProgram(e);
  }
}

/// Write a [ins.Program] in strict SMT-LIB v2 textual form, one
/// command per line.
String write(ins.Program program) {
  final out = StringBuffer();
  final instrs = program.instructions();
  for (var i = 0; i < instrs.length; i++) {
    if (i > 0) {
      out.write('\n');
    }
    _writeInstr(out, instrs[i]);
  }
  return out.toString();
}

void _writeInstr(StringBuffer out, ins.ConstraintInstr instr) {
  // No `<unsupported-…>` arm: the reference needs one because
  // `ConstraintInstr` is `#[non_exhaustive]`; Dart's hierarchy is
  // closed, so the switch below is exhaustive.
  switch (instr) {
    case ins.DeclareVar(:final name, :final sort):
      // SMT-LIB prefers `(declare-const name sort)`; the equivalent
      // long form is `(declare-fun name () sort)`. Use the short form
      // on the writer side; the reader accepts both.
      out.write('(declare-const ');
      out.write(name);
      out.write(' ');
      _writeSort(out, sort);
      out.write(')');
    case ins.DeclareFn(:final name, :final argSorts, :final retSort):
      out.write('(declare-fun ');
      out.write(name);
      out.write(' (');
      for (var i = 0; i < argSorts.length; i++) {
        if (i > 0) {
          out.write(' ');
        }
        _writeSort(out, argSorts[i]);
      }
      out.write(') ');
      _writeSort(out, retSort);
      out.write(')');
    case ins.Assert(:final pred):
      out.write('(assert ');
      _writePredicate(out, pred);
      out.write(')');
    case ins.CheckSat():
      out.write('(check-sat)');
    case ins.GetModel():
      out.write('(get-model)');
    case ins.GetUnsatCore():
      out.write('(get-unsat-core)');
    case ins.PushScope():
      out.write('(push 1)');
    case ins.PopScope():
      out.write('(pop 1)');
    case ins.Reset():
      out.write('(reset)');
    case ins.SetLogic(:final logic):
      out.write('(set-logic $logic)');
    case ins.Echo(:final msg):
      out.write('(echo "${_escapeString(msg)}")');
    case ins.SetOption(:final key, :final value):
      out.write('(set-option ');
      out.write(key);
      out.write(' ');
      _writeOptionValue(out, value);
      out.write(')');
  }
}

void _writeOptionValue(StringBuffer out, ins.OptionValue v) {
  switch (v) {
    case ins.OptionBool(:final value):
      out.write(value ? 'true' : 'false');
    case ins.OptionInt(:final value):
      out.write(value.toString());
    case ins.OptionStr(:final value):
      out.write('"${_escapeString(value)}"');
  }
}

void _writeSort(StringBuffer out, core.Sort sort) {
  switch (sort) {
    case core.SortBool():
      out.write('Bool');
    case core.SortInt():
      out.write('Int');
    case core.SortReal():
      out.write('Real');
    case core.SortBitVec(:final width):
      out.write('(_ BitVec $width)');
    case core.SortArray(:final idx, :final val):
      out.write('(Array ');
      _writeSort(out, idx);
      out.write(' ');
      _writeSort(out, val);
      out.write(')');
    case core.SortUninterpreted(:final name):
      out.write(name);
  }
}

void _writePredicate(StringBuffer out, core.Predicate p) {
  switch (p) {
    case core.PBool(:final value):
      out.write(value ? 'true' : 'false');
    case core.PVar(:final name):
      out.write(name);
    case core.PInt(:final value):
      // SMT-LIB integer literals: positive bare, negative as `(- N)`.
      // (The reference negates via `unsigned_abs` to survive i128::MIN;
      // BigInt never overflows, so plain negation prints identically.)
      if (value < BigInt.zero) {
        out.write('(- ${-value})');
      } else {
        out.write(value.toString());
      }
    case core.PReal(:final value):
      // SMT-LIB rational literal: `(/ num den)` is unambiguous and
      // round-trips; bare `n/d` decimals are also legal but we always
      // emit the s-expression form.
      final num = value.num;
      final den = value.den;
      if (den == BigInt.one) {
        if (num < BigInt.zero) {
          out.write('(- ${-num}.0)');
        } else {
          out.write('$num.0');
        }
      } else {
        out.write('(/ $num $den)');
      }
    case core.PApply(:final f, :final args):
      _writeApp(out, f, args);
    case core.PAnd(:final parts):
      _writeApp(out, 'and', parts);
    case core.POr(:final parts):
      _writeApp(out, 'or', parts);
    case core.PNot(:final inner):
      out.write('(not ');
      _writePredicate(out, inner);
      out.write(')');
    case core.PImplies(:final a, :final b):
      _writeBinary(out, '=>', a, b);
    case core.PIff(:final a, :final b):
      _writeBinary(out, '=', a, b);
    case core.PEq(:final a, :final b):
      _writeBinary(out, '=', a, b);
    case core.PNEq(:final a, :final b):
      _writeBinary(out, 'distinct', a, b);
    case core.PAdd(:final parts):
      _writeApp(out, '+', parts);
    case core.PSub(:final a, :final b):
      _writeBinary(out, '-', a, b);
    case core.PMul(:final coef, :final term):
      out.write('(* ');
      if (coef < BigInt.zero) {
        out.write('(- ${-coef})');
      } else {
        out.write(coef.toString());
      }
      out.write(' ');
      _writePredicate(out, term);
      out.write(')');
    case core.PLe(:final a, :final b):
      _writeBinary(out, '<=', a, b);
    case core.PLt(:final a, :final b):
      _writeBinary(out, '<', a, b);
    case core.PGe(:final a, :final b):
      _writeBinary(out, '>=', a, b);
    case core.PGt(:final a, :final b):
      _writeBinary(out, '>', a, b);
    case core.PIte(:final c, :final t, :final e):
      out.write('(ite ');
      _writePredicate(out, c);
      out.write(' ');
      _writePredicate(out, t);
      out.write(' ');
      _writePredicate(out, e);
      out.write(')');
    case core.PForall(:final variable, :final sort, :final body):
      _writeQuantifier(out, 'forall', variable, sort, body);
    case core.PExists(:final variable, :final sort, :final body):
      _writeQuantifier(out, 'exists', variable, sort, body);
    case core.PSelect(:final arr, :final idx):
      out.write('(select ');
      _writePredicate(out, arr);
      out.write(' ');
      _writePredicate(out, idx);
      out.write(')');
    case core.PStore(:final arr, :final idx, :final val):
      out.write('(store ');
      _writePredicate(out, arr);
      out.write(' ');
      _writePredicate(out, idx);
      out.write(' ');
      _writePredicate(out, val);
      out.write(')');
  }
}

void _writeApp(StringBuffer out, String head, List<core.Predicate> args) {
  out.write('(');
  out.write(head);
  for (final a in args) {
    out.write(' ');
    _writePredicate(out, a);
  }
  out.write(')');
}

void _writeBinary(
    StringBuffer out, String op, core.Predicate a, core.Predicate b) {
  out.write('(');
  out.write(op);
  out.write(' ');
  _writePredicate(out, a);
  out.write(' ');
  _writePredicate(out, b);
  out.write(')');
}

void _writeQuantifier(StringBuffer out, String kind, String variable,
    core.Sort sort, core.Predicate body) {
  out.write('(');
  out.write(kind);
  out.write(' ((');
  out.write(variable);
  out.write(' ');
  _writeSort(out, sort);
  out.write(')) ');
  _writePredicate(out, body);
  out.write(')');
}

String _escapeString(String s) {
  final out = StringBuffer();
  for (final rune in s.runes) {
    if (rune == 0x22) {
      out.write('\\"');
    } else if (rune == 0x5C) {
      out.write('\\\\');
    } else if (rune == 0x0A) {
      out.write('\\n');
    } else if (rune == 0x09) {
      out.write('\\t');
    } else {
      out.writeCharCode(rune);
    }
  }
  return out.toString();
}

// ---------------------------------------------------------------------------
// Tokenizer
// ---------------------------------------------------------------------------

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
  const _Symbol(this.value);

  final String value;
}

final class _IntTok extends _Token {
  const _IntTok(this.value);

  final BigInt value;
}

/// Textual `n.d` form, parsed lazily for round-trip safety.
final class _Decimal extends _Token {
  const _Decimal(this.value);

  final String value;
}

final class _Str extends _Token {
  const _Str(this.value);

  final String value;
}

/// SMT-LIB `:keyword` (used for SetOption keys).
final class _Keyword extends _Token {
  const _Keyword(this.value);

  final String value;
}

/// Decode UTF-8 bytes, preserving BOMs as ordinary characters.
///
/// `utf8.decode` strips a *leading* BOM, but the reference's
/// `from_utf8` keeps BOMs everywhere — and tokenizer slices
/// legitimately *start* with BOM bytes (e.g. `(﻿cmd)`).
String _decodeBytes(List<int> bytes) {
  if (bytes.length >= 3 &&
      bytes[0] == 0xEF &&
      bytes[1] == 0xBB &&
      bytes[2] == 0xBF) {
    return '${String.fromCharCode(0xFEFF)}${utf8.decode(bytes.sublist(3))}';
  }
  return utf8.decode(bytes);
}

List<_Token> _tokenize(String input) {
  // Byte-faithful: offsets are UTF-8 byte offsets, exactly like the
  // reference. (Dart's String is always valid Unicode, so the
  // reference's `from_utf8` failure arms cannot occur here: every
  // slice below starts and ends on a character boundary.)
  final bytes = utf8.encode(input);
  final out = <_Token>[];
  var i = 0;
  while (i < bytes.length) {
    final b = bytes[i];
    if (b == 0x20 || b == 0x09 || b == 0x0A || b == 0x0D) {
      i += 1;
    } else if (b == 0x3B) {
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
    } else if (b == 0x3A) {
      // SMT-LIB keyword: `:produce-models` etc. Read like an atom
      // but tag as Keyword so we treat it specially.
      final (s, end) = _readAtom(bytes, i);
      out.add(_Keyword(s));
      i = end;
    } else {
      final (s, end) = _readAtom(bytes, i);
      final n = _parseInt(s);
      if (n != null) {
        out.add(_IntTok(n));
      } else if (_isDecimalLiteral(s)) {
        out.add(_Decimal(s));
      } else {
        out.add(_Symbol(s));
      }
      i = end;
    }
  }
  return out;
}

(String, int) _readString(List<int> bytes, int start) {
  // Collect raw bytes; decode UTF-8 once at end (avoids per-byte
  // truncation of multi-byte sequences).
  final buf = <int>[];
  var i = start + 1;
  while (i < bytes.length) {
    final b = bytes[i];
    if (b == 0x22) {
      // SMT-LIB v2.6 supports `""` as an embedded `"` (no
      // backslash escape). Check for that here.
      if (i + 1 < bytes.length && bytes[i + 1] == 0x22) {
        buf.add(0x22);
        i += 2;
        continue;
      }
      return (_decodeBytes(buf), i + 1);
    } else if (b == 0x5C) {
      if (i + 1 >= bytes.length) {
        throw const SmtLibBadString('unterminated escape');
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
        throw SmtLibBadString('unknown escape `\\${String.fromCharCode(e)}`');
      }
      i += 2;
    } else {
      buf.add(b);
      i += 1;
    }
  }
  throw const SmtLibBadString('unterminated string literal');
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
  return (_decodeBytes(bytes.sublist(start, i)), i);
}

/// Strict `[+-]?digits` in i128 range, or null (→ symbol/decimal).
/// Hand-rolled: `int.tryParse`/`BigInt.tryParse` accept surrounding
/// whitespace, which the reference's `parse::<i128>` rejects.
BigInt? _parseInt(String s) {
  // Unreachable: the tokenizer only calls this with non-empty atoms.
  // coverage:ignore-start
  if (s.isEmpty) {
    return null;
  }
  // coverage:ignore-end
  var rest = s;
  final first = s.codeUnitAt(0);
  if (first == 0x2D || first == 0x2B) {
    if (s.length == 1) {
      return null;
    }
    rest = s.substring(1);
  }
  for (var i = 0; i < rest.length; i++) {
    final c = rest.codeUnitAt(i);
    if (c < 0x30 || c > 0x39) {
      return null;
    }
  }
  final n = BigInt.parse(s);
  if (n < _minI128 || n > _maxI128) {
    return null;
  }
  return n;
}

bool _isDecimalLiteral(String s) {
  // SMT-LIB v2 decimals: `<digits>.<digits>` (both sides required).
  final dot = s.indexOf('.');
  if (dot < 0) {
    return false;
  }
  final l = s.substring(0, dot);
  final r = s.substring(dot + 1);
  if (l.isEmpty || r.isEmpty) {
    return false;
  }
  // `splitn(2)` semantics: a second dot lands in `r` and fails the
  // digit check below.
  for (var i = 0; i < l.length; i++) {
    final c = l.codeUnitAt(i);
    if (c < 0x30 || c > 0x39) {
      return false;
    }
  }
  for (var i = 0; i < r.length; i++) {
    final c = r.codeUnitAt(i);
    if (c < 0x30 || c > 0x39) {
      return false;
    }
  }
  return true;
}

// ---------------------------------------------------------------------------
// Parser — recursive-descent over the token stream
// ---------------------------------------------------------------------------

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
  _Parser({required this.tokens, required this.maxDepth});

  final List<_Token> tokens;
  final int maxDepth;
  int pos = 0;
  int depth = 0;

  bool get atEnd => pos >= tokens.length;

  _Token? peek() => pos < tokens.length ? tokens[pos] : null;

  _Token? advance() {
    // Unreachable: every caller peeks (or bounds-checks) first.
    // coverage:ignore-start
    if (pos >= tokens.length) {
      return null;
    }
    // coverage:ignore-end
    return tokens[pos++];
  }

  _Form parseForm() {
    final t = advance();
    // Unreachable (see advance): the top loop guards on atEnd and
    // the recursive call only follows a peeked token.
    // coverage:ignore-start
    if (t == null) {
      throw const SmtLibUnexpectedEof();
    }
    // coverage:ignore-end
    if (t is _Open) {
      depth += 1;
      if (depth > maxDepth) {
        throw SmtLibTooDeep(depth: depth, max: maxDepth);
      }
      final items = <_Form>[];
      while (true) {
        final p = peek();
        if (p == null) {
          throw const SmtLibUnexpectedEof();
        } else if (p is _Close) {
          advance();
          depth -= 1;
          return _List(items);
        } else {
          items.add(parseForm());
        }
      }
    } else if (t is _Close) {
      throw SmtLibUnexpectedCloseParen(offset: t.offset);
    } else {
      return _Atom(t);
    }
  }
}

// ---------------------------------------------------------------------------
// Top-level command dispatch
// ---------------------------------------------------------------------------

void _pushCommand(_Form form, List<ins.ConstraintInstr> out) {
  if (form is! _List) {
    throw const SmtLibBadCommand(
        command: '<top-level>', detail: 'expected a list');
  }
  final items = form.items;
  if (items.isEmpty) {
    throw const SmtLibUnexpectedEof();
  }
  final head = items[0];
  if (head is! _Atom) {
    throw const SmtLibBadCommand(
        command: '<unknown>', detail: 'first element must be a command symbol');
  }
  final headTok = head.token;
  if (headTok is! _Symbol) {
    throw const SmtLibBadCommand(
        command: '<unknown>', detail: 'first element must be a command symbol');
  }
  final cmd = headTok.value;
  final args = items.sublist(1);
  switch (cmd) {
    case 'set-logic':
      out.add(_parseSetLogic(args));
    case 'set-option':
      out.add(_parseSetOption(args));
    case 'declare-const':
      out.add(_parseDeclareConst(args));
    case 'declare-fun':
      out.add(_parseDeclareFun(args));
    case 'assert':
      out.add(_parseAssert(args));
    case 'check-sat':
      _expectArity('check-sat', args, 0);
      out.add(const ins.CheckSat());
    case 'get-model':
      _expectArity('get-model', args, 0);
      out.add(const ins.GetModel());
    case 'get-unsat-core':
      _expectArity('get-unsat-core', args, 0);
      out.add(const ins.GetUnsatCore());
    case 'push':
      _parsePushPop(args, true, out);
    case 'pop':
      _parsePushPop(args, false, out);
    case 'reset':
      _expectArity('reset', args, 0);
      out.add(const ins.Reset());
    case 'echo':
      out.add(_parseEcho(args));
    // Common SMT-LIB commands we silently accept-and-skip for v1
    // (until later PRs add explicit support). Keeping them as a
    // hard error makes parsing real-world benchmarks impossible.
    case 'set-info':
    case 'exit':
      break;
    default:
      throw SmtLibUnknownCommand(cmd);
  }
}

void _expectArity(String cmd, List<_Form> args, int n) {
  if (args.length != n) {
    throw SmtLibBadCommand(
        command: cmd, detail: 'expected $n args, got ${args.length}');
  }
}

ins.ConstraintInstr _parseSetLogic(List<_Form> args) {
  _expectArity('set-logic', args, 1);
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
      throw SmtLibBadLogic(sym);
  }
  return ins.SetLogic(logic: logic);
}

ins.ConstraintInstr _parseSetOption(List<_Form> args) {
  _expectArity('set-option', args, 2);
  final keyForm = args[0];
  final String key;
  if (keyForm is _Atom) {
    final keyTok = keyForm.token;
    if (keyTok is _Keyword) {
      key = keyTok.value;
    } else if (keyTok is _Symbol) {
      key = keyTok.value;
    } else {
      throw const SmtLibBadCommand(
          command: 'set-option', detail: 'key must be a (keyword) symbol');
    }
  } else {
    throw const SmtLibBadCommand(
        command: 'set-option', detail: 'key must be a (keyword) symbol');
  }
  final valueForm = args[1];
  final ins.OptionValue value;
  if (valueForm is _Atom) {
    final tok = valueForm.token;
    if (tok is _Symbol && tok.value == 'true') {
      value = const ins.OptionBool(true);
    } else if (tok is _Symbol && tok.value == 'false') {
      value = const ins.OptionBool(false);
    } else if (tok is _IntTok) {
      final n = tok.value;
      if (n < _minI64 || n > _maxI64) {
        throw SmtLibBadCommand(
            command: 'set-option',
            detail: "integer value $n doesn't fit in i64");
      }
      value = ins.OptionInt(n.toInt());
    } else if (tok is _Str) {
      value = ins.OptionStr(tok.value);
    } else {
      throw const SmtLibBadCommand(
          command: 'set-option', detail: 'value must be bool / int / string');
    }
  } else {
    throw const SmtLibBadCommand(
        command: 'set-option', detail: 'value must be bool / int / string');
  }
  return ins.SetOption(key: key, value: value);
}

ins.ConstraintInstr _parseDeclareConst(List<_Form> args) {
  _expectArity('declare-const', args, 2);
  final name = _atomToSymbol(args[0], 'declare-const');
  final sort = _parseSort(args[1]);
  return ins.DeclareVar(name: name, sort: sort);
}

ins.ConstraintInstr _parseDeclareFun(List<_Form> args) {
  _expectArity('declare-fun', args, 3);
  final name = _atomToSymbol(args[0], 'declare-fun');
  final sortsForm = args[1];
  if (sortsForm is! _List) {
    throw const SmtLibBadCommand(
        command: 'declare-fun',
        detail: 'second arg must be a (sort sort ...) list');
  }
  final argSorts = [for (final f in sortsForm.items) _parseSort(f)];
  final retSort = _parseSort(args[2]);
  if (argSorts.isEmpty) {
    // declare-fun with no args is the long form of declare-const.
    return ins.DeclareVar(name: name, sort: retSort);
  }
  return ins.DeclareFn(name: name, argSorts: argSorts, retSort: retSort);
}

ins.ConstraintInstr _parseAssert(List<_Form> args) {
  _expectArity('assert', args, 1);
  return ins.Assert(pred: _parseTerm(args[0]));
}

void _parsePushPop(
    List<_Form> args, bool isPush, List<ins.ConstraintInstr> out) {
  final String cmd = isPush ? 'push' : 'pop';
  final BigInt n;
  if (args.isEmpty) {
    n = BigInt.one;
  } else if (args.length == 1) {
    final a = args[0];
    if (a is _Atom && a.token is _IntTok) {
      n = (a.token as _IntTok).value;
    } else {
      throw SmtLibBadCommand(
          command: cmd, detail: 'argument must be an integer count');
    }
  } else {
    throw SmtLibBadCommand(
        command: cmd, detail: 'expected 0 or 1 args, got ${args.length}');
  }
  if (n < BigInt.zero || n > BigInt.from(10000)) {
    // Defensive cap: SMT-LIB itself doesn't bound this, but a
    // hostile (push 999999999999) would explode the IR. 10k is far
    // above any realistic interactive use.
    throw SmtLibBadCommand(
        command: cmd, detail: 'scope count $n out of range [0, 10_000]');
  }
  final count = n.toInt();
  for (var i = 0; i < count; i++) {
    out.add(isPush ? const ins.PushScope() : const ins.PopScope());
  }
}

ins.ConstraintInstr _parseEcho(List<_Form> args) {
  _expectArity('echo', args, 1);
  final a = args[0];
  if (a is _Atom && a.token is _Str) {
    return ins.Echo(msg: (a.token as _Str).value);
  }
  throw const SmtLibBadCommand(
      command: 'echo', detail: 'argument must be a string literal');
}

String _atomToSymbol(_Form form, String cmd) {
  if (form is _Atom && form.token is _Symbol) {
    return (form.token as _Symbol).value;
  }
  throw SmtLibBadCommand(command: cmd, detail: 'expected a symbol');
}

// ---------------------------------------------------------------------------
// Sort parsing
// ---------------------------------------------------------------------------

core.Sort _parseSort(_Form form) {
  if (form is _Atom && form.token is _Symbol) {
    final s = (form.token as _Symbol).value;
    switch (s) {
      case 'Bool':
        return const core.SortBool();
      case 'Int':
        return const core.SortInt();
      case 'Real':
        return const core.SortReal();
      default:
        return core.SortUninterpreted(s);
    }
  } else if (form is _List) {
    final items = form.items;
    if (items.isEmpty) {
      throw const SmtLibBadSort('()');
    }
    final headSym = _atomToSymbol(items[0], 'sort');
    final rest = items.sublist(1);
    if (headSym == '_') {
      // SMT-LIB indexed identifier: `(_ BitVec width)`.
      if (rest.isEmpty) {
        throw const SmtLibBadSort('(_) needs an identifier');
      }
      final kind = _atomToSymbol(rest[0], 'sort');
      if (kind != 'BitVec') {
        throw SmtLibBadSort('(_ $kind)');
      }
      if (rest.length < 2) {
        throw const SmtLibBadSort('(_ BitVec) needs width');
      }
      if (rest.length > 2) {
        throw const SmtLibBadSort('(_ BitVec) takes 1 arg');
      }
      final widthForm = rest[1];
      if (widthForm is! _Atom || widthForm.token is! _IntTok) {
        throw const SmtLibBadSort('(_ BitVec) width must be an integer');
      }
      final n = (widthForm.token as _IntTok).value;
      if (n < BigInt.zero || n > _maxU32) {
        throw SmtLibBadSort('(_ BitVec) width $n out of u32 range');
      }
      return core.SortBitVec(n.toInt());
    } else if (headSym == 'Array') {
      if (rest.isEmpty) {
        throw const SmtLibBadSort('(Array) needs idx sort');
      }
      if (rest.length < 2) {
        throw const SmtLibBadSort('(Array) needs val sort');
      }
      if (rest.length > 2) {
        throw const SmtLibBadSort('(Array) takes 2 args');
      }
      return core.SortArray(idx: _parseSort(rest[0]), val: _parseSort(rest[1]));
    } else {
      throw SmtLibBadSort(headSym);
    }
  } else {
    throw const SmtLibBadSort('non-symbol atom');
  }
}

// ---------------------------------------------------------------------------
// Term parsing
// ---------------------------------------------------------------------------

core.Predicate _parseTerm(_Form form) {
  if (form is! _Atom) {
    return _parseTermList((form as _List).items);
  }
  final tok = form.token;
  if (tok is _Symbol) {
    switch (tok.value) {
      case 'true':
        return const core.PBool(true);
      case 'false':
        return const core.PBool(false);
      default:
        return core.PVar(tok.value);
    }
  } else if (tok is _IntTok) {
    return core.PInt(tok.value);
  } else if (tok is _Decimal) {
    return _parseDecimal(tok.value);
  } else if (tok is _Str) {
    throw const SmtLibBadTerm('string literal in term');
  } else if (tok is _Keyword) {
    throw const SmtLibBadTerm(':keyword in term');
  }
  // The token-form parser converts `Open` into `_List` and never
  // emits a bare `Close`; this branch is structurally
  // unreachable. Defense in depth: return an error rather than
  // panicking if a refactor breaks the invariant.
  // coverage:ignore-start
  else {
    throw const SmtLibBadTerm('unexpected paren token in atom position');
  }
  // coverage:ignore-end
}

core.Predicate _parseDecimal(String s) {
  // `n.d` → Rational(n*10^d_len + d_val, 10^d_len).
  final dot = s.indexOf('.');
  final intPart = s.substring(0, dot);
  final fracPart = s.substring(dot + 1);
  // Both parts are ASCII digits (the tokenizer guarantees the shape);
  // the parses below can only fail on i128 overflow.
  final intVal = BigInt.parse(intPart);
  final fracVal = BigInt.parse(fracPart);
  if (intVal < _minI128 ||
      intVal > _maxI128 ||
      fracVal < _minI128 ||
      fracVal > _maxI128) {
    throw SmtLibBadInt(s);
  }
  final fracLen = fracPart.length;
  var pow = BigInt.one;
  for (var i = 0; i < fracLen; i++) {
    pow *= BigInt.from(10);
    if (pow > _maxI128) {
      throw SmtLibBadInt('decimal `$s` overflows i128');
    }
  }
  final num = intVal * pow + fracVal;
  if (num < _minI128 || num > _maxI128) {
    throw SmtLibBadInt('decimal `$s` overflows i128');
  }
  // `Rational.of` rejects `i128::MIN`; surface that as `BadInt`
  // here rather than letting the error escape. Unreachable: decimal
  // parts are non-negative, so `num` can never equal MIN (kept to
  // mirror the reference's defensive check).
  // coverage:ignore-start
  if (num == _minI128) {
    throw SmtLibBadInt(
        'decimal `$s` numerator equals i128::MIN (cannot be negated)');
  }
  // coverage:ignore-end
  return core.PReal(core.Rational.of(num, pow));
}

(core.Predicate, core.Predicate) _binary(List<core.Predicate> args, String op) {
  if (args.length != 2) {
    throw SmtLibBadTerm('`$op` expects 2 args, got ${args.length}');
  }
  return (args[0], args[1]);
}

/// Whether [form] is a `(- …)` list shape (the reference's
/// `matches!` guard on the `(* …)` coefficient form).
bool _isUnaryMinusForm(_Form form) {
  if (form is! _List || form.items.length != 2) {
    return false;
  }
  final head = form.items[0];
  if (head is! _Atom) {
    return false;
  }
  final tok = head.token;
  return tok is _Symbol && tok.value == '-';
}

core.Predicate _parseTermList(List<_Form> items) {
  if (items.isEmpty) {
    throw const SmtLibBadTerm('empty list');
  }
  final head = items[0];
  if (head is! _Atom) {
    throw const SmtLibBadTerm('non-symbol head');
  }
  final hop = head.token;
  if (hop is! _Symbol) {
    throw const SmtLibBadTerm('non-symbol head');
  }
  final op = hop.value;
  final args = items.sublist(1);
  List<core.Predicate> parseArgs() => [for (final a in args) _parseTerm(a)];

  switch (op) {
    // Raw constructors throughout: the reference builds its AST
    // nodes directly, without the smart-constructor simplifications.
    case 'and':
      return core.PAnd(parseArgs());
    case 'or':
      return core.POr(parseArgs());
    case 'not':
      final ps = parseArgs();
      if (ps.length != 1) {
        throw SmtLibBadTerm('`not` expects 1 arg, got ${ps.length}');
      }
      return core.PNot(ps[0]);
    case '=>':
      final (a, b) = _binary(parseArgs(), '=>');
      return core.PImplies(a, b);
    case '=':
      // SMT-LIB overloads `=` for both Eq and Iff — we always
      // produce Eq here (see the crate-level docs).
      final (a, b) = _binary(parseArgs(), '=');
      return core.PEq(a, b);
    case 'distinct':
    case '!=':
      final (a, b) = _binary(parseArgs(), 'distinct');
      return core.PNEq(a, b);
    case '+':
      return core.PAdd(parseArgs());
    case '-':
      // SMT-LIB unary minus: `(- n)` → -n.
      // Binary minus: `(- a b)` → a - b.
      final ps = parseArgs();
      if (ps.length == 1) {
        final p = ps[0];
        if (p is core.PInt) {
          // Reject `i128::MIN` — its negation overflows.
          if (p.value == _minI128) {
            throw SmtLibBadInt('(- ${p.value}) overflows i128');
          }
          return core.PInt(-p.value);
        } else if (p is core.PReal) {
          // Unreachable: `Rational.of` rejects MIN numerators at
          // construction (kept to mirror the reference's defense).
          // coverage:ignore-start
          if (p.value.num == _minI128) {
            throw SmtLibBadInt(
                '(- ${p.value.num}/${p.value.den}) overflows i128');
          }
          // coverage:ignore-end
          return core.PReal(core.Rational.of(-p.value.num, p.value.den));
        } else {
          // (- term) on a non-literal → `0 - term`.
          return core.PSub(core.PInt(BigInt.zero), p);
        }
      } else if (ps.length == 2) {
        return core.PSub(ps[0], ps[1]);
      } else {
        throw SmtLibBadTerm('`-` expects 1 or 2 args, got ${ps.length}');
      }
    case '*':
      // Linear: `(* coef term)`. coef must be an integer literal.
      if (args.length != 2) {
        throw SmtLibBadTerm('`*` expects 2 args, got ${args.length}');
      }
      final coefForm = args[0];
      final termForm = args[1];
      final BigInt coef;
      if (coefForm is _Atom && coefForm.token is _IntTok) {
        coef = (coefForm.token as _IntTok).value;
      } else if (_isUnaryMinusForm(coefForm)) {
        // (* (- 5) x) → coef = -5. Reject `i128::MIN`.
        final inner = (coefForm as _List).items[1];
        if (inner is _Atom && inner.token is _IntTok) {
          final n = (inner.token as _IntTok).value;
          if (n == _minI128) {
            throw SmtLibBadTerm('(* (- $n) ...) coefficient overflows i128');
          }
          coef = -n;
        } else {
          throw const SmtLibBadTerm(
              'first arg to `*` must be an integer literal (linear)');
        }
      } else {
        throw const SmtLibBadTerm(
            'first arg to `*` must be an integer literal (linear)');
      }
      return core.PMul(coef: coef, term: _parseTerm(termForm));
    case '/':
      // Rational literal: `(/ num den)`. Both must be int literals.
      if (args.length != 2) {
        throw SmtLibBadTerm('`/` expects 2 args, got ${args.length}');
      }
      final num = _parseTerm(args[0]);
      final den = _parseTerm(args[1]);
      if (num is core.PInt && den is core.PInt) {
        final n = num.value;
        final d = den.value;
        if (d == BigInt.zero) {
          throw const SmtLibBadTerm('(/ n 0) — division by zero');
        }
        if (n == _minI128 || d == _minI128) {
          throw const SmtLibBadTerm('(/ n d) — operand equals i128::MIN');
        }
        return core.PReal(core.Rational.of(n, d));
      }
      throw const SmtLibBadTerm(
          '`/` only accepts integer literals (rational literal)');
    case '<=':
      final (a, b) = _binary(parseArgs(), '<=');
      return core.PLe(a, b);
    case '<':
      final (a, b) = _binary(parseArgs(), '<');
      return core.PLt(a, b);
    case '>=':
      final (a, b) = _binary(parseArgs(), '>=');
      return core.PGe(a, b);
    case '>':
      final (a, b) = _binary(parseArgs(), '>');
      return core.PGt(a, b);
    case 'ite':
      final ps = parseArgs();
      if (ps.length != 3) {
        throw SmtLibBadTerm('`ite` expects 3 args, got ${ps.length}');
      }
      return core.PIte(ps[0], ps[1], ps[2]);
    case 'forall':
      return _parseQuantifier(true, args);
    case 'exists':
      return _parseQuantifier(false, args);
    case 'select':
      final (a, i) = _binary(parseArgs(), 'select');
      return core.PSelect(arr: a, idx: i);
    case 'store':
      final ps = parseArgs();
      if (ps.length != 3) {
        throw SmtLibBadTerm('`store` expects 3 args, got ${ps.length}');
      }
      return core.PStore(arr: ps[0], idx: ps[1], val: ps[2]);
    default:
      // Anything else: uninterpreted-function application.
      return core.PApply(f: op, args: parseArgs());
  }
}

core.Predicate _parseQuantifier(bool isForall, List<_Form> args) {
  if (args.length != 2) {
    throw SmtLibBadTerm(
        'quantifier expects 2 args (binders body), got ${args.length}');
  }
  final bindersForm = args[0];
  final bodyForm = args[1];
  if (bindersForm is! _List) {
    throw const SmtLibBadTerm('quantifier binders must be a list');
  }
  final binders = bindersForm.items;
  if (binders.isEmpty) {
    throw const SmtLibBadTerm('quantifier needs at least one binder');
  }
  final body = _parseTerm(bodyForm);
  // Lower multi-binder to nested single-binder quantifiers.
  var current = body;
  for (var i = binders.length - 1; i >= 0; i--) {
    final binder = binders[i];
    if (binder is! _List || binder.items.length != 2) {
      throw const SmtLibBadTerm('binder must be (name sort)');
    }
    final v = _atomToSymbol(binder.items[0], 'binder');
    final sort = _parseSort(binder.items[1]);
    current = isForall
        ? core.PForall(variable: v, sort: sort, body: current)
        : core.PExists(variable: v, sort: sort, body: current);
  }
  return current;
}
