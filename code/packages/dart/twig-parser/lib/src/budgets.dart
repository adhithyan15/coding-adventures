/// Input budgets every Twig consumer inherits.
///
/// A security review found an attack that reaches the compiler and
/// the type checker before any of them runs: names. A record
/// declaration makes the toolchain *invent* names (a predicate plus
/// one accessor per field), and each accessor name repeats the
/// record's name — so unbounded names × unbounded fields means
/// unbounded allocation before any instruction budget counts a thing.
///
/// Two budgets close the name attack, here in the parser, so that
/// every consumer is covered by the one place they all go through
/// (plus the token budget, which is what bounds the parser's peak
/// memory):
///
/// | Budget | Limit | Enforced | Why this number |
/// |--------|-------|----------|-----------------|
/// | [maxNameBytes] | 256 | every `NAME` token, in [parseToAst] before the grammar parser runs | the longest name in the repo's Twig (`cst-parser.tw`) is 33 bytes; 256 matches common identifier caps with room to spare |
/// | [maxGeneratedNameBytes] | 1 MiB | the generated-name formula summed over the program, in [extractProgram] and by each consumer that invents the names, *before* it formats one | no more name bytes than the source budget allows of source; the repo's most record-heavy file (`ast.tw`) generates 467 bytes |
/// | [maxTokens] | 2²⁰ | the lexer's output, in [parseToAst] before the grammar parser runs | the same number as the IR compiler's CST-items budget: every token is a CST item, so a longer token stream could only ever be refused later |
///
/// [maxTokens] is also what bounds the parser's peak memory: the
/// grammar parser's tree is a bounded number of nodes per token, so
/// capping tokens before parsing caps the tree being built, without
/// changing the shared `GrammarParser`.
library;

import 'package:coding_adventures_lexer/lexer.dart';

import 'ast.dart';
import 'errors.dart';

/// Bytes in one `NAME` token (an identifier, a symbol, a record,
/// field or variant name).
const int maxNameBytes = 256;

/// Bytes of names the toolchain invents from record and union
/// declarations (predicates and accessors), summed over a program.
const int maxGeneratedNameBytes = 1 << 20;

/// Tokens the lexer may hand the grammar parser.
const int maxTokens = 1 << 20;

TwigParseError _breach(String which, int limit, int line, int column) =>
    TwigParseError(
        message: '$which exceeds the limit of $limit',
        line: line,
        column: column);

/// Refuse a token stream longer than [maxTokens], or a `NAME` token
/// longer than [maxNameBytes]. One pass, before the grammar parser.
void checkTokens(List<Token> tokens) {
  if (tokens.length > maxTokens) {
    final t = tokens[maxTokens];
    throw _breach('tokens', maxTokens, t.line, t.column);
  }
  for (final t in tokens) {
    checkNameToken(t);
  }
}

/// Refuse `t` if it is a `NAME` longer than [maxNameBytes]. Public
/// so a consumer of a hand-built tree applies the same rule to
/// tokens that never came through the lexer.
void checkNameToken(Token t) {
  // Byte length (not UTF-16 length): astral names cost 4 bytes per
  // char, and the bound guards byte-sized downstream allocation.
  if (_utf8Length(t.value) > maxNameBytes && t.type == 'NAME') {
    throw _breach('name bytes', maxNameBytes, t.line, t.column);
  }
}

int _utf8Length(String s) {
  var n = 0;
  for (var i = 0; i < s.length; i++) {
    final c = s.codeUnitAt(i);
    if (c < 0x80) {
      n += 1;
    } else if (c < 0x800) {
      n += 2;
    } else if (c >= 0xd800 && c <= 0xdbff && i + 1 < s.length) {
      final d = s.codeUnitAt(i + 1);
      if (d >= 0xdc00 && d <= 0xdfff) {
        n += 4;
        i++;
      } else {
        n += 3;
      }
    } else {
      n += 3;
    }
  }
  return n;
}

/// The bytes of names a record (or one union variant) called
/// `nameLen` bytes long with fields of the given lengths makes the
/// toolchain invent: the predicate plus one accessor per field.
/// Saturating, so a hostile count cannot wrap.
int generatedNameBytes(int nameLen, Iterable<int> fieldLens) {
  var perName = _saturatingAdd(nameLen, 1);
  var total = perName;
  for (final field in fieldLens) {
    total = _saturatingAdd(_saturatingAdd(total, perName), field);
  }
  return total;
}

int _saturatingAdd(int a, int b) {
  const maxInt = 9223372036854775807;
  if (a > maxInt - b) return maxInt;
  return a + b;
}

/// A running total against [maxGeneratedNameBytes]: each consumer
/// that invents the names keeps one and calls [add] *before*
/// formatting a declaration's names.
final class GeneratedNameBudget {
  int _bytes = 0;

  /// Charge one declaration's [generatedNameBytes]; refuse it, at
  /// (`line`, `column`), if the program total goes over the budget.
  void add(int bytes, int line, int column) {
    _bytes = _saturatingAdd(_bytes, bytes);
    if (_bytes > maxGeneratedNameBytes) {
      throw _breach(
          'generated name bytes', maxGeneratedNameBytes, line, column);
    }
  }

  @override
  bool operator ==(Object other) =>
      other is GeneratedNameBudget && other._bytes == _bytes;

  @override
  int get hashCode => _bytes.hashCode;
}

/// Check a whole program's records and unions against
/// [maxGeneratedNameBytes], without formatting a name. Run by
/// [extractProgram], and by the type checker for a `Program` it did
/// not extract itself.
void checkGeneratedNames(Program program) {
  final budget = GeneratedNameBudget();
  for (final form in program.forms) {
    if (form is RecordDef) {
      final r = form;
      // Byte lengths, as the reference counts them: UTF-16 units
      // under-count astral names and would weaken the bound.
      final bytes = generatedNameBytes(
          _utf8Length(r.name), [for (final f in r.fields) _utf8Length(f.name)]);
      budget.add(bytes, r.line, r.column);
    } else if (form is UnionDef) {
      final u = form;
      for (final v in u.variants) {
        final bytes = generatedNameBytes(_utf8Length(v.name),
            [for (final f in v.fields) _utf8Length(f.name)]);
        budget.add(bytes, u.line, u.column);
      }
    }
  }
}
