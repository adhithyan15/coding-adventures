/// Edge tests: hand-built trees for every defensive arm, exact
/// rejection strings, guard boundaries, error positions, module
/// shape, and renderer corner pins.
library;

import 'package:coding_adventures_dynval_runtime/dynval_runtime.dart';
import 'package:coding_adventures_dynval_runtime/src/builtins.dart' as builtins;
import 'package:coding_adventures_lexer/lexer.dart';
import 'package:coding_adventures_macsyma_iir_compiler/macsyma_iir_compiler.dart';
import 'package:coding_adventures_macsyma_vm/macsyma_vm.dart';
import 'package:coding_adventures_parser/parser.dart';
import 'package:coding_adventures_symbolic_ir/symbolic_ir.dart' as sir;
import 'package:test/test.dart';

import 'oracle_test.dart' as oracle;

ASTNode node(String rule, List<Object> children, {int? line, int? col}) =>
    ASTNode(
        ruleName: rule, children: children, startLine: line, startColumn: col);

Token tok(String type, String value, {int line = 7, int column = 9}) =>
    Token(type: type, value: value, line: line, column: column);

ASTNode prog(List<ASTNode> stmts) => node('program', stmts);

ASTNode stmt(Object expr) => node('statement', [expr]);

ASTNode num(String value) => node('atom', [tok('NUMBER', value)]);

ASTNode name(String value) => node('atom', [tok('NAME', value)]);

MacsymaIirError fails(void Function() f) {
  try {
    f();
  } on MacsymaIirError catch (e) {
    return e;
  }
  fail('expected MacsymaIirError');
}

const unsupportedSuffix = 'are not supported in this v0 slice \u2014 '
    'see macsyma-iir-vm.md \u00a74';

