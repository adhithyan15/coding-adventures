/// Edge tests: uncovered arms, exact error texts, hand-built
/// trees for shapes the grammar never emits, and the emitted-IIR
/// validation invariant.
library;

import 'package:coding_adventures_axiom_iir_compiler/axiom_iir_compiler.dart';
import 'package:coding_adventures_axiom_vm/axiom_vm.dart';
import 'package:coding_adventures_dynval_runtime/dynval_runtime.dart';
import 'package:coding_adventures_lexer/lexer.dart';
import 'package:coding_adventures_parser/parser.dart';
import 'package:test/test.dart';

int evalInt(String source) => run(compileSource(source, 't')).asInt()!;

ASTNode node(String rule, List<Object> children) =>
    ASTNode(ruleName: rule, children: children);

Token tok(String type, String value, [int line = 1, int column = 1]) =>
    Token(type: type, value: value, line: line, column: column);

ASTNode num(String value) => node('atom', [tok('NUMBER', value)]);

void main() {
  group('compiler edges', () {
    test('concrete sub and mul evaluate', () {
      expect(evalInt('5 - 3'), equals(2));
      expect(evalInt('2 * 3'), equals(6));
    });

    test('sub overflow degrades the literal', () {
      // (-MAX - 1) is exactly i64::MIN (still a literal); one more
      // down overflows, so the division sees concrete-but-unknown.
      expect(
          () => compileSource('((-9223372036854775807 - 1 - 1)) / 2', 't'),
          throwsA(predicate(
              (e) => e is AxiomIirError && e.message.contains('non-literal'))));
    });

    test('mul overflow degrades the literal', () {
      expect(
          () => compileSource('((9223372036854775807 * 2)) / 2', 't'),
          throwsA(predicate(
              (e) => e is AxiomIirError && e.message.contains('non-literal'))));
    });

    test('overflow cascading through add degrades the literal', () {
      expect(
          () => compileSource('(((9223372036854775807 + 1) + 2)) / 2', 't'),
          throwsA(predicate(
              (e) => e is AxiomIirError && e.message.contains('non-literal'))));
    });

    test('negation of i64 min degrades the literal', () {
      expect(
          () => compileSource('(-(-9223372036854775807 - 1)) / 2', 't'),
          throwsA(predicate(
              (e) => e is AxiomIirError && e.message.contains('non-literal'))));
    });

    test('negation of an unknown literal compiles', () {
      // The inner add overflows, so the negation has nothing to
      // fold — but it still emits, and only the VM call fails.
      final module = compileSource('-(9223372036854775807 + 1)', 't');
      expect(module.functions.single.name, equals('main'));
      expect(() => run(module), throwsA(isA<VmError>()));
    });

    test('bignum literal rejected', () {
      try {
        compileSource('99999999999999999999', 't');
        fail('expected rejection');
      } on AxiomIirError catch (e) {
        expect(e.message.contains('bignum'), isTrue,
            reason: 'message was: ${e.message}');
      }
    });

    test('parse errors carry position one one', () {
      for (final source in ['@@@', '2 +']) {
        try {
          compileSource(source, 't');
          fail('expected rejection of $source');
        } on AxiomIirError catch (e) {
          expect(e.message.startsWith('parse error: '), isTrue,
              reason: 'message was: ${e.message}');
          expect(e.line, equals(1));
          expect(e.column, equals(1));
        }
      }
    });

    test('error text and equality', () {
      const e = AxiomIirError(message: 'msg', line: 3, column: 7);
      expect(e.toString(), equals('AxiomIirError at 3:7: msg'));
      expect(
          e, equals(const AxiomIirError(message: 'msg', line: 3, column: 7)));
      expect(
          e.hashCode,
          equals(const AxiomIirError(message: 'msg', line: 3, column: 7)
              .hashCode));
      expect(
          e,
          isNot(equals(
              const AxiomIirError(message: 'other', line: 3, column: 7))));
      expect(
          e,
          isNot(
              equals(const AxiomIirError(message: 'msg', line: 4, column: 7))));
      expect(
          e,
          isNot(
              equals(const AxiomIirError(message: 'msg', line: 3, column: 8))));
      expect(e, isNot(equals('AxiomIirError at 3:7: msg')));
    });

    test('every accepted emission validates', () {
      const sources = [
        '42',
        '2 + 3',
        '2 + 3 * 4',
        '1 + 2 + 3 + 4',
        '-5 + 3',
        '-(5 + 3)',
        '(2 + 3) * 4',
        '20 / 4',
        '-4 / 2',
        'x := 3',
        'x := 2 + 3',
        'x',
        'x + y',
        '2 * x',
        'x - y',
        'x / y',
        '-x',
        'x + y + z',
        '5 - 3',
        '2 * 3',
        '-(9223372036854775807 + 1)',
        'x := y',
      ];
      for (final source in sources) {
        final module = compileSource(source, 't');
        expect(module.validate(), isEmpty, reason: source);
        expect(module.entryPoint, equals('main'), reason: source);
        expect(module.functions.single.name, equals('main'), reason: source);
      }
    });

    test('register count tracks fresh registers', () {
      final module = compileSource('2 + 3', 't');
      // Two consts and one call_builtin; `ret` allocates nothing.
      expect(module.functions.single.registerCount, equals(3));
    });

    test('assignment with symbolic rhs returns the symbol', () {
      final v = run(compileSource('x := y', 't'));
      expect(nameOf(v.asSymbol()!), equals('y'));
    });

    test('non program root rejected', () {
      expect(
          () => compile(node('expr', []), 't'),
          throwsA(predicate((e) =>
              e is AxiomIirError &&
              e.message == 'expected `program` root, got `expr`')));
    });

    test('nested program rejected', () {
      final tree = node('program', [
        node('program', [tok('NUMBER', '1'), tok('NUMBER', '2')])
      ]);
      expect(
          () => compile(tree, 't'),
          throwsA(predicate((e) =>
              e is AxiomIirError &&
              e.message == 'nested program node is not an expression')));
    });

    test('standalone non expression rules rejected', () {
      final cases = <String, String>{
        'call_args': '`call_args` cannot be lowered as a standalone expression',
        'arglist': 'an arglist cannot be lowered as a scalar expression',
        'elem_list': 'an elem_list cannot be lowered as a scalar expression',
        'type_expr':
            'a bare type expression is not a value-producing expression',
        'zzz': 'no lowering for rule `zzz`',
      };
      cases.forEach((rule, message) {
        final tree = node('program', [
          node(rule, [tok('PLUS', '+'), tok('PLUS', '+')])
        ]);
        expect(
            () => compile(tree, 't'),
            throwsA(
                predicate((e) => e is AxiomIirError && e.message == message)),
            reason: rule);
      });
    });

    test('nesting deeper than the cap rejected', () {
      Object chain = num('1');
      for (var i = 0; i < 300; i++) {
        chain = node('additive', [chain, tok('PLUS', '+'), num('1')]);
      }
      final tree = node('program', [chain]);
      expect(
          () => compile(tree, 't'),
          throwsA(predicate(
              (e) => e is AxiomIirError && e.message.contains('too deep'))));
    });

    test('overlong chains rejected', () {
      final tree = node(
          'program', [node('additive', List.generate(300, (_) => num('1')))]);
      expect(
          () => compile(tree, 't'),
          throwsA(predicate(
              (e) => e is AxiomIirError && e.message.contains('too long'))));
    });

    test('malformed assignments rejected', () {
      final noName = node('program', [
        node('assignment', [num('1'), num('2')])
      ]);
      expect(
          () => compile(noName, 't'),
          throwsA(predicate((e) =>
              e is AxiomIirError &&
              e.message == 'malformed assignment: missing name')));
      final noRhs = node('program', [
        node('assignment', [tok('NAME', 'x'), tok('NAME', 'y')])
      ]);
      expect(
          () => compile(noRhs, 't'),
          throwsA(predicate((e) =>
              e is AxiomIirError &&
              e.message == 'malformed assignment: missing right-hand side')));
    });

    test('malformed binary chains rejected', () {
      final empty = node('program', [node('additive', [])]);
      expect(
          () => compile(empty, 't'),
          throwsA(predicate(
              (e) => e is AxiomIirError && e.message == 'empty binary chain')));
      final badOp = node('program', [
        node('additive', [num('1'), tok('NUMBER', '2'), num('3')])
      ]);
      expect(
          () => compile(badOp, 't'),
          throwsA(predicate((e) =>
              e is AxiomIirError &&
              e.message == 'expected a binary operator')));
      final nodeOp = node('program', [
        node('additive', [num('1'), num('2'), num('3')])
      ]);
      expect(
          () => compile(nodeOp, 't'),
          throwsA(predicate((e) =>
              e is AxiomIirError &&
              e.message == 'expected a binary operator')));
      final dangling = node('program', [
        node('additive', [num('1'), tok('PLUS', '+')])
      ]);
      expect(
          () => compile(dangling, 't'),
          throwsA(predicate((e) =>
              e is AxiomIirError &&
              e.message == 'binary operator with no right operand')));
    });

    test('token children lower in place', () {
      // A NUMBER token directly under the chain (no atom wrapper).
      final tree = node('program', [
        node('additive', [tok('NUMBER', '5'), tok('PLUS', '+'), num('3')])
      ]);
      expect(run(compile(tree, 't')).asInt(), equals(8));
    });

    test('malformed unary rejected', () {
      final tree = node('program', [
        node('unary', [tok('MINUS', '-'), num('1'), num('2')])
      ]);
      expect(
          () => compile(tree, 't'),
          throwsA(predicate((e) =>
              e is AxiomIirError && e.message == 'malformed unary node')));
    });

    test('baseless postfix rejected', () {
      final tree = node('program', [
        node('postfix', [tok('PLUS', '+'), tok('MINUS', '-')])
      ]);
      expect(
          () => compile(tree, 't'),
          throwsA(predicate((e) =>
              e is AxiomIirError && e.message == 'postfix has no base')));
    });

    test('postfix and atom pass their first node through', () {
      // Multi-child shapes (single-child ones never dispatch — the
      // unwrapper peels them first); extra tokens are ignored, like
      // the reference.
      final postfix = node('program', [
        node('postfix', [num('5'), tok('PLUS', '+')])
      ]);
      expect(run(compile(postfix, 't')).asInt(), equals(5));
      final atom = node('program', [
        node('atom', [num('6'), tok('PLUS', '+')])
      ]);
      expect(run(compile(atom, 't')).asInt(), equals(6));
    });

    test('empty group and atom rejected', () {
      final group = node('program', [node('group', [])]);
      expect(
          () => compile(group, 't'),
          throwsA(predicate(
              (e) => e is AxiomIirError && e.message == 'empty group `( )`')));
      final atom = node('program', [node('atom', [])]);
      expect(
          () => compile(atom, 't'),
          throwsA(predicate((e) =>
              e is AxiomIirError &&
              e.message == '`atom` has no expression child')));
    });

    test('unexpected tokens name type value and position', () {
      final tree = node('program', [tok('PLUS', '+', 3, 7)]);
      try {
        compile(tree, 't');
        fail('expected rejection');
      } on AxiomIirError catch (e) {
        expect(e.message, equals('unexpected token `PLUS` = "+"'));
        expect(e.line, equals(3));
        expect(e.column, equals(7));
      }
    });
  });
}
