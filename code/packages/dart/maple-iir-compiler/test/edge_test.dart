/// Edge tests: hand-built trees for every defensive arm, exact
/// rejection strings, guard boundaries, error positions, module
/// shape, and renderer corner pins.
library;

import 'package:coding_adventures_maple_iir_compiler/maple_iir_compiler.dart';
import 'package:coding_adventures_maple_vm/maple_vm.dart';
import 'package:coding_adventures_dynval_runtime/dynval_runtime.dart';
import 'package:coding_adventures_dynval_runtime/src/builtins.dart' as builtins;
import 'package:coding_adventures_lexer/lexer.dart';
import 'package:coding_adventures_parser/parser.dart';
import 'package:coding_adventures_symbolic_ir/symbolic_ir.dart' as sir;
import 'package:test/test.dart';

import 'oracle_test.dart' as oracle;

ASTNode node(String rule, List<Object> children, {int? line, int? col}) =>
    ASTNode(
        ruleName: rule, children: children, startLine: line, startColumn: col);

Token tok(String type, String value, {int line = 7, int column = 9}) =>
    Token(type: type, value: value, line: line, column: column);

ASTNode prog(List<ASTNode> lines) => node('program', lines);

ASTNode line(ASTNode stmt) => node('statement_line', [stmt]);

ASTNode stmt(Object expr) => node('statement', [expr]);

ASTNode num(String value) => node('atom', [tok('NUMBER', value)]);

ASTNode name(String value) => node('atom', [tok('NAME', value)]);

MapleIirError fails(void Function() f) {
  try {
    f();
  } on MapleIirError catch (e) {
    return e;
  }
  fail('expected MapleIirError');
}

const unsupportedSuffix =
    'are not supported in this v0 slice \u2014 see maple-iir-vm.md';