void main() {
  group('lower file', () {
    test('non-program root reports its rule and position', () {
      final e =
          fails(() => compile(node('expression', [], line: 4, col: 5), 't'));
      expect(e.message, equals('expected `program` root, got `expression`'));
      expect(e.line, equals(4));
      expect(e.column, equals(5));
    });

    test('missing positions default to one one', () {
      final e = fails(() => compile(node('expression', []), 't'));
      expect(e.line, equals(1));
      expect(e.column, equals(1));
    });

    test('empty program evaluates to nil', () {
      final module = compile(prog([]), 't');
      expect(module.functions.map((f) => f.name), equals(['main']));
      expect(module.entryPoint, equals('main'));
      expect(run(module).isNil(), isTrue);
    });

    test('program with only non-statement children evaluates to nil', () {
      final module = compile(
          prog([
            node('expression', [tok('NUMBER', '1')])
          ]),
          't');
      expect(run(module).isNil(), isTrue);
    });

    test('non-statement children are skipped, not lowered', () {
      // A direct `frobnicate` child never reaches the dispatcher:
      // only `statement` children lower.
      final module = compile(
          prog([node('frobnicate', []), stmt(tok('NUMBER', '3'))]), 't');
      expect(run(module).asInt(), equals(3));
    });

    test('last statement wins', () {
      final module = compile(
          prog([stmt(tok('NUMBER', '1')), stmt(tok('NUMBER', '2'))]), 't');
      expect(run(module).asInt(), equals(2));
    });
  });

  group('dispatch', () {
    test('nested program node is rejected', () {
      final e = fails(() => compile(prog([stmt(node('program', []))]), 't'));
      expect(e.message, equals('nested program node is not an expression'));
    });

    test('statement with no expression child', () {
      final e = fails(() => compile(prog([node('statement', [])]), 't'));
      expect(e.message, equals('`statement` has no expression child'));
    });

    test('unknown rule reports its name', () {
      final e = fails(() => compile(prog([stmt(node('frobnicate', []))]), 't'));
      expect(e.message, equals('no lowering for rule `frobnicate`'));
    });

    test('arglist is not a scalar expression', () {
      final e = fails(() => compile(prog([stmt(node('arglist', []))]), 't'));
      expect(e.message,
          equals('an arglist cannot be lowered as a scalar expression'));
    });

    test('logical operators rejected with exact message', () {
      for (final rule in ['logical_or', 'logical_and', 'logical_not']) {
        final e = fails(() => compile(prog([stmt(node(rule, []))]), 't'));
        expect(
            e.message,
            equals("'and'/'or'/'not' logical expressions "
                '$unsupportedSuffix'),
            reason: rule);
      }
    });

    test('comparison rejected with exact message', () {
      final e = fails(() => compile(prog([stmt(node('comparison', []))]), 't'));
      expect(e.message,
          equals('comparisons (=, #, <, >, <=, >=) $unsupportedSuffix'));
    });

    test('power rejected with exact message', () {
      final e = fails(() => compile(prog([stmt(node('power', []))]), 't'));
      expect(e.message, equals('exponentiation (^ / **) $unsupportedSuffix'));
    });

    test('list rejected with exact message', () {
      final e = fails(() => compile(prog([stmt(node('list', []))]), 't'));
      expect(e.message, equals('list literals ([...]) $unsupportedSuffix'));
    });

    test('if rejected with exact message', () {
      final e = fails(() => compile(prog([stmt(node('if_expr', []))]), 't'));
      expect(e.message, equals('if/elseif/else $unsupportedSuffix'));
    });

    test('while rejected with exact message', () {
      final e = fails(() => compile(prog([stmt(node('while_expr', []))]), 't'));
      expect(e.message, equals('while $unsupportedSuffix'));
    });

    test('for loops rejected with exact message', () {
      for (final rule in ['for_expr', 'for_each_expr', 'for_range_expr']) {
        final e = fails(() => compile(prog([stmt(node(rule, []))]), 't'));
        expect(e.message, equals('for loops $unsupportedSuffix'), reason: rule);
      }
    });

    test('block rejected with exact message', () {
      final e = fails(() => compile(prog([stmt(node('block_expr', []))]), 't'));
      expect(e.message, equals('block(...) $unsupportedSuffix'));
    });

    test('return rejected with exact message', () {
      final e =
          fails(() => compile(prog([stmt(node('return_expr', []))]), 't'));
      expect(e.message, equals('return(...) $unsupportedSuffix'));
    });
  });

  group('depth and chain guards', () {
    test('nesting past 256 multi-child levels is rejected', () {
      Object inner = tok('NUMBER', '1');
      for (var i = 0; i < 300; i++) {
        inner = node('additive', [inner, tok('PLUS', '+'), tok('NUMBER', '1')]);
      }
      final e = fails(() => compile(prog([stmt(inner)]), 't'));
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
      final e = fails(() => compile(prog([stmt(node('additive', kids))]), 't'));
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
      final module = compile(prog([stmt(node('additive', kids))]), 't');
      expect(run(module).asInt(), equals(256));
    });
  });

  group('assign', () {
    test('assign without an operator passes through', () {
      final module = compile(
          prog([
            stmt(node('assign', [num('5')]))
          ]),
          't');
      expect(run(module).asInt(), equals(5));
    });

    test('operator-less assign with no child reports its rule', () {
      final e = fails(() => compile(prog([stmt(node('assign', []))]), 't'));
      expect(e.message, equals('`assign` has no expression child'));
    });

    test('operator first is malformed', () {
      final e = fails(() => compile(
          prog([
            stmt(node('assign', [tok('COLON', ':'), tok('NUMBER', '1')]))
          ]),
          't'));
      expect(e.message, equals('malformed assign node'));
    });

    test('operator last is malformed', () {
      final e = fails(() => compile(
          prog([
            stmt(node('assign', [tok('NAME', 'x'), tok('COLON', ':')]))
          ]),
          't'));
      expect(e.message, equals('malformed assign node'));
    });

    test('function definition rejected with exact message', () {
      final e = fails(() => compile(
          prog([
            stmt(node('assign',
                [tok('NAME', 'f'), tok('COLONEQ', ':='), tok('NUMBER', '1')]))
          ]),
          't'));
      expect(e.message, equals('function definition (:=) $unsupportedSuffix'));
    });

    test('non-name target rejected with exact message', () {
      final e = fails(() => compile(
          prog([
            stmt(node('assign',
                [tok('NUMBER', '5'), tok('COLON', ':'), tok('NUMBER', '1')]))
          ]),
          't'));
      expect(
          e.message,
          equals('assignment target must be a plain variable name '
              '(e.g. `x: 3`)'));
    });

    test('structured target is not a plain name', () {
      final e = fails(() => compile(
          prog([
            stmt(node('assign', [
              node('additive',
                  [tok('NUMBER', '1'), tok('PLUS', '+'), tok('NUMBER', '2')]),
              tok('COLON', ':'),
              tok('NUMBER', '1')
            ]))
          ]),
          't'));
      expect(e.message.contains('plain variable name'), isTrue);
    });

    test('wrapped name target binds', () {
      final module = compile(
          prog([
            stmt(node(
                'assign', [name('x'), tok('COLON', ':'), tok('NUMBER', '7')])),
            stmt(tok('NAME', 'x'))
          ]),
          't');
      expect(run(module).asInt(), equals(7));
    });

    test('token right-hand side lowers directly', () {
      final module = compile(
          prog([
            stmt(node('assign',
                [tok('NAME', 'x'), tok('COLON', ':'), tok('NUMBER', '7')])),
            stmt(tok('NAME', 'x'))
          ]),
          't');
      expect(run(module).asInt(), equals(7));
    });
  });

  group('unary, postfix, group, chains', () {
    test('unary with three children is malformed', () {
      final e = fails(() => compile(
          prog([
            stmt(node('unary',
                [tok('MINUS', '-'), tok('NUMBER', '1'), tok('NUMBER', '2')]))
          ]),
          't'));
      expect(e.message, equals('malformed unary node'));
    });

    test('unary with a non-token operator is malformed', () {
      final e = fails(() => compile(
          prog([
            stmt(node('unary', [num('1'), tok('NUMBER', '2')]))
          ]),
          't'));
      expect(e.message, equals('unary op must be a token'));
    });

    test('unary plus passes through', () {
      final module = compile(
          prog([
            stmt(node('unary', [tok('PLUS', '+'), tok('NUMBER', '5')]))
          ]),
          't');
      expect(run(module).asInt(), equals(5));
    });

    test('any non-minus token passes through', () {
      final module = compile(
          prog([
            stmt(node('unary', [tok('STAR', '*'), tok('NUMBER', '5')]))
          ]),
          't');
      expect(run(module).asInt(), equals(5));
    });

    test('unary minus of a symbol builds a Neg Apply', () {
      final module = compileSource('-x\$', 't');
      final head = builtins.car([run(module)]);
      expect(nameOf(head.asSymbol()!), equals('Neg'));
    });

    test('negating i64 min loses literalness', () {
      // `-MIN` is unrepresentable, so the negation stays concrete
      // but non-literal — and a division by it is unverifiable.
      final e =
          fails(() => compileSource('1 / -(-9223372036854775807 - 1)\$', 't'));
      expect(e.message.contains('non-literal'), isTrue,
          reason: 'message was: ${e.message}');
    });

    test('negating a bound variable keeps its value', () {
      expect(evalIntVia('x: 5\$ -x\$'), equals(-5));
    });

    test('postfix with no base is malformed', () {
      final e = fails(() => compile(prog([stmt(node('postfix', []))]), 't'));
      expect(e.message, equals('postfix has no base'));
    });

    test('postfix without a call lowers its base', () {
      // No LPAREN anywhere, so the first child lowers directly
      // (real parses never emit this shape: single-child
      // postfixes unwrap before dispatch, and longer ones always
      // carry a call suffix).
      final module = compile(
          prog([
            stmt(node('postfix', [tok('NUMBER', '1'), tok('NUMBER', '2')]))
          ]),
          't');
      expect(run(module).asInt(), equals(1));
    });

    test('group with no node child is empty', () {
      final e = fails(() => compile(prog([stmt(node('group', []))]), 't'));
      expect(e.message, equals('empty group `( )`'));
    });

    test('binary chain with no children is empty', () {
      final e = fails(() => compile(prog([stmt(node('additive', []))]), 't'));
      expect(e.message, equals('empty binary chain'));
    });

    test('non-operator in operator position', () {
      for (final op in <Object>[
        tok('COLON', ':'),
        num('9'),
      ]) {
        final e = fails(() => compile(
            prog([
              stmt(node(
                  'additive', [tok('NUMBER', '1'), op, tok('NUMBER', '2')]))
            ]),
            't'));
        expect(e.message, equals('expected a binary operator'));
      }
    });

    test('trailing operator has no right operand', () {
      final e = fails(() => compile(
          prog([
            stmt(node('additive', [tok('NUMBER', '1'), tok('PLUS', '+')]))
          ]),
          't'));
      expect(e.message, equals('binary operator with no right operand'));
    });
  });

  group('tokens and numbers', () {
    test('unexpected token reports type, value, and position', () {
      final e = fails(() => compile(
          prog([
            stmt(node('atom', [tok('COLON', ':', line: 7, column: 9)]))
          ]),
          't'));
      expect(e.message, equals('unexpected token `COLON` = ":"'));
      expect(e.line, equals(7));
      expect(e.column, equals(9));
    });

    test('non-boolean keyword falls through to unexpected token', () {
      final e = fails(() => compile(
          prog([
            stmt(node('atom', [tok('KEYWORD', 'foo')]))
          ]),
          't'));
      expect(e.message, equals('unexpected token `KEYWORD` = "foo"'));
    });

    test('boolean keywords rejected with exact message', () {
      for (final source in ['true\$', 'false\$']) {
        final e = fails(() => compileSource(source, 't'));
        expect(e.message, equals('boolean literals $unsupportedSuffix'),
            reason: source);
        expect(e.line, equals(1));
        expect(e.column, equals(1));
      }
    });

    test('exponent floats rejected with exact message', () {
      for (final lexeme in ['1e3', '1E3']) {
        final e = fails(() => compile(
            prog([
              stmt(node('atom', [tok('NUMBER', lexeme)]))
            ]),
            't'));
        expect(
            e.message,
            equals('floating-point literals '
                '(Rational/Float are not representable in v0) '
                '$unsupportedSuffix'),
            reason: lexeme);
      }
    });

    test('too-large integer rejected with exact message', () {
      final e = fails(() => compile(
          prog([
            stmt(node('atom', [tok('NUMBER', '9999999999999999999999')]))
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
            stmt(node('atom', [tok('NUMBER', '+12')]))
          ]),
          't');
      expect(run(module).asInt(), equals(12));
    });
  });

  group('division exactness messages', () {
    test('non-exact division message is exact', () {
      final e = fails(() => compileSource('7 / 2\$', 't'));
      expect(
          e.message,
          equals('this division does not divide evenly; the exact result '
              'would be a Rational, which is not representable in v0 '
              '(see macsyma-iir-vm.md \u00a73/\u00a76)'));
    });

    test('non-literal division message is exact', () {
      final e = fails(() => compileSource('x: 6\$ x / 2\$', 't'));
      expect(
          e.message,
          equals('division of a non-literal value cannot be verified exact '
              'at compile time in v0 (only literal / literal is supported); '
              'see macsyma-iir-vm.md \u00a73'));
    });

    test('min over neg one message is exact', () {
      final e =
          fails(() => compileSource('(-9223372036854775807 - 1) / -1\$', 't'));
      expect(
          e.message,
          equals('this division cannot be evaluated in v0 '
              '(i64::MIN / -1 is not representable)'));
    });

    test('division by zero message is exact', () {
      final e = fails(() => compileSource('1 / 0\$', 't'));
      expect(e.message, equals('division by zero'));
    });

    test('overflowed literal is no longer verifiable', () {
      final e =
          fails(() => compileSource('(9223372036854775807 + 1) / 2\$', 't'));
      expect(e.message.contains('non-literal'), isTrue,
          reason: 'message was: ${e.message}');
    });

    test('overflowing add, sub, and mul still compile', () {
      // Overflow only clears the tracked literal (used solely by the
      // `/` exactness check); the arithmetic itself still emits.
      for (final source in [
        '9223372036854775807 + 1\$',
        '(-9223372036854775807 - 1) - 1\$',
        '9223372036854775807 * 2\$',
      ]) {
        compileSource(source, 't');
      }
    });
  });

  group('positions and module shape', () {
    test('parse error maps message and position', () {
      final e = fails(() => compileSource('\$', 't'));
      expect(e.message, equals('parse error: Unexpected token: "\$"'));
      expect(e.line, equals(1));
      expect(e.column, equals(1));
    });

    test('lexer error maps to a clean parse error', () {
      // The reference panics here (a crash, not a contract); the
      // lane reports a positioned error instead.
      final e = fails(() => compileSource('`\$', 't'));
      expect(e.message, equals('parse error: Unexpected sequence.'));
      expect(e.line, equals(1));
      expect(e.column, equals(1));
    });

    test('later statements carry their own lines', () {
      final e = fails(() => compileSource('x: 1\$\n1.5\$\n', 't'));
      expect(e.line, equals(2));
      expect(e.column, equals(1));
    });

    test('module shape and register count', () {
      final module = compileSource('42\$', 't');
      expect(module.name, equals('t'));
      expect(module.language, equals('macsyma'));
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
        '42\$\n',
        '2 + 3\$\n',
        '2 + 3 * 4\$\n',
        '1 + 2 + 3 + 4\$\n',
        '-5 + 3\$\n',
        '-(5 + 3)\$\n',
        '+5\$\n',
        '(2 + 3) * 4\$\n',
        '20 / 4\$\n',
        '-4 / 2\$\n',
        'x: 3\$\nx + 1\$\n',
        'x: 3\$\nx: x + 1\$\nx\$\n',
        'a: 2\$\nb: 3\$\na * b\$\n',
        'x\$\n',
        'x + y\$\n',
        '2 * x\$\n',
        'x - y\$\n',
        'x / y\$\n',
        '-x\$\n',
        'x + y + z\$\n',
        'x: 2\$\nx + y\$\n',
      ]) {
        final module = compileSource(source, 't');
        expect(module.validate(), isEmpty, reason: source);
      }
    });
  });

  group('error value', () {
    test('text, equality, and hash', () {
      const e = MacsymaIirError(message: 'msg', line: 3, column: 7);
      expect(e.toString(), equals('MacsymaIirError at 3:7: msg'));
      expect(
          e, equals(const MacsymaIirError(message: 'msg', line: 3, column: 7)));
      expect(
          e.hashCode,
          equals(const MacsymaIirError(message: 'msg', line: 3, column: 7)
              .hashCode));
      expect(e == 'msg', isFalse);
      expect(
          e,
          isNot(equals(
              const MacsymaIirError(message: 'other', line: 3, column: 7))));
      expect(
          e,
          isNot(equals(
              const MacsymaIirError(message: 'msg', line: 4, column: 7))));
      expect(
          e,
          isNot(equals(
              const MacsymaIirError(message: 'msg', line: 3, column: 8))));
    });
  });

  group('renderer pins', () {
    test('add of a negation sugars to subtraction', () {
      expect(
          oracle.prettyMacsyma(sir.apply(sir.sym(sir.add), [
            sir.sym('x'),
            sir.apply(sir.sym(sir.neg), [sir.sym('y')])
          ])),
          equals('x - y'));
    });

    test('product with neg one sugars to negation', () {
      expect(
          oracle.prettyMacsyma(
              sir.apply(sir.sym(sir.mul), [sir.intNode(-1), sir.sym('x')])),
          equals('-x'));
      expect(
          oracle.prettyMacsyma(sir.apply(
              sir.sym(sir.mul), [sir.intNode(-1), sir.sym('x'), sir.sym('y')])),
          equals('-x*y'));
    });

    test('product with an inverse sugars to division', () {
      expect(
          oracle.prettyMacsyma(sir.apply(sir.sym(sir.mul), [
            sir.sym('a'),
            sir.apply(sir.sym(sir.inv), [sir.sym('b')])
          ])),
          equals('a/b'));
    });

    test('product with a negation wraps the product', () {
      expect(
          oracle.prettyMacsyma(sir.apply(sir.sym(sir.mul), [
            sir.sym('a'),
            sir.apply(sir.sym(sir.neg), [sir.sym('b')])
          ])),
          equals('-(a*b)'));
    });

    test('negative leading addend flips to subtraction', () {
      expect(
          oracle.prettyMacsyma(
              sir.apply(sir.sym(sir.add), [sir.intNode(-5), sir.sym('y')])),
          equals('y - 5'));
    });

    test('subtraction parenthesizes on the right only', () {
      sir.IRNode sub(sir.IRNode a, sir.IRNode b) =>
          sir.apply(sir.sym(sir.sub), [a, b]);
      expect(
          oracle.prettyMacsyma(
              sub(sir.sym('x'), sub(sir.sym('y'), sir.sym('z')))),
          equals('x - (y - z)'));
      expect(
          oracle.prettyMacsyma(
              sub(sub(sir.sym('x'), sir.sym('y')), sir.sym('z'))),
          equals('x - y - z'));
    });

    test('power is right associative', () {
      sir.IRNode pow(sir.IRNode a, sir.IRNode b) =>
          sir.apply(sir.sym(sir.pow), [a, b]);
      expect(
          oracle.prettyMacsyma(
              pow(pow(sir.sym('a'), sir.sym('b')), sir.sym('c'))),
          equals('(a^b)^c'));
      expect(
          oracle.prettyMacsyma(
              pow(sir.sym('a'), pow(sir.sym('b'), sir.sym('c')))),
          equals('a^b^c'));
    });

    test('negative exponent is parenthesized', () {
      expect(
          oracle.prettyMacsyma(
              sir.apply(sir.sym(sir.pow), [sir.intNode(2), sir.intNode(-3)])),
          equals('2^(-3)'));
    });

    test('calls, lists, and leaves', () {
      expect(
          oracle.prettyMacsyma(
              sir.apply(sir.sym('foo'), [sir.intNode(1), sir.intNode(2)])),
          equals('foo(1, 2)'));
      expect(
          oracle.prettyMacsyma(
              sir.apply(sir.sym(sir.list), [sir.intNode(1), sir.intNode(2)])),
          equals('[1, 2]'));
      expect(oracle.prettyMacsyma(sir.sym('ImaginaryUnit')), equals('%i'));
      expect(oracle.prettyMacsyma(sir.RationalNode(1, 2)), equals('1/2'));
      expect(oracle.prettyMacsyma(sir.FloatNode(1.5)), equals('1.5'));
      expect(oracle.prettyMacsyma(sir.apply(sir.sym('Not'), [sir.sym('x')])),
          equals('not x'));
    });
  });
}

int evalIntVia(String source) => run(compileSource(source, 't')).asInt()!;
