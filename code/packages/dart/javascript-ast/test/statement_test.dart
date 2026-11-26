/// Mirror of the reference crate's `statement.rs` test module.
library;

import 'dart:convert';

import 'package:coding_adventures_javascript_ast/javascript_ast.dart';
import 'package:test/test.dart';

Statement roundtrip(Statement s) =>
    Statement.fromJson(jsonDecode(jsonEncode(s.toJson())));

String typeTag(Statement s) =>
    (jsonDecode(jsonEncode(s.toJson())) as Map<String, Object?>)['type']
        as String;

Expression lit(double n) => NumericLiteral(
    value: n, raw: n == n.truncateToDouble() ? '${n.toInt()}' : '$n');

Statement empty() => Statement.emptyStatement(const EmptyStatement());

void main() {
  test('expression_statement_roundtrips', () {
    final s = Statement.expressionStatement(
        ExpressionStatement(cv: 'es.1', expression: lit(1)));
    expect(roundtrip(s), s);
    expect(typeTag(s), 'ExpressionStatement');
  });

  test('block_statement_traced_and_untraced', () {
    final traced = Statement.blockStatement(BlockStatement(
      cv: 'b.1',
      body: [Statement.emptyStatement(const EmptyStatement(cv: 'e.1'))],
    ));
    final untraced = Statement.blockStatement(BlockStatement(body: [empty()]));
    expect(roundtrip(traced), traced);
    expect(roundtrip(untraced), untraced);
    expect(typeTag(traced), 'BlockStatement');
  });

  test('if_statement_with_alternate', () {
    final s = Statement.ifStatement(IfStatement(
      cv: 'if.1',
      test: BinaryExpression(
        operator: BinaryOperator.lt,
        left: lit(1),
        right: lit(2),
      ),
      consequent: empty(),
      alternate: empty(),
    ));
    expect(roundtrip(s), s);
    expect(typeTag(s), 'IfStatement');
  });

  test('if_statement_no_alternate_omits_field', () {
    final s = Statement.ifStatement(IfStatement(
      test: lit(0),
      consequent: empty(),
    ));
    final json = jsonEncode(s.toJson());
    expect(json.contains('"alternate"'), isFalse);
    expect(roundtrip(s), s);
  });

  test('while_statement_roundtrips', () {
    final s =
        Statement.whileStatement(WhileStatement(test: lit(1), body: empty()));
    expect(roundtrip(s), s);
    expect(typeTag(s), 'WhileStatement');
  });

  test('with_statement_roundtrips', () {
    // with (o) ; — ESTree `WithStatement` (`object` + `body`).
    final s = Statement.withStatement(WithStatement(
      object: const Identifier(name: 'o'),
      body: empty(),
    ));
    expect(roundtrip(s), s);
    expect(typeTag(s), 'WithStatement');
  });

  test('do_while_statement_roundtrips', () {
    // do {} while (1) — body before test.
    final s = Statement.doWhileStatement(
        DoWhileStatement(cv: 'dw.1', body: empty(), test: lit(1)));
    expect(roundtrip(s), s);
    expect(typeTag(s), 'DoWhileStatement');
  });

  test('for_statement_with_declaration_init', () {
    // for (let i = 0; i < 10; i = i + 1) {}
    final s = Statement.forStatement(ForStatement(
      init: ForInitDeclaration(VariableDeclaration(
        kind: VarKind.let,
        declarations: [
          VariableDeclarator(
            id: const IdentifierBinding(Identifier(name: 'i')),
            init: lit(0),
          )
        ],
      )),
      test: BinaryExpression(
        operator: BinaryOperator.lt,
        left: const Identifier(name: 'i'),
        right: lit(10),
      ),
      body: empty(),
    ));
    expect(roundtrip(s), s);
    expect(typeTag(s), 'ForStatement');
  });

  test('for_in_statement_with_declaration_left_roundtrips', () {
    // for (var k in obj) {}
    final s = Statement.forInStatement(ForInStatement(
      cv: 'forin.1',
      left: ForInitDeclaration(VariableDeclaration(
        kind: VarKind.var_,
        declarations: [
          const VariableDeclarator(id: IdentifierBinding(Identifier(name: 'k')))
        ],
      )),
      right: const Identifier(name: 'obj'),
      body: empty(),
    ));
    expect(roundtrip(s), s);
    expect(typeTag(s), 'ForInStatement');
  });

  test('for_in_statement_with_expression_left_roundtrips', () {
    // for (k in obj) {}.
    final s = Statement.forInStatement(ForInStatement(
      left: const ForInitExpression(Identifier(name: 'k')),
      right: const Identifier(name: 'obj'),
      body: empty(),
    ));
    expect(roundtrip(s), s);
    expect(typeTag(s), 'ForInStatement');
  });

  test('for_of_statement_with_declaration_left_roundtrips', () {
    // for (const v of it) {}
    final s = Statement.forOfStatement(ForOfStatement(
      cv: 'forof.1',
      left: ForInitDeclaration(VariableDeclaration(
        kind: VarKind.const_,
        declarations: [
          const VariableDeclarator(id: IdentifierBinding(Identifier(name: 'v')))
        ],
      )),
      right: const Identifier(name: 'it'),
      body: empty(),
    ));
    expect(roundtrip(s), s);
    expect(typeTag(s), 'ForOfStatement');
  });

  test('for_of_statement_with_expression_left_roundtrips', () {
    // for (v of it) {}.
    final s = Statement.forOfStatement(ForOfStatement(
      left: const ForInitExpression(Identifier(name: 'v')),
      right: const Identifier(name: 'it'),
      body: empty(),
    ));
    expect(roundtrip(s), s);
    expect(typeTag(s), 'ForOfStatement');
  });

  test('for_statement_all_clauses_empty', () {
    // for (;;) {}
    final s = Statement.forStatement(ForStatement(body: empty()));
    final json = jsonEncode(s.toJson());
    // Empty init/test/update are omitted from the JSON entirely.
    expect(json.contains('"init"'), isFalse);
    expect(json.contains('"test"'), isFalse);
    expect(json.contains('"update"'), isFalse);
    expect(roundtrip(s), s);
  });

  test('return_statement_with_argument', () {
    final s = Statement.returnStatement(
        ReturnStatement(cv: 'r.1', argument: lit(42)));
    expect(roundtrip(s), s);
    expect(typeTag(s), 'ReturnStatement');
  });

  test('return_statement_no_argument', () {
    final s = Statement.returnStatement(const ReturnStatement());
    final json = jsonEncode(s.toJson());
    expect(json.contains('"argument"'), isFalse);
    expect(roundtrip(s), s);
  });

  test('break_statement_labeled_vs_bare', () {
    const bare = BreakStatement();
    const labeled = BreakStatement(label: Identifier(name: 'outer'));
    final sBare = Statement.breakStatement(bare);
    final sLabeled = Statement.breakStatement(labeled);
    expect(sBare == sLabeled, isFalse);
    expect(roundtrip(sBare), sBare);
    expect(roundtrip(sLabeled), sLabeled);
    expect(typeTag(sBare), 'BreakStatement');
  });

  test('continue_statement_labeled_vs_bare', () {
    const bare = ContinueStatement();
    const labeled = ContinueStatement(label: Identifier(name: 'inner'));
    final sBare = Statement.continueStatement(bare);
    final sLabeled = Statement.continueStatement(labeled);
    expect(roundtrip(sBare), sBare);
    expect(roundtrip(sLabeled), sLabeled);
    expect(typeTag(sBare), 'ContinueStatement');
  });

  test('labeled_statement_roundtrips', () {
    // a: break a;
    final s = Statement.labeledStatement(LabeledStatement(
      cv: 'lbl.1',
      label: const Identifier(name: 'a'),
      body: Statement.breakStatement(
          const BreakStatement(label: Identifier(name: 'a'))),
    ));
    expect(roundtrip(s), s);
    expect(typeTag(s), 'LabeledStatement');
  });

  test('labeled_statement_with_block_body', () {
    // outer: { ; }
    final s = Statement.labeledStatement(LabeledStatement(
      label: const Identifier(name: 'outer'),
      body: Statement.blockStatement(BlockStatement(body: [empty()])),
    ));
    expect(roundtrip(s), s);
    expect(typeTag(s), 'LabeledStatement');
  });

  test('throw_statement_with_numeric_literal', () {
    // throw 1;
    final s =
        Statement.throwStatement(ThrowStatement(cv: 'th.1', argument: lit(1)));
    expect(roundtrip(s), s);
    expect(typeTag(s), 'ThrowStatement');
  });

  test('throw_statement_with_identifier_no_cv', () {
    // throw e; (untraced)
    final s = Statement.throwStatement(
        const ThrowStatement(argument: Identifier(name: 'e')));
    final json = jsonEncode(s.toJson());
    expect(json.contains('"cv"'), isFalse);
    expect(roundtrip(s), s);
  });

  test('empty_statement_roundtrips', () {
    final s = Statement.emptyStatement(const EmptyStatement(cv: 'empty.1'));
    expect(roundtrip(s), s);
    expect(typeTag(s), 'EmptyStatement');
  });

  test('debugger_statement_roundtrips', () {
    final s = Statement.debuggerStatement(const DebuggerStatement(cv: 'dbg.1'));
    expect(roundtrip(s), s);
    expect(typeTag(s), 'DebuggerStatement');
  });

  test('switch_statement_empty_cases_roundtrips', () {
    final s = Statement.switchStatement(
        SwitchStatement(cv: 'sw.1', discriminant: lit(1)));
    expect(roundtrip(s), s);
    expect(typeTag(s), 'SwitchStatement');
  });

  test('switch_statement_with_case_and_default_roundtrips', () {
    // switch (1) { case 2: ; default: ; }
    final s = Statement.switchStatement(SwitchStatement(
      cv: 'sw.2',
      discriminant: lit(1),
      cases: [
        SwitchCase(cv: 'sc.case.1', test: lit(2), consequent: [empty()]),
        SwitchCase(cv: 'sc.default', consequent: [empty()]),
      ],
    ));
    expect(roundtrip(s), s);
    expect(typeTag(s), 'SwitchStatement');
    // Inner case tags are "SwitchCase" per the ESTree wire format.
    final decoded = jsonDecode(jsonEncode(s.toJson())) as Map<String, Object?>;
    final cases = decoded['cases'] as List;
    expect((cases[0] as Map)['type'], 'SwitchCase');
    expect((cases[1] as Map)['type'], 'SwitchCase');
    // The default case has `test: null`.
    expect((cases[1] as Map)['test'], isNull);
  });

  test('switch_statement_untraced_omits_cv', () {
    final s = Statement.switchStatement(SwitchStatement(discriminant: lit(0)));
    final json = jsonEncode(s.toJson());
    expect(json.contains('"cv"'), isFalse);
    expect(roundtrip(s), s);
  });

  test('try_statement_full_roundtrips', () {
    final s = Statement.tryStatement(_fullTry());
    expect(typeTag(s), 'TryStatement');
    expect(roundtrip(s), s);
  });

  test('try_statement_optional_catch_binding_roundtrips', () {
    // `catch { … }` — handler present, param None.
    final s = Statement.tryStatement(TryStatement(
      block: const BlockStatement(),
      handler: CatchClause(body: const BlockStatement()),
    ));
    final json = jsonEncode(s.toJson());
    // An absent param must not serialize a `param` key.
    expect(json.contains('"param"'), isFalse);
    expect(roundtrip(s), s);
  });

  test('try_finally_without_catch_roundtrips', () {
    // `try { } finally { }` — handler omitted entirely.
    final s = Statement.tryStatement(TryStatement(
      block: const BlockStatement(),
      finalizer: const BlockStatement(),
    ));
    final json = jsonEncode(s.toJson());
    expect(json.contains('"handler"'), isFalse);
    expect(roundtrip(s), s);
  });

  test('declaration_wrapping_collapses_to_inner_type_tag', () {
    // Statement::Declaration(VariableDeclaration) serializes as
    // {"type": "VariableDeclaration", ...} — NOT {"type":
    // "Declaration"} — because the Declaration arm is untagged.
    final s = DeclarationStatement(VariableDeclaration(
      kind: VarKind.const_,
      declarations: [
        VariableDeclarator(
          id: const IdentifierBinding(Identifier(name: 'x')),
          init: lit(1),
        )
      ],
    ));
    expect(typeTag(s), 'VariableDeclaration');
    expect(roundtrip(s), s);
  });
}

/// `try { ; } catch (e) { ; } finally { ; }`.
TryStatement _fullTry() {
  BlockStatement one() => BlockStatement(body: [empty()]);
  return TryStatement(
    cv: 'try.1',
    block: one(),
    handler: CatchClause(
      cv: 'catch.1',
      param: const Identifier(name: 'e'),
      body: one(),
    ),
    finalizer: one(),
  );
}