void main() {
  group('lower file', () {
    test('non-program root reports its rule and position', () {
      final e = fails(() => compile(node('expr', [], line: 4, col: 5), 't'));
      expect(e.message, equals('expected `program` root, got `expr`'));
      expect(e.line, equals(4));
      expect(e.column, equals(5));
    });

    test('missing positions default to one one', () {
      final e = fails(() => compile(node('expr', []), 't'));
      expect(e.line, equals(1));
      expect(e.column, equals(1));
    });

    test('empty program evaluates to nil', () {
      final module = compile(prog([]), 't');
      expect(module.functions.map((f) => f.name), equals(['main']));
      expect(module.entryPoint, equals('main'));
      expect(run(module).isNil(), isTrue);
    });

    test('program with only junk children evaluates to nil', () {
      final module = compile(
          prog([
            node('expr', [tok('NUMBER', '1')])
          ]),
          't');
      expect(run(module).isNil(), isTrue);
    });

    test('a bare trailing statement lowers directly', () {
      // `program = { statement_line } [ statement ]` — the final
      // statement needs no terminator wrapper.
      final module = compile(prog([stmt(tok('NUMBER', '7'))]), 't');
      expect(run(module).asInt(), equals(7));
    });

    test('bare statement after lines wins', () {
      final module = compile(
          prog([line(stmt(tok('NUMBER', '1'))), stmt(tok('NUMBER', '2'))]),
          't');
      expect(run(module).asInt(), equals(2));
    });

    test('lines without a statement child are skipped', () {
      // A blank/terminator-only line: a `statement_line` with no
      // `statement` child contributes nothing.
      final module = compile(
          prog([
            node('statement_line', [tok('NEWLINE', '\n')]),
            line(stmt(tok('NUMBER', '3'))),
            node('statement_line', []),
          ]),
          't');
      expect(run(module).asInt(), equals(3));
    });

    test('only blank lines evaluates to nil', () {
      final module = compile(
          prog([
            node('statement_line', [tok('NEWLINE', '\n')])
          ]),
          't');
      expect(run(module).isNil(), isTrue);
    });

    test('last statement wins', () {
      final module = compile(
          prog(
              [line(stmt(tok('NUMBER', '1'))), line(stmt(tok('NUMBER', '2')))]),
          't');
      expect(run(module).asInt(), equals(2));
    });
  });

  group('dispatch', () {
    test('nested program node is rejected', () {
      final e =
          fails(() => compile(prog([line(stmt(node('program', [])))]), 't'));
      expect(e.message, equals('nested program node is not an expression'));
    });

    test('nested statement line with no expression child', () {
      // `lower_file` never lowers a `statement_line` directly (it
      // looks up the `statement` child itself), so this message only
      // fires for a `statement_line` nested inside an expression.
      final e = fails(
          () => compile(prog([line(stmt(node('statement_line', [])))]), 't'));
      expect(e.message, equals('`statement_line` has no expression child'));
    });

    test('statement with no expression child', () {
      final e = fails(() => compile(prog([line(node('statement', []))]), 't'));
      expect(e.message, equals('`statement` has no expression child'));
    });

    test('if rejected with exact message', () {
      final e =
          fails(() => compile(prog([line(stmt(node('if_expr', [])))]), 't'));
      expect(e.message, equals('if/then/elif/else $unsupportedSuffix'));
    });

    test('rules without a lowering report their names', () {
      // Maple has no `expression` rule (it is `expr`), and no
      // group_expr/cons/vector/row rules at all — all fall to the
      // default arm.
      for (final rule in ['expression', 'group_expr', 'cons', 'vector']) {
        final e = fails(() => compile(prog([line(stmt(node(rule, [])))]), 't'));
        expect(e.message, equals('no lowering for rule `$rule`'), reason: rule);
      }
    });

    test('arglist is not a scalar expression', () {
      final e =
          fails(() => compile(prog([line(stmt(node('arglist', [])))]), 't'));
      expect(e.message,
          equals('an arglist cannot be lowered as a scalar expression'));
    });

    test('logical operators rejected with exact message', () {
      for (final rule in ['logical_or', 'logical_and', 'logical_not']) {
        final e = fails(() => compile(prog([line(stmt(node(rule, [])))]), 't'));
        expect(
            e.message,
            equals("'and'/'or'/'not' logical expressions "
                '$unsupportedSuffix'),
            reason: rule);
      }
    });

    test('comparison rejected with exact message', () {
      final e =
          fails(() => compile(prog([line(stmt(node('comparison', [])))]), 't'));
      expect(e.message,
          equals('comparisons (=, <>, <, >, <=, >=) $unsupportedSuffix'));
    });

    test('power rejected with exact message', () {
      final e =
          fails(() => compile(prog([line(stmt(node('power', [])))]), 't'));
      expect(e.message, equals('exponentiation (^) $unsupportedSuffix'));
    });

    test('list literal rejected with exact message', () {
      final e = fails(
          () => compile(prog([line(stmt(node('list_literal', [])))]), 't'));
      expect(e.message, equals('list literals ([...]) $unsupportedSuffix'));
    });

    test('set literal rejected with exact message', () {
      final e = fails(
          () => compile(prog([line(stmt(node('set_literal', [])))]), 't'));
      expect(e.message, equals('set literals ({...}) $unsupportedSuffix'));
    });
  });

  group('depth and chain guards', () {
    test('nesting past 256 multi-child levels is rejected', () {
      Object inner = tok('NUMBER', '1');
      for (var i = 0; i < 300; i++) {
        inner = node('additive', [inner, tok('PLUS', '+'), tok('NUMBER', '1')]);
      }
      final e = fails(() => compile(prog([line(stmt(inner))]), 't'));
      expect(e.message,
          equals('expression nesting too deep (exceeds 256 levels)'));
    });

    test('chain with 257 operands is rejected', () {
      final kids = <Object>[];
      for (var i = 0; i < 257; i++) {
        if (i > 0) {
          kids.add(tok('PLUS', '+'));
        }
        kids.add(num('1'));
      }
      final e =
          fails(() => compile(prog([line(stmt(node('additive', kids)))]), 't'));
      expect(e.message,
          equals('expression chain too long (257 operands, exceeds 256)'));
    });

    test('chain with exactly 256 operands passes', () {
      final kids = <Object>[];
      for (var i = 0; i < 256; i++) {
        if (i > 0) {
          kids.add(tok('PLUS', '+'));
        }
        kids.add(num('1'));
      }
      final module = compile(prog([line(stmt(node('additive', kids)))]), 't');
      expect(run(module).asInt(), equals(256));
    });
  });

  group('assignment', () {
    test('assignment without an operator passes through', () {
      // Multi-child so the node survives unwrapping and truly
      // exercises the no-operator path (a single child would peel
      // before dispatch and never reach `lower_assignment`).
      final module = compile(
          prog([
            line(stmt(node('assignment', [num('5'), num('6')])))
          ]),
          't');
      expect(run(module).asInt(), equals(5));
    });

    test('multi-child statement lowers its first child', () {
      final module = compile(
          prog([
            line(node('statement', [num('5'), num('6')]))
          ]),
          't');
      expect(run(module).asInt(), equals(5));
    });

    test('operator-less assignment with no child reports its rule', () {
      final e =
          fails(() => compile(prog([line(stmt(node('assignment', [])))]), 't'));
      expect(e.message, equals('`assignment` has no expression child'));
    });

    test('a colon is not an assignment operator', () {
      // Maple has exactly one assignment token (ASSIGN); a COLON
      // finds no operator, so the node passes through to the
      // first-node path — which then reports the missing child.
      final e = fails(() => compile(
          prog([
            line(stmt(node('assignment',
                [tok('NAME', 'x'), tok('COLON', ':'), tok('NUMBER', '1')])))
          ]),
          't'));
      expect(e.message, equals('`assignment` has no expression child'));
    });

    test('node in the operator slot is not the assign form', () {
      // children[1] is a node, so the shape test fails and the
      // first node child lowers directly.
      final module = compile(
          prog([
            line(stmt(node('assignment',
                [tok('NAME', 'x'), num('5'), tok('NUMBER', '1')])))
          ]),
          't');
      expect(run(module).asInt(), equals(5));
    });

    test('short assignment passes through to first-node', () {
      // Not the three-child form, so no `malformed` arm exists —
      // the node passes through and reports the missing child.
      final e = fails(() => compile(
          prog([
            line(stmt(
                node('assignment', [tok('ASSIGN', ':='), tok('NUMBER', '1')])))
          ]),
          't'));
      expect(e.message, equals('`assignment` has no expression child'));
    });

    test('non-token lhs is rejected', () {
      final e = fails(() => compile(
          prog([
            line(stmt(node('assignment',
                [num('5'), tok('ASSIGN', ':='), tok('NUMBER', '1')])))
          ]),
          't'));
      expect(e.message, equals('assignment lhs must be a bare NAME'));
    });

    test('non-name token lhs is rejected', () {
      final e = fails(() => compile(
          prog([
            line(stmt(node('assignment',
                [tok('NUMBER', '5'), tok('ASSIGN', ':='), tok('NUMBER', '1')])))
          ]),
          't'));
      expect(e.message, equals('assignment lhs must be a bare NAME'));
    });

    test('wrapped name target is not a bare name', () {
      // No peeling here: the LHS must be a NAME *token*, so even a
      // single-child wrapper around one is rejected.
      final e = fails(() => compile(
          prog([
            line(stmt(node('assignment',
                [name('x'), tok('ASSIGN', ':='), tok('NUMBER', '7')])))
          ]),
          't'));
      expect(e.message, equals('assignment lhs must be a bare NAME'));
    });

    test('arrow rhs is rejected with exact message', () {
      final e = fails(() => compile(
          prog([
            line(stmt(node('assignment', [
              tok('NAME', 'f'),
              tok('ASSIGN', ':='),
              node('arrow_def', [tok('NAME', 'x')])
            ])))
          ]),
          't'));
      expect(
          e.message,
          equals('arrow function definition (f := x -> body) -- v0 has no '
              'user-defined-function support $unsupportedSuffix'));
    });

    test('node right-hand side binds under a bare name', () {
      final module = compile(
          prog([
            line(stmt(node('assignment',
                [tok('NAME', 'x'), tok('ASSIGN', ':='), num('7')]))),
            line(stmt(tok('NAME', 'x')))
          ]),
          't');
      expect(run(module).asInt(), equals(7));
    });

    test('token right-hand side lowers directly', () {
      final module = compile(
          prog([
            line(stmt(node('assignment',
                [tok('NAME', 'x'), tok('ASSIGN', ':='), tok('NUMBER', '7')]))),
            line(stmt(tok('NAME', 'x')))
          ]),
          't');
      expect(run(module).asInt(), equals(7));
    });
  });

  group('unary, postfix, group, chains', () {
    test('unary with three children is malformed', () {
      final e = fails(() => compile(
          prog([
            line(stmt(node('unary',
                [tok('MINUS', '-'), tok('NUMBER', '1'), tok('NUMBER', '2')])))
          ]),
          't'));
      expect(e.message, equals('malformed unary node'));
    });

    test('unary with no children is malformed', () {
      final e =
          fails(() => compile(prog([line(stmt(node('unary', [])))]), 't'));
      expect(e.message, equals('malformed unary node'));
    });

    test('unary always negates, ignoring its first child', () {
      // Maple's grammar has no unary plus, so the lowerer never
      // inspects children[0] at all — not even to check it is a
      // token.
      for (final first in <Object>[
        tok('MINUS', '-'),
        tok('PLUS', '+'),
        tok('TIMES', '*'),
        num('9'),
      ]) {
        final module = compile(
            prog([
              line(stmt(node('unary', [first, tok('NUMBER', '5')])))
            ]),
            't');
        expect(run(module).asInt(), equals(-5));
      }
    });

    test('unary minus of a symbol builds a Neg Apply', () {
      final module = compileSource('-x;\n', 't');
      final head = builtins.car([run(module)]);
      expect(nameOf(head.asSymbol()!), equals('Neg'));
    });

    test('negating i64 min loses literalness', () {
      // `-MIN` is unrepresentable, so the negation stays concrete
      // but non-literal — and a division by it is unverifiable.
      final e =
          fails(() => compileSource('1 / -(-9223372036854775807 - 1);\n', 't'));
      expect(e.message.contains('non-literal'), isTrue,
          reason: 'message was: ${e.message}');
    });

    test('negating a bound variable keeps its value', () {
      expect(evalIntVia('x := 5;\n-x;\n'), equals(-5));
    });

    test('postfix with no base is malformed', () {
      final e =
          fails(() => compile(prog([line(stmt(node('postfix', [])))]), 't'));
      expect(e.message, equals('postfix has no base'));
    });

    test('postfix call rejected with exact message', () {
      final e = fails(() => compile(
          prog([
            line(stmt(node('postfix', [
              tok('NAME', 'f'),
              tok('LPAREN', '('),
              tok('NAME', 'x'),
              tok('RPAREN', ')'),
            ])))
          ]),
          't'));
      expect(
          e.message,
          equals('function calls (e.g. f(x)) '
              '$unsupportedSuffix'));
    });

    test('lparen outside the suffix slot is not a call', () {
      // Only children[1] is inspected: an LPAREN at children[0]
      // lowers as the base — straight into the unexpected-token
      // arm.
      final e = fails(() => compile(
          prog([
            line(stmt(node('postfix', [
              tok('LPAREN', '('),
              tok('NUMBER', '1'),
            ])))
          ]),
          't'));
      expect(e.message, equals('unexpected token `LPAREN` = "("'));
    });

    test('postfix without a call lowers its base', () {
      final module = compile(
          prog([
            line(
                stmt(node('postfix', [tok('NUMBER', '1'), tok('NUMBER', '2')])))
          ]),
          't');
      expect(run(module).asInt(), equals(1));
    });

    test('group with no node child is empty', () {
      final e =
          fails(() => compile(prog([line(stmt(node('group', [])))]), 't'));
      expect(e.message, equals('empty group `( )`'));
    });

    test('binary chain with no children is empty', () {
      final e =
          fails(() => compile(prog([line(stmt(node('additive', [])))]), 't'));
      expect(e.message, equals('empty binary chain'));
    });

    test('non-operator in operator position', () {
      for (final op in <Object>[
        tok('ASSIGN', ':='),
        num('9'),
      ]) {
        final e = fails(() => compile(
            prog([
              line(stmt(node(
                  'additive', [tok('NUMBER', '1'), op, tok('NUMBER', '2')])))
            ]),
            't'));
        expect(e.message, equals('expected a binary operator'));
      }
    });

    test('star is not a maple operator', () {
      // `maple.tokens` spells multiplication `TIMES`, so a `STAR`
      // token in operator position is rejected — unlike Macsyma.
      final e = fails(() => compile(
          prog([
            line(stmt(node('additive',
                [tok('NUMBER', '2'), tok('STAR', '*'), tok('NUMBER', '3')])))
          ]),
          't'));
      expect(e.message, equals('expected a binary operator'));
    });

    test('trailing operator has no right operand', () {
      final e = fails(() => compile(
          prog([
            line(stmt(node('additive', [tok('NUMBER', '1'), tok('PLUS', '+')])))
          ]),
          't'));
      expect(e.message, equals('binary operator with no right operand'));
    });
  });

  group('tokens and numbers', () {
    test('unexpected token reports type, value, and position', () {
      final e = fails(() => compile(
          prog([
            line(stmt(node('atom', [tok('ASSIGN', ':=', line: 7, column: 9)])))
          ]),
          't'));
      expect(e.message, equals('unexpected token `ASSIGN` = ":="'));
      expect(e.line, equals(7));
      expect(e.column, equals(9));
    });

    test('string tokens fall through to unexpected token', () {
      // Maple has no STRING token; one only arrives via a
      // hand-built tree, and the lowerer has no arm for it.
      final e = fails(() => compile(
          prog([
            line(stmt(node('atom', [tok('STRING', 'hi')])))
          ]),
          't'));
      expect(e.message, equals('unexpected token `STRING` = "hi"'));
    });

    test('boolean keywords rejected with exact message', () {
      for (final source in ['true;\n', 'false;\n']) {
        final e = fails(() => compileSource(source, 't'));
        expect(e.message,
            equals('boolean literals (true/false) $unsupportedSuffix'),
            reason: source);
      }
    });

    test('non-boolean keyword falls through to unexpected token', () {
      final e = fails(() => compile(
          prog([
            line(stmt(node('atom', [tok('KEYWORD', 'elif')])))
          ]),
          't'));
      expect(e.message, equals('unexpected token `KEYWORD` = "elif"'));
    });

    test('exponent floats rejected with exact message', () {
      for (final lexeme in ['1e3', '1E3']) {
        final e = fails(() => compile(
            prog([
              line(stmt(node('atom', [tok('NUMBER', lexeme)])))
            ]),
            't'));
        expect(
            e.message,
            equals('floating-point literals (not representable in v0) '
                '$unsupportedSuffix'),
            reason: lexeme);
      }
    });

    test('too-large integer rejected with exact message', () {
      final e = fails(() => compile(
          prog([
            line(stmt(node('atom', [tok('NUMBER', '9999999999999999999999')])))
          ]),
          't'));
      expect(
          e.message,
          equals('an integer literal too large for i64 '
              '(bignum is not representable in v0) $unsupportedSuffix'));
    });

    test('leading-plus integer matches the reference', () {
      final module = compile(
          prog([
            line(stmt(node('atom', [tok('NUMBER', '+12')])))
          ]),
          't');
      expect(run(module).asInt(), equals(12));
    });
  });

  group('division exactness messages', () {
    test('non-exact division message is exact', () {
      final e = fails(() => compileSource('7 / 2;\n', 't'));
      expect(
          e.message,
          equals('this division does not divide evenly; the exact result '
              'would be a rational, which is not representable in v0 '
              '(see maple-iir-vm.md)'));
    });

    test('non-literal division message is exact', () {
      final e = fails(() => compileSource('x := 6;\nx / 2;\n', 't'));
      expect(
          e.message,
          equals('division of a non-literal value cannot be verified exact '
              'at compile time in v0 (only literal / literal is supported); '
              'see maple-iir-vm.md'));
    });

    test('min over neg one message is exact', () {
      final e =
          fails(() => compileSource('(-9223372036854775807 - 1) / -1;\n', 't'));
      expect(
          e.message,
          equals('this division cannot be evaluated in v0 '
              '(i64::MIN / -1 is not representable)'));
    });

    test('division by zero message is exact', () {
      final e = fails(() => compileSource('1 / 0;\n', 't'));
      expect(e.message, equals('division by zero'));
    });

    test('overflowed literal is no longer verifiable', () {
      final e =
          fails(() => compileSource('(9223372036854775807 + 1) / 2;\n', 't'));
      expect(e.message.contains('non-literal'), isTrue,
          reason: 'message was: ${e.message}');
    });

    test('overflowing add, sub, and mul still compile', () {
      // Overflow only clears the tracked literal (used solely by the
      // `/` exactness check); the arithmetic itself still emits.
      for (final source in [
        '9223372036854775807 + 1;\n',
        '(-9223372036854775807 - 1) - 1;\n',
        '9223372036854775807 * 2;\n',
      ]) {
        compileSource(source, 't');
      }
    });
  });

  group('positions and module shape', () {
    test('parse errors report at one one', () {
      for (final source in ['2 +', '(((', 'x := ']) {
        final e = fails(() => compileSource(source, 't'));
        expect(e.message.startsWith('parse error: '), isTrue,
            reason: 'message was: ${e.message}');
        expect(e.line, equals(1));
        expect(e.column, equals(1));
      }
    });

    test('lexer errors map to a clean parse error', () {
      final e = fails(() => compileSource('`', 't'));
      expect(e.message,
          equals('parse error: Lexer error at 1:1: Unexpected sequence.'));
      expect(e.line, equals(1));
      expect(e.column, equals(1));
    });

    test('unary plus is a parse error, not a lowering', () {
      // The grammar has no unary-plus alternative at all.
      final e = fails(() => compileSource('+5;\n', 't'));
      expect(e.message.startsWith('parse error: '), isTrue,
          reason: 'message was: ${e.message}');
    });

    test('module shape and register count', () {
      final module = compileSource('42;\n', 't');
      expect(module.name, equals('t'));
      expect(module.language, equals('maple'));
      expect(module.functions.length, equals(1));
      final main = module.functions.first;
      expect(main.name, equals('main'));
      expect(main.registerCount, equals(1));
      expect(main.instructions.last.op, equals('ret'));
    });

    test('empty source evaluates to nil', () {
      expect(run(compileSource('', 't')).isNil(), isTrue);
    });

    test('every accepted corpus program validates clean', () {
      for (final source in [
        '42;\n',
        '2 + 3;\n',
        '2 + 3 * 4;\n',
        '1 + 2 + 3 + 4;\n',
        '-5 + 3;\n',
        '-(5 + 3);\n',
        '(2 + 3) * 4;\n',
        '20 / 4;\n',
        '-4 / 2;\n',
        'x := 3;\nx + 1;\n',
        'x := 3;\nx := x + 1;\nx;\n',
        'a := 2;\nb := 3;\na * b;\n',
        'x;\n',
        'x + y;\n',
        '2 * x;\n',
        'x - y;\n',
        'x / y;\n',
        '-x;\n',
        'x + y + z;\n',
        'x := 2;\nx + y;\n',
      ]) {
        final module = compileSource(source, 't');
        expect(module.validate(), isEmpty, reason: source);
      }
    });
  });

  group('error value', () {
    test('text, equality, and hash', () {
      const e = MapleIirError(message: 'msg', line: 3, column: 7);
      expect(e.toString(), equals('MapleIirError at 3:7: msg'));
      expect(
          e, equals(const MapleIirError(message: 'msg', line: 3, column: 7)));
      expect(
          e.hashCode,
          equals(const MapleIirError(message: 'msg', line: 3, column: 7)
              .hashCode));
      expect(e == 'msg', isFalse);
      expect(
          e,
          isNot(equals(
              const MapleIirError(message: 'other', line: 3, column: 7))));
      expect(
          e,
          isNot(
              equals(const MapleIirError(message: 'msg', line: 4, column: 7))));
      expect(
          e,
          isNot(
              equals(const MapleIirError(message: 'msg', line: 3, column: 8))));
    });
  });

  group('renderer pins', () {
    test('atoms print bare', () {
      expect(oracle.printMaple(sir.intNode(42)), equals('42'));
      expect(oracle.printMaple(sir.flt(1.5)), equals('1.5'));
      expect(oracle.printMaple(sir.rat(1, 3)), equals('1/3'));
      expect(oracle.printMaple(sir.sym('x')), equals('x'));
    });

    test('true false symbols print lowercase', () {
      expect(oracle.printMaple(sir.sym('True')), equals('true'));
      expect(oracle.printMaple(sir.sym('False')), equals('false'));
    });

    test('arithmetic prints infix', () {
      expect(
          oracle.printMaple(
              sir.apply(sir.sym(sir.add), [sir.sym('x'), sir.intNode(1)])),
          equals('x + 1'));
      expect(
          oracle.printMaple(
              sir.apply(sir.sym(sir.mul), [sir.sym('x'), sir.intNode(2)])),
          equals('x*2'));
      expect(
          oracle.printMaple(
              sir.apply(sir.sym(sir.div), [sir.sym('x'), sir.intNode(2)])),
          equals('x/2'));
    });

    test('precedence forces parens on the looser child', () {
      final e = sir.apply(sir.sym(sir.mul), [
        sir.apply(sir.sym(sir.add), [sir.sym('a'), sir.sym('b')]),
        sir.sym('c')
      ]);
      expect(oracle.printMaple(e), equals('(a + b)*c'));
    });

    test('power prints caret right associative', () {
      final e = sir.apply(sir.sym(sir.pow), [
        sir.sym('a'),
        sir.apply(sir.sym(sir.pow), [sir.sym('b'), sir.sym('c')])
      ]);
      expect(oracle.printMaple(e), equals('a^b^c'));
    });

    test('negation and not print prefix', () {
      expect(oracle.printMaple(sir.apply(sir.sym(sir.neg), [sir.sym('x')])),
          equals('-x'));
      expect(oracle.printMaple(sir.apply(sir.sym(sir.not), [sir.sym('a')])),
          equals('not a'));
    });

    test('logic chain prints flat', () {
      final e = sir
          .apply(sir.sym(sir.or), [sir.sym('a'), sir.sym('b'), sir.sym('c')]);
      expect(oracle.printMaple(e), equals('a or b or c'));
    });

    test('single logic arg renders the child', () {
      final e = sir.apply(sir.sym(sir.and), [sir.sym('a')]);
      expect(oracle.printMaple(e), equals('a'));
    });

    test('comparisons print maple spelling', () {
      expect(
          oracle.printMaple(
              sir.apply(sir.sym(sir.equal), [sir.sym('x'), sir.intNode(4)])),
          equals('x = 4'));
      expect(
          oracle.printMaple(
              sir.apply(sir.sym(sir.notEqual), [sir.sym('x'), sir.intNode(4)])),
          equals('x <> 4'));
      expect(
          oracle.printMaple(
              sir.apply(sir.sym(sir.lessEqual), [sir.sym('a'), sir.sym('b')])),
          equals('a <= b'));
    });

    test('user function call prints as typed', () {
      expect(
          oracle.printMaple(
              sir.apply(sir.sym('f'), [sir.sym('x'), sir.sym('y')])),
          equals('f(x, y)'));
    });

    test('list prints with square brackets', () {
      expect(
          oracle.printMaple(sir.apply(sir.sym(sir.list),
              [sir.intNode(1), sir.intNode(2), sir.intNode(3)])),
          equals('[1, 2, 3]'));
    });

    test('empty list prints as empty brackets', () {
      expect(oracle.printMaple(sir.apply(sir.sym(sir.list), [])), equals('[]'));
    });

    test('set prints with curly braces', () {
      expect(
          oracle.printMaple(sir.apply(sir.sym(oracle.setHead),
              [sir.intNode(1), sir.intNode(2), sir.intNode(3)])),
          equals('{1, 2, 3}'));
    });

    test('empty set prints as empty braces', () {
      expect(oracle.printMaple(sir.apply(sir.sym(oracle.setHead), [])),
          equals('{}'));
    });

    test('list and set print differently for the same elements', () {
      final list = sir.apply(sir.sym(sir.list), [sir.sym('a'), sir.sym('b')]);
      final set =
          sir.apply(sir.sym(oracle.setHead), [sir.sym('a'), sir.sym('b')]);
      expect(oracle.printMaple(list), equals('[a, b]'));
      expect(oracle.printMaple(set), equals('{a, b}'));
    });

    test('diff and int bridge back to lowercase surface names', () {
      expect(
          oracle.printMaple(
              sir.apply(sir.sym(sir.d), [sir.sym('f'), sir.sym('x')])),
          equals('diff(f, x)'));
      expect(
          oracle.printMaple(
              sir.apply(sir.sym(sir.integrate), [sir.sym('f'), sir.sym('x')])),
          equals('int(f, x)'));
    });

    test('unresolved two arg if prints if then end if', () {
      expect(
          oracle.printMaple(
              sir.apply(sir.sym(sir.if_), [sir.sym('a'), sir.intNode(1)])),
          equals('if a then 1 end if'));
    });

    test('unresolved three arg if prints if then else end if', () {
      expect(
          oracle.printMaple(sir.apply(sir.sym(sir.if_),
              [sir.sym('a'), sir.intNode(1), sir.intNode(2)])),
          equals('if a then 1 else 2 end if'));
    });

    test('nested if in the else slot folds back into elif', () {
      final e = sir.apply(sir.sym(sir.if_), [
        sir.sym('a'),
        sir.intNode(1),
        sir.apply(
            sir.sym(sir.if_), [sir.sym('b'), sir.intNode(2), sir.intNode(3)])
      ]);
      expect(oracle.printMaple(e),
          equals('if a then 1 elif b then 2 else 3 end if'));
    });

    test('nested if with no final else folds into elif with no trailing else',
        () {
      final e = sir.apply(sir.sym(sir.if_), [
        sir.sym('a'),
        sir.intNode(1),
        sir.apply(sir.sym(sir.if_), [sir.sym('b'), sir.intNode(2)])
      ]);
      expect(oracle.printMaple(e), equals('if a then 1 elif b then 2 end if'));
    });

    test('computed head renders generically', () {
      final e = sir.apply(
          sir.apply(sir.sym(sir.add), [sir.sym('x'), sir.intNode(1)]),
          [sir.sym('y')]);
      expect(oracle.printMaple(e), equals('(x + 1)(y)'));
    });
  });
}

int evalIntVia(String source) => run(compileSource(source, 't')).asInt()!;
