/// Edge tests: hand-built trees for the validation arms,
/// malformed-form messages, capture-analysis corners, and DoS
/// boundaries.
library;

import 'package:coding_adventures_lexer/lexer.dart';
import 'package:coding_adventures_mccarthy_lisp_iir_compiler/mccarthy_lisp_iir_compiler.dart';
import 'package:coding_adventures_mccarthy_lisp_vm/mccarthy_lisp_vm.dart';
import 'package:coding_adventures_parser/parser.dart';
import 'package:test/test.dart';

ASTNode node(String rule, List<Object> children) =>
    ASTNode(ruleName: rule, children: children);

Token tok(String type, String value) =>
    Token(type: type, value: value, line: 1, column: 1);

ASTNode num(String value) => node('sexpr', [
      node('atom', [tok('INTEGER', value)])
    ]);

ASTNode sym(String value) => node('sexpr', [
      node('atom', [tok('SYMBOL', value)])
    ]);

ASTNode prog(List<ASTNode> forms) => node('program', forms);

CompileError fails(Object Function() f) {
  try {
    f();
  } on CompileError catch (e) {
    return e;
  }
  fail('expected CompileError');
}

int evalInt(String source) => run(compileSource(source, 't')).asInt()!;

void main() {
  group('edges', () {
    test('leading plus integer matches from str', () {
      // The lexer never emits `+12` (a leading `+` is a parse
      // error), so this pins the hand-built path: validation
      // accepts it exactly like `i64::from_str` does.
      final tree = prog([num('+12')]);
      final module = compileAst(tree, 't');
      expect(run(module).asInt(), equals(12));
    });

    test('non digit integer text does not fit', () {
      final tree = prog([num('12a')]);
      final e = fails(() => compileAst(tree, 't'));
      expect(
          e.message,
          equals(
              'parse: parse error at 1:1: integer literal "12a" does not fit in i64'));
    });

    test('non symbol headed application reports cannot apply', () {
      // ((5) 'A): the head is a list starting with an integer —
      // not a LAMBDA/LABEL form, not a symbol.
      final e = fails(() => compileSource("((5) 'A)", 't'));
      expect(e.message.contains('cannot apply'), isTrue,
          reason: 'message was: ${e.message}');
    });

    test('malformed lambda improper list', () {
      final e = fails(() => compileSource('((LAMBDA (X) X . Y) \'A)', 't'));
      expect(e.message, equals('malformed LAMBDA (improper list)'));
    });

    test('lambda wrong element count', () {
      final e = fails(() => compileSource("((LAMBDA (X)) 'A)", 't'));
      expect(
          e.message,
          equals(
              'a LAMBDA must be `(LAMBDA (params) body)` \u2014 3 elements, got 2'));
    });

    test('lambda non symbol param', () {
      final e = fails(() => compileSource('((LAMBDA (5) 5) 1)', 't'));
      expect(e.message,
          equals('a LAMBDA parameter must be a symbol, got a integer'));
    });

    test('malformed label improper list', () {
      final e = fails(() => compileSource("((LABEL F . X) 'A)", 't'));
      expect(e.message, equals('malformed LABEL (improper list)'));
    });

    test('nested same name label shadows then restores', () {
      expect(evalInt("((LABEL F (LAMBDA (X) ((LABEL F (LAMBDA (Y) Y)) 2))) 1)"),
          equals(2));
    });

    test('dotted body collects then rejects as improper', () {
      // Capture analysis walks the dotted spine first (covering
      // the iterative path); lowering then rejects the improper
      // application.
      final e = fails(() =>
          compileSource("((LAMBDA (Y) ((LAMBDA (X) (CONS X . Y)) 1)) 2)", 't'));
      expect(e.message.contains('improper list in call position'), isTrue,
          reason: 'message was: ${e.message}');
    });

    test('short lambda in capture analysis falls to generic scan', () {
      final e = fails(() => compileSource("((LAMBDA (X) (LAMBDA Y)) 1)", 't'));
      expect(e.message.contains('3 elements'), isTrue,
          reason: 'message was: ${e.message}');
    });

    test('short label in capture analysis falls to generic scan', () {
      final e = fails(() => compileSource("((LAMBDA (X) (LABEL F)) 1)", 't'));
      expect(e.message.contains('3 elements'), isTrue,
          reason: 'message was: ${e.message}');
    });

    test('nested lambda with improper params collects then rejects', () {
      final e = fails(
          () => compileSource("((LAMBDA (X) (LAMBDA (Y . Z) X)) 1)", 't'));
      expect(e.message.contains('proper list'), isTrue,
          reason: 'message was: ${e.message}');
    });

    test('nested lambda with non symbol param collects then rejects', () {
      final e =
          fails(() => compileSource("((LAMBDA (X) (LAMBDA (5) X)) 1)", 't'));
      expect(e.message.contains('must be a symbol'), isTrue,
          reason: 'message was: ${e.message}');
    });

    test('nested label with non symbol name collects then rejects', () {
      final e = fails(() =>
          compileSource("((LAMBDA (X) (LABEL 5 (LAMBDA (Y) Y))) 1)", 't'));
      expect(e.message.contains('LABEL name must be a symbol'), isTrue,
          reason: 'message was: ${e.message}');
    });

    test('transitive capture skips names bound by the inner label', () {
      // G's own param N shadows: F's captured N is already live as
      // G's parameter, so G captures nothing — params are exactly
      // [N].
      const src = '((LAMBDA (N) ((LABEL F (LAMBDA (X) '
          '(COND ((ATOM X) N) (\'T ((LABEL G (LAMBDA (N) (F N))) 1))))) '
          "'(B))) 2)";
      final m = compileSource(src, 't');
      final labels =
          m.functions.where((f) => f.name.startsWith('label_')).toList();
      expect(labels.length, equals(2));
      // Inner lifts complete first, so order is by completion, not
      // creation: pin the multiset instead — G (own [N], F's
      // captured N shadowed) and F (captured [N], own [X]).
      final paramSets = labels.map((f) => f.paramNames().join(',')).toSet();
      expect(paramSets, equals({'N', 'N,X'}));
    });

    test('program with a non sexpr child is rejected', () {
      final e = fails(() => compileAst(prog([node('atom', [])]), 't'));
      expect(e.message,
          equals('parse: parse error at 1:1: expected \'sexpr\', got "atom"'));
    });

    test('empty sexpr node is rejected', () {
      final e = fails(() => compileAst(prog([node('sexpr', [])]), 't'));
      expect(e.message, equals('parse: parse error at 1:1: empty sexpr node'));
    });

    test('unexpected sexpr child is rejected', () {
      final e = fails(() => compileAst(
          prog([
            node('sexpr', [node('frobnicate', [])])
          ]),
          't'));
      expect(
          e.message,
          equals(
              'parse: parse error at 1:1: unexpected sexpr child: "frobnicate"'));
    });

    test('empty atom node is rejected', () {
      final e = fails(() => compileAst(
          prog([
            node('sexpr', [node('atom', [])])
          ]),
          't'));
      expect(e.message, equals('parse: parse error at 1:1: empty atom node'));
    });

    test('unexpected atom token is rejected', () {
      final e = fails(() => compileAst(
          prog([
            node('sexpr', [
              node('atom', [tok('KEYWORD', 'if')])
            ])
          ]),
          't'));
      expect(
          e.message,
          equals('parse: parse error at 1:1: unexpected atom token: '
              'type="KEYWORD" value="if"'));
    });

    test('list with no body node reads as nil', () {
      final tree = prog([
        node('sexpr', [node('list', [])])
      ]);
      final module = compileAst(tree, 't');
      expect(run(module).isNil(), isTrue);
    });

    test('quoted with no datum is rejected', () {
      final e = fails(() => compileAst(
          prog([
            node('sexpr', [node('quoted', [])])
          ]),
          't'));
      expect(e.message,
          equals('parse: parse error at 1:1: expected an expression after \''));
    });

    test('spine skips junk and a lonely dot reads as nil', () {
      // A body of [junk-node, COMMA token, DOT token]: the junk
      // and comma are skipped, the dot has no tail — the shape is
      // Nil, and validation (which only looks at `sexpr` nodes)
      // passes it.
      final tree = prog([
        node('sexpr', [
          node('list', [
            node('list_body', [
              node('junk', []),
              tok('COMMA', ','),
              tok('DOT', '.'),
            ])
          ])
        ])
      ]);
      final module = compileAst(tree, 't');
      expect(run(module).isNil(), isTrue);
    });

    test('dot tail uses the last sexpr after the dot', () {
      final tree = prog([
        node('sexpr', [
          node('list', [
            node('list_body', [tok('DOT', '.'), num('1'), num('2')])
          ])
        ])
      ]);
      final module = compileAst(tree, 't');
      expect(run(module).asInt(), equals(2));
    });

    test('error value text and equality', () {
      const e = CompileError('msg');
      expect(e.toString(), equals('McCarthy compile error: msg'));
      expect(e, equals(const CompileError('msg')));
      expect(e.hashCode, equals(const CompileError('msg').hashCode));
      expect(e, isNot(equals(const CompileError('other'))));
      expect(e == 'msg', isFalse);
    });
  });
}
