/// Coverage for the bridge's defensive arms: malformed CST shapes the
/// real grammar never emits (missing children, bad arities, unknown
/// rules) plus decline paths unreachable end-to-end.
///
/// These tests call [grammarToProgram] on hand-built [ASTNode]s. Three
/// lines are intentionally left uncovered (documented at the bottom):
/// two provably dead branches and one lexer-unreachable escape tail.
library;

import 'package:coding_adventures_javascript_ast/javascript_ast.dart' as jsast;
import 'package:coding_adventures_javascript_parser/javascript_parser.dart';
import 'package:coding_adventures_javascript_parser/src/bridge.dart'
    show splitRegexLiteral;
import 'package:coding_adventures_javascript_tokens/javascript_tokens.dart';
import 'package:coding_adventures_lexer/lexer.dart';
import 'package:coding_adventures_parser/parser.dart' hide Program;
import 'package:test/test.dart';

Token t(String value, [String type = 'NAME']) =>
    Token(type: type, value: value, line: 1, column: 1);

ASTNode n(String rule,
        [List<Object> children = const [], int? line, int? col]) =>
    ASTNode(
        ruleName: rule, children: children, startLine: line, startColumn: col);

/// A primary `x` usable as an expression anywhere.
ASTNode px() => n('primary_expression', [t('x')]);

jsast.Program atRoot(ASTNode root) => grammarToProgram(root, EsVersion.es2025);

jsast.Program atAlt(Object alt) => atRoot(n('program', [
      n('source_element', [alt])
    ]));

jsast.Program atStmt(Object child) => atAlt(n('statement', [child]));

jsast.Program atExpr(Object expr) =>
    atStmt(n('expression_statement', [expr, t(';', 'SEMICOLON')]));

/// A bare `class C {}` declaration node (name + empty body).
ASTNode classDeclNode() => n('class_declaration', [
      t('class', 'KEYWORD'),
      t('C'),
      n('class_body', []),
    ]);

void throwsUnsupported(ASTNode root, [String? part]) {
  try {
    atRoot(root);
  } on BridgeError catch (e) {
    expect(e.isUnsupportedSyntax, isTrue, reason: 'got: $e');
    if (part != null) {
      expect(e.message, contains(part), reason: 'got: ${e.message}');
    }
    return;
  }
  fail('expected UnsupportedSyntax, bridged OK');
}

void throwsInternal(ASTNode root, [String? part]) {
  try {
    atRoot(root);
  } on BridgeError catch (e) {
    expect(e.isUnsupportedSyntax, isFalse, reason: 'got: $e');
    if (part != null) {
      expect(e.message, contains(part), reason: 'got: ${e.message}');
    }
    return;
  }
  fail('expected InternalError, bridged OK');
}

void main() {
  group('bridge malformed trees', () {
    test('root_must_be_program', () {
      throwsInternal(
        n('foo'),
        "expected root rule 'program', got 'foo'",
      );
    });

    test('source_element_needs_one_child', () {
      throwsInternal(
        n('program', [n('source_element', [])]),
        'expected 1 child',
      );
      throwsInternal(
        n('program', [
          n('source_element', [n('statement', []), n('statement', [])]),
        ]),
        'expected 1 child',
      );
    });

    test('decorated_class_with_decorators_declines', () {
      throwsUnsupported(
        n('program', [
          n('source_element', [
            n('decorated_class_declaration', [
              classDeclNode(),
              classDeclNode(),
            ]),
          ]),
        ]),
      );
    });

    test('bare_class_declaration_bridges', () {
      final p = atAlt(classDeclNode());
      final item = p.body[0];
      expect(item, isA<jsast.DeclarationItem>());
      final d = (item as jsast.DeclarationItem).declaration;
      expect(d, isA<jsast.ClassDeclaration>(), reason: 'got $d');
      expect((d as jsast.ClassDeclaration).id.name, 'C');
    });

    test('unknown_source_alternative_declines', () {
      throwsUnsupported(
        n('program', [
          n('source_element', [n('bogus_thing')]),
        ]),
      );
    });

    test('block_import_declines', () {
      // A VALID import nested in a block converts, then is rejected as a
      // statement-list item (imports are module-top-level only).
      throwsUnsupported(
        n('program', [
          n('source_element', [
            n('statement', [
              n('block', [
                n('import_declaration', [
                  n('module_specifier', [t('y', 'STRING')]),
                ]),
              ]),
            ]),
          ]),
        ]),
      );
    });

    test('import_default_arity_mismatch_declines', () {
      throwsUnsupported(
        n('program', [
          n('source_element', [
            n('import_declaration', [
              n('import_clause', [
                n('default_import', [t('x'), t('y')]),
              ]),
              n('from_clause', [t('z', 'STRING')]),
            ]),
          ]),
        ]),
      );
    });

    test('import_namespace_arity_mismatch_declines', () {
      throwsUnsupported(
        n('program', [
          n('source_element', [
            n('import_declaration', [
              n('import_clause', [
                n('namespace_import', [t('*'), t('as')]),
              ]),
              n('from_clause', [t('z', 'STRING')]),
            ]),
          ]),
        ]),
      );
    });

    test('import_specifier_arity_mismatch_declines', () {
      throwsUnsupported(
        n('program', [
          n('source_element', [
            n('import_declaration', [
              n('import_clause', [
                n('named_imports', [
                  n('import_specifier', [t('a'), t('b')]),
                ]),
              ]),
              n('from_clause', [t('z', 'STRING')]),
            ]),
          ]),
        ]),
      );
    });

    test('import_clause_unknown_part_declines', () {
      throwsUnsupported(
        n('program', [
          n('source_element', [
            n('import_declaration', [
              n('import_clause', [n('bogus_part')]),
              n('from_clause', [t('z', 'STRING')]),
            ]),
          ]),
        ]),
      );
    });

    test('import_shape_mismatch_declines', () {
      throwsUnsupported(
        n('program', [
          n('source_element', [
            n('import_declaration', [n('bogus')]),
          ]),
        ]),
      );
    });

    test('import_missing_source_declines', () {
      throwsUnsupported(
        n('program', [
          n('source_element', [
            n('import_declaration', [n('module_specifier', [])]),
          ]),
        ]),
      );
    });

    test('export_default_decorated_bad_shape_declines', () {
      throwsUnsupported(
        n('program', [
          n('source_element', [
            n('export_declaration', [
              t('default', 'KEYWORD'),
              n('decorated_class_declaration', [
                classDeclNode(),
                classDeclNode(),
              ]),
            ]),
          ]),
        ]),
      );
    });

    test('export_default_bare_class_bridges', () {
      final p = atAlt(
        n('export_declaration', [t('default', 'KEYWORD'), classDeclNode()]),
      );
      final item = p.body[0];
      expect(item, isA<jsast.DeclarationItem>());
      final d = (item as jsast.DeclarationItem).declaration;
      expect(d, isA<jsast.ExportDefaultDeclaration>(), reason: 'got $d');
      expect(
        (d as jsast.ExportDefaultDeclaration).declaration,
        isA<jsast.DefaultClass>(),
      );
    });

    test('export_star_missing_from_declines', () {
      throwsUnsupported(
        n('program', [
          n('source_element', [
            n('export_declaration', [t('*'), n('bogus')]),
          ]),
        ]),
      );
    });

    test('export_star_missing_source_declines', () {
      throwsUnsupported(
        n('program', [
          n('source_element', [
            n('export_declaration', [t('*'), n('from_clause', [])]),
          ]),
        ]),
      );
    });

    test('export_specifier_arity_mismatch_declines', () {
      throwsUnsupported(
        n('program', [
          n('source_element', [
            n('export_declaration', [
              n('named_exports', [
                n('export_specifier', [t('a'), t('b')]),
              ]),
            ]),
          ]),
        ]),
      );
    });

    test('export_missing_inner_is_internal', () {
      throwsInternal(
        n('program', [
          n('source_element', [n('export_declaration', [])]),
        ]),
        'missing inner declaration',
      );
    });

    test('export_inner_decorated_bad_shape_declines', () {
      throwsUnsupported(
        n('program', [
          n('source_element', [
            n('export_declaration', [
              n('decorated_class_declaration', [
                classDeclNode(),
                classDeclNode(),
              ]),
            ]),
          ]),
        ]),
      );
    });

    test('export_inner_bare_class_bridges', () {
      final p = atAlt(n('export_declaration', [classDeclNode()]));
      final item = p.body[0];
      expect(item, isA<jsast.DeclarationItem>());
      final d = (item as jsast.DeclarationItem).declaration;
      expect(d, isA<jsast.ExportNamedDeclaration>(), reason: 'got $d');
      final inner = (d as jsast.ExportNamedDeclaration).declaration;
      expect(inner, isA<jsast.ClassDeclaration>(), reason: 'got $inner');
    });

    test('export_inner_unknown_declines', () {
      throwsUnsupported(
        n('program', [
          n('source_element', [
            n('export_declaration', [n('bogus')]),
          ]),
        ]),
      );
    });

    test('statement_needs_child', () {
      throwsInternal(
        n('program', [
          n('source_element', [n('statement', [])]),
        ]),
        'expected 1 child in statement',
      );
    });

    test('statement_lexical_declaration_bridges', () {
      final p = atStmt(
        n('lexical_declaration', [
          t('let', 'KEYWORD'),
          n('binding_list', [
            n('lexical_binding', [t('x')]),
          ]),
        ]),
      );
      final item = p.body[0];
      expect(item, isA<jsast.StatementItem>());
      final s = (item as jsast.StatementItem).statement;
      expect(s, isA<jsast.DeclarationStatement>(), reason: 'got $s');
      final d = (s as jsast.DeclarationStatement).declaration;
      expect(d, isA<jsast.VariableDeclaration>(), reason: 'got $d');
      expect((d as jsast.VariableDeclaration).kind, jsast.VarKind.let);
    });

    test('await_using_declaration_declines', () {
      throwsUnsupported(
        n('program', [
          n('source_element', [
            n('statement', [n('await_using_declaration')]),
          ]),
        ]),
      );
    });

    test('unknown_statement_rule_is_internal', () {
      throwsInternal(
        n('program', [
          n('source_element', [
            n('statement', [n('bogus_statement')]),
          ]),
        ]),
        'unknown statement child rule',
      );
    });

    test('control_statements_need_two_nodes', () {
      for (final rule in [
        'if_statement',
        'while_statement',
        'do_while_statement',
        'with_statement',
      ]) {
        throwsInternal(
          n('program', [
            n('source_element', [
              n('statement', [
                n(rule, [px()]),
              ]),
            ]),
          ]),
          rule,
        );
      }
    });

    test('for_body_fallback_paths', () {
      // No nodes at all: the `??=` fallback yields null → missing body.
      throwsInternal(
        n('program', [
          n('source_element', [
            n('statement', [
              n('for_statement', [t(';'), t(';')]),
            ]),
          ]),
        ]),
        'for_statement: missing body',
      );
      // Nodes exist but phase 3 is empty: the fallback picks the last node
      // (which then fails body conversion — still an internal error).
      throwsInternal(
        n('program', [
          n('source_element', [
            n('statement', [
              n('for_statement', [px(), t(';'), t(';')]),
            ]),
          ]),
        ]),
      );
    });

    test('for_in_left_right_body_required', () {
      throwsInternal(
        n('program', [
          n('source_element', [
            n('statement', [n('for_in_statement', [])]),
          ]),
        ]),
        'for_in_statement: missing left',
      );
      throwsInternal(
        n('program', [
          n('source_element', [
            n('statement', [
              n('for_in_statement', [px(), t('in')]),
            ]),
          ]),
        ]),
        'for_in_statement: missing right expression',
      );
      throwsInternal(
        n('program', [
          n('source_element', [
            n('statement', [
              n('for_in_statement', [px(), t('in'), px()]),
            ]),
          ]),
        ]),
        'for_in_statement: missing body',
      );
    });

    test('for_of_left_right_body_required', () {
      throwsInternal(
        n('program', [
          n('source_element', [
            n('statement', [n('for_of_statement', [])]),
          ]),
        ]),
        'for_of_statement: missing left',
      );
      throwsInternal(
        n('program', [
          n('source_element', [
            n('statement', [
              n('for_of_statement', [px(), t('of')]),
            ]),
          ]),
        ]),
        'for_of_statement: missing right expression',
      );
      throwsInternal(
        n('program', [
          n('source_element', [
            n('statement', [
              n('for_of_statement', [px(), t('of'), px()]),
            ]),
          ]),
        ]),
        'for_of_statement: missing body',
      );
    });

    test('labeled_statement_needs_label_and_body', () {
      throwsInternal(
        n('program', [
          n('source_element', [
            n('statement', [
              n('labelled_statement', [
                n('statement', [n('empty_statement')]),
              ]),
            ]),
          ]),
        ]),
        'missing label name',
      );
      throwsInternal(
        n('program', [
          n('source_element', [
            n('statement', [
              n('labelled_statement', [t('x')]),
            ]),
          ]),
        ]),
        'missing body statement',
      );
    });

    test('try_finally_catch_blocks_required', () {
      throwsInternal(
        n('program', [
          n('source_element', [
            n('statement', [n('try_statement', [])]),
          ]),
        ]),
        'try_statement: missing try block',
      );
      throwsInternal(
        n('program', [
          n('source_element', [
            n('statement', [
              n('try_statement', [
                n('block', []),
                n('finally_clause', []),
              ]),
            ]),
          ]),
        ]),
        'finally_clause: missing block',
      );
      throwsInternal(
        n('program', [
          n('source_element', [
            n('statement', [
              n('try_statement', [
                n('block', []),
                n('catch_clause', []),
              ]),
            ]),
          ]),
        ]),
        'catch_clause: missing body block',
      );
    });

    test('expression_variable_declarator_shapes_required', () {
      throwsInternal(
        n('program', [
          n('source_element', [
            n('statement', [n('expression_statement', [])]),
          ]),
        ]),
        'expression_statement: missing expression',
      );
      throwsInternal(
        n('program', [
          n('source_element', [
            n('statement', [n('variable_statement', [])]),
          ]),
        ]),
        'variable_statement: missing declaration list',
      );
      throwsInternal(
        n('program', [
          n('source_element', [
            n('statement', [
              n('variable_statement', [
                n('variable_declaration_list', [
                  n('variable_declaration', []),
                ]),
              ]),
            ]),
          ]),
        ]),
        'variable declarator: missing name',
      );
      throwsInternal(
        n('program', [
          n('source_element', [
            n('statement', [
              n('lexical_declaration', [t('let')])
            ]),
          ]),
        ]),
        'lexical_declaration: missing binding_list',
      );
      throwsInternal(
        n('program', [
          n('source_element', [
            n('function_declaration', [t('function', 'KEYWORD')]),
          ]),
        ]),
        'function_declaration: missing name',
      );
    });

    test('declarator_init_expression_contains', () {
      // An init node whose rule merely *contains* 'expression' takes the
      // second `||` operand, then fails dispatch as an unknown rule.
      throwsInternal(
        n('program', [
          n('source_element', [
            n('statement', [
              n('variable_statement', [
                n('variable_declaration_list', [
                  n('variable_declaration', [
                    t('x'),
                    n('weird_expression'),
                  ]),
                ]),
              ]),
            ]),
          ]),
        ]),
        "unknown expression rule 'weird_expression'",
      );
    });

    test('class_bodies_and_names_required', () {
      throwsInternal(
        n('program', [
          n('source_element', [
            n('statement', [
              n('expression_statement', [
                n('assignment_expression', [
                  n('class_expression', [t('class', 'KEYWORD')]),
                ]),
              ]),
            ]),
          ]),
        ]),
        'class_expression: missing class_body',
      );
      throwsUnsupported(
        n('program', [
          n('source_element', [
            n('class_declaration', [n('class_body', [])])
          ]),
        ]),
      );
      throwsInternal(
        n('program', [
          n('source_element', [
            n('class_declaration', [t('class', 'KEYWORD'), t('C')]),
          ]),
        ]),
        'class_declaration: missing class_body',
      );
    });

    test('heritage_lone_name_token_bridges', () {
      final p = atAlt(
        n('class_declaration', [
          t('class', 'KEYWORD'),
          t('C'),
          n('class_heritage', [t('extends', 'KEYWORD'), t('B')]),
          n('class_body', []),
        ]),
      );
      final item = p.body[0];
      expect(item, isA<jsast.DeclarationItem>());
      final d = (item as jsast.DeclarationItem).declaration;
      expect(d, isA<jsast.ClassDeclaration>(), reason: 'got $d');
      final s = (d as jsast.ClassDeclaration).superClass;
      expect(s, isA<jsast.Identifier>(), reason: 'got $s');
      expect((s as jsast.Identifier).name, 'B');
    });

    test('heritage_ambiguous_tokens_decline', () {
      throwsUnsupported(
        n('program', [
          n('source_element', [
            n('class_declaration', [
              t('class', 'KEYWORD'),
              t('C'),
              n('class_heritage', [t('extends', 'KEYWORD'), t('a'), t('b')]),
              n('class_body', []),
            ]),
          ]),
        ]),
      );
    });

    test('class_element_async_token_declines', () {
      throwsUnsupported(
        n('program', [
          n('source_element', [
            n('class_declaration', [
              t('class', 'KEYWORD'),
              t('C'),
              n('class_body', [
                n('class_element', [
                  t('async'),
                  n('method_definition', []),
                ]),
              ]),
            ]),
          ]),
        ]),
      );
    });

    test('field_method_key_shapes_required', () {
      throwsUnsupported(
        n('program', [
          n('source_element', [
            n('class_declaration', [
              t('class', 'KEYWORD'),
              t('C'),
              n('class_body', [
                n('class_element', [n('class_field_declaration', [])]),
              ]),
            ]),
          ]),
        ]),
      );
      throwsInternal(
        n('program', [
          n('source_element', [
            n('class_declaration', [
              t('class', 'KEYWORD'),
              t('C'),
              n('class_body', [
                n('class_element', [n('method_definition', [])]),
              ]),
            ]),
          ]),
        ]),
        'method_definition: missing property_name',
      );
      throwsInternal(
        n('program', [
          n('source_element', [
            n('class_declaration', [
              t('class', 'KEYWORD'),
              t('C'),
              n('class_body', [
                n('class_element', [n('private_method_definition', [])]),
              ]),
            ]),
          ]),
        ]),
        'private_method_definition: missing PRIVATE_NAME',
      );
    });

    test('await_expression_bridges_and_requires_operand', () {
      final p = atExpr(
        n('await_expression', [px()]),
      );
      final item = p.body[0];
      expect(item, isA<jsast.StatementItem>());
      final s = (item as jsast.StatementItem).statement;
      expect(s, isA<jsast.Tagged>());
      final tagged = (s as jsast.Tagged).statement;
      expect(tagged, isA<jsast.TaggedStatementExpression>());
      final e =
          (tagged as jsast.TaggedStatementExpression).statement.expression;
      expect(e, isA<jsast.AwaitExpression>(), reason: 'got $e');
      expect(
        (e as jsast.AwaitExpression).argument,
        isA<jsast.Identifier>(),
      );
      throwsInternal(
        n('program', [
          n('source_element', [
            n('statement', [
              n('expression_statement', [n('await_expression', [])]),
            ]),
          ]),
        ]),
        'await_expression: missing operand',
      );
    });

    test('arrow_missing_body_is_internal', () {
      throwsInternal(
        n('program', [
          n('source_element', [
            n('statement', [
              n('expression_statement', [
                n('arrow_function', [n('arrow_parameters', [])]),
              ]),
            ]),
          ]),
        ]),
        'arrow_function: missing concise_body',
      );
    });

    test('concise_function_body_bridges_to_block', () {
      final p = atExpr(
        n('arrow_function', [
          n('arrow_parameters', []),
          n('concise_body', [n('function_body', [])]),
        ]),
      );
      final item = p.body[0];
      expect(item, isA<jsast.StatementItem>());
      final s = (item as jsast.StatementItem).statement;
      final tagged =
          (s as jsast.Tagged).statement as jsast.TaggedStatementExpression;
      final e = tagged.statement.expression;
      expect(e, isA<jsast.ArrowFunctionExpression>(), reason: 'got $e');
      final body = (e as jsast.ArrowFunctionExpression).body;
      expect(body, isA<jsast.BlockBody>(), reason: 'got $body');
      expect((body as jsast.BlockBody).block.body, isEmpty);
    });

    test('malformed_templates_decline', () {
      ASTNode root(Object template) => n('program', [
            n('source_element', [
              n('statement', [
                n('expression_statement', [template]),
              ]),
            ]),
          ]);
      // Single token that is not TEMPLATE_NO_SUB.
      throwsUnsupported(root(n('template_literal', [t('x')])));
      // TEMPLATE_NO_SUB without backticks.
      throwsUnsupported(
        root(
          n('template_literal', [
            const Token(
                type: 'TEMPLATE_NO_SUB', value: 'abc', line: 1, column: 1),
          ]),
        ),
      );
      // TEMPLATE_HEAD without `${` (two children, so case 2 runs).
      throwsUnsupported(
        root(
          n('template_literal', [
            const Token(
                type: 'TEMPLATE_HEAD', value: '`abc', line: 1, column: 1),
            px(),
          ]),
        ),
      );
      // TEMPLATE_HEAD alone: no expression follows.
      throwsUnsupported(
        root(
          n('template_literal', [
            const Token(
                type: 'TEMPLATE_HEAD', value: '`a\${', line: 1, column: 1),
          ]),
        ),
      );
      // Bad TEMPLATE_MIDDLE.
      throwsUnsupported(
        root(
          n('template_literal', [
            const Token(
                type: 'TEMPLATE_HEAD', value: '`a\${', line: 1, column: 1),
            px(),
            const Token(
                type: 'TEMPLATE_MIDDLE', value: '}b', line: 1, column: 1),
          ]),
        ),
      );
      // Bad TEMPLATE_TAIL.
      throwsUnsupported(
        root(
          n('template_literal', [
            const Token(
                type: 'TEMPLATE_HEAD', value: '`a\${', line: 1, column: 1),
            px(),
            const Token(type: 'TEMPLATE_TAIL', value: '}b', line: 1, column: 1),
          ]),
        ),
      );
      // Unknown delimiter type.
      throwsUnsupported(
        root(
          n('template_literal', [
            const Token(
                type: 'TEMPLATE_HEAD', value: '`a\${', line: 1, column: 1),
            px(),
            t('zzz'),
          ]),
        ),
      );
      // Trailing children after a complete template.
      throwsUnsupported(
        root(
          n('template_literal', [
            const Token(
                type: 'TEMPLATE_HEAD', value: '`a\${', line: 1, column: 1),
            px(),
            const Token(
                type: 'TEMPLATE_TAIL', value: '}b`', line: 1, column: 1),
            t('extra'),
          ]),
        ),
      );
    });

    test('parameter_shapes_required', () {
      ASTNode fnWith(ASTNode param) => n('program', [
            n('source_element', [
              n('function_declaration', [
                t('function', 'KEYWORD'),
                t('f'),
                n('formal_parameters', [param]),
                n('function_body', []),
              ]),
            ]),
          ]);
      // Rest without a name.
      throwsInternal(
        fnWith(n('formal_parameter', [t('...')])),
        'rest parameter: missing name',
      );
      // Default without a name.
      throwsInternal(
        fnWith(
          n('formal_parameter', [t('='), px()]),
        ),
        'default parameter: missing name',
      );
      // Default without an expression.
      throwsInternal(
        fnWith(
          n('formal_parameter', [t('x'), t('=')]),
        ),
        'default parameter: missing default expression',
      );
      // Plain parameter without a token.
      throwsInternal(
        fnWith(n('formal_parameter', [])),
        'formal_parameter: missing name',
      );
    });

    test('declined_and_unknown_expression_rules', () {
      throwsUnsupported(
        n('program', [
          n('source_element', [
            n('statement', [
              n('expression_statement', [n('tagged_template_expression')]),
            ]),
          ]),
        ]),
      );
      throwsUnsupported(
        n('program', [
          n('source_element', [
            n('statement', [
              n('expression_statement', [n('new_target_expression')]),
            ]),
          ]),
        ]),
      );
      throwsInternal(
        n('program', [
          n('source_element', [
            n('statement', [
              n('expression_statement', [n('bogus_expression')]),
            ]),
          ]),
        ]),
        "unknown expression rule 'bogus_expression'",
      );
      throwsInternal(
        n('program', [
          n('source_element', [
            n('statement', [
              n('expression_statement', [n('expression', [])]),
            ]),
          ]),
        ]),
        'expression: no children',
      );
    });

    test('assignment_operator_and_arity', () {
      // Unknown operator token.
      throwsInternal(
        n('program', [
          n('source_element', [
            n('statement', [
              n('expression_statement', [
                n('assignment_expression', [
                  px(),
                  n('assignment_operator', [t('?!')]),
                  px(),
                ]),
              ]),
            ]),
          ]),
        ]),
        'unknown assignment operator',
      );
      // Bad arity (2 nodes).
      throwsInternal(
        n('program', [
          n('source_element', [
            n('statement', [
              n('expression_statement', [
                n('assignment_expression', [px(), px()]),
              ]),
            ]),
          ]),
        ]),
        'assignment_expression: unexpected 2 node children',
      );
    });

    test('conditional_bad_arity_is_internal', () {
      throwsInternal(
        n('program', [
          n('source_element', [
            n('statement', [
              n('expression_statement', [
                n('conditional_expression', [px(), px()]),
              ]),
            ]),
          ]),
        ]),
        'conditional_expression: 2 node children',
      );
    });

    test('fold_operator_count_and_exponent_arity', () {
      // Two operands, zero operator tokens.
      throwsInternal(
        n('program', [
          n('source_element', [
            n('statement', [
              n('expression_statement', [
                n('additive_expression', [px(), px()]),
              ]),
            ]),
          ]),
        ]),
        'operator count < node count',
      );
      // Exponentiation with three operands.
      throwsInternal(
        n('program', [
          n('source_element', [
            n('statement', [
              n('expression_statement', [
                n('exponentiation_expression', [px(), px(), px()]),
              ]),
            ]),
          ]),
        ]),
        'exponentiation_expression: 3 nodes',
      );
    });

    test('postfix_lhs_optional_shapes_required', () {
      ASTNode root(Object expr) => n('program', [
            n('source_element', [
              n('statement', [
                n('expression_statement', [expr])
              ]),
            ]),
          ]);
      throwsInternal(
        root(n('postfix_expression', [])),
        'postfix_expression: unexpected shape',
      );
      throwsInternal(
        root(n('left_hand_side_expression', [])),
        'lhs_expression: expected 1 child',
      );
      throwsInternal(
        root(n('optional_chain_expression', [])),
        'optional_chain_expression: no children',
      );
    });

    test('optional_chain_leading_token_skipped', () {
      // A token before the base node exercises the base-skip iteration.
      final p = atExpr(
        n('optional_chain_expression', [t(','), px()]),
      );
      final item = p.body[0];
      final tagged = ((item as jsast.StatementItem).statement as jsast.Tagged)
          .statement as jsast.TaggedStatementExpression;
      final e = tagged.statement.expression;
      expect(e, isA<jsast.Identifier>(), reason: 'got $e');
      expect((e as jsast.Identifier).name, 'x');
    });

    test('optional_computed_key_search_skips_tokens', () {
      final p = atExpr(
        n('optional_chain_expression', [
          px(),
          t('?.'),
          t('['),
          t(','),
          n('primary_expression', [t('k')]),
          t(']'),
        ]),
      );
      final item = p.body[0];
      final tagged = ((item as jsast.StatementItem).statement as jsast.Tagged)
          .statement as jsast.TaggedStatementExpression;
      final e = tagged.statement.expression;
      expect(e, isA<jsast.ChainExpression>(), reason: 'got $e');
      final inner = (e as jsast.ChainExpression).expression;
      expect(inner, isA<jsast.OptionalMemberExpression>(),
          reason: 'got $inner');
      expect((inner as jsast.OptionalMemberExpression).computed, isTrue);
    });

    test('optional_plain_computed_key_search_skips_tokens', () {
      // The non-optional `[` arm skips to the key node.
      final p = atExpr(
        n('optional_chain_expression', [
          px(),
          t('['),
          t(','),
          n('primary_expression', [t('k')]),
          t(']'),
        ]),
      );
      final item = p.body[0];
      final tagged = ((item as jsast.StatementItem).statement as jsast.Tagged)
          .statement as jsast.TaggedStatementExpression;
      final e = tagged.statement.expression;
      expect(e, isA<jsast.MemberExpression>(), reason: 'got $e');
      expect((e as jsast.MemberExpression).computed, isTrue);
    });

    test('optional_chain_bad_suffixes', () {
      ASTNode root(Object chain) => n('program', [
            n('source_element', [
              n('statement', [
                n('expression_statement', [chain])
              ]),
            ]),
          ]);
      // Nothing after `?.`.
      throwsInternal(
        root(n('optional_chain_expression', [px(), t('?.')])),
        'unexpected child after `?.`',
      );
      // Nothing after `.`.
      throwsInternal(
        root(n('optional_chain_expression', [px(), t('.')])),
        'missing property name after .',
      );
      // A template_literal suffix declines.
      throwsUnsupported(
        root(
          n('optional_chain_expression', [px(), n('template_literal', [])]),
        ),
      );
      // An argument_list suffix declines.
      throwsUnsupported(
        root(
          n('optional_chain_expression', [px(), n('argument_list', [])]),
        ),
      );
    });

    test('optional_chain_stray_token_skipped', () {
      final p = atExpr(
        n('optional_chain_expression', [px(), t(';')]),
      );
      final item = p.body[0];
      final tagged = ((item as jsast.StatementItem).statement as jsast.Tagged)
          .statement as jsast.TaggedStatementExpression;
      expect(
        tagged.statement.expression,
        isA<jsast.Identifier>(),
      );
    });

    test('new_expression_shapes_required', () {
      throwsInternal(
        n('program', [
          n('source_element', [
            n('statement', [
              n('expression_statement', [n('new_expression', [])]),
            ]),
          ]),
        ]),
        'new_expression: expected 1 child',
      );
      throwsInternal(
        n('program', [
          n('source_element', [
            n('statement', [
              n('expression_statement', [
                n('new_expression', [t('new', 'KEYWORD')]),
              ]),
            ]),
          ]),
        ]),
        'new_expression: expected callee after `new`',
      );
    });

    test('call_expression_bad_shapes', () {
      ASTNode root(Object call) => n('program', [
            n('source_element', [
              n('statement', [
                n('expression_statement', [call])
              ]),
            ]),
          ]);
      // No base node (a node child exists, but not first).
      throwsInternal(
        root(n('call_expression', [t(';'), px()])),
        'call_expression: expected a base expression',
      );
      // Dot without a property name.
      throwsInternal(
        root(n('call_expression', [px(), t('.')])),
        'call_expression.dot: missing property name',
      );
      // Computed without a key node.
      throwsInternal(
        root(n('call_expression', [px(), t('[')])),
        'call_expression.computed: missing key',
      );
      // Unrecognised suffix fails closed.
      throwsUnsupported(root(n('call_expression', [px(), t(';')])));
    });

    test('spread_argument_needs_expression', () {
      throwsInternal(
        n('program', [
          n('source_element', [
            n('statement', [
              n('expression_statement', [
                n('call_expression', [
                  px(),
                  n('arguments', [
                    n('argument_list', [
                      n('spread_element', [t('...')]),
                    ]),
                  ]),
                ]),
              ]),
            ]),
          ]),
        ]),
        'spread argument: missing expression',
      );
    });

    test('explicit_argument_wrapper_unwraps', () {
      final p = atExpr(
        n('call_expression', [
          px(),
          n('arguments', [
            n('argument_list', [
              n('argument', [px()]),
            ]),
          ]),
        ]),
      );
      final item = p.body[0];
      final tagged = ((item as jsast.StatementItem).statement as jsast.Tagged)
          .statement as jsast.TaggedStatementExpression;
      final e = tagged.statement.expression;
      expect(e, isA<jsast.CallExpression>(), reason: 'got $e');
      final arg0 = (e as jsast.CallExpression).arguments[0];
      expect(arg0, isA<jsast.Identifier>(), reason: 'got $arg0');
    });

    test('dynamic_import_needs_source', () {
      throwsInternal(
        n('program', [
          n('source_element', [
            n('statement', [
              n('expression_statement', [
                n('dynamic_import', [t('import', 'KEYWORD')]),
              ]),
            ]),
          ]),
        ]),
        'dynamic_import: no source expression',
      );
    });

    test('member_empty_and_optional_decline', () {
      throwsInternal(
        n('program', [
          n('source_element', [
            n('statement', [
              n('expression_statement', [n('member_expression', [])]),
            ]),
          ]),
        ]),
        'member_expression: no children',
      );
      try {
        atExpr(
          n('member_expression', [px(), t('?.')]),
        );
        fail('expected UnsupportedSyntax');
      } on BridgeError catch (e) {
        expect(e.isUnsupportedSyntax, isTrue);
        expect(e.message, contains('OptionalMemberExpression'));
      }
    });

    test('lone_super_token_bridges', () {
      final p = atExpr(n('member_expression', [t('super', 'KEYWORD')]));
      final item = p.body[0];
      final tagged = ((item as jsast.StatementItem).statement as jsast.Tagged)
          .statement as jsast.TaggedStatementExpression;
      expect(
        tagged.statement.expression,
        isA<jsast.Super>(),
      );
    });

    test('member_new_form_needs_callee_and_args', () {
      throwsInternal(
        n('program', [
          n('source_element', [
            n('statement', [
              n('expression_statement', [
                n('member_expression', [t('new', 'KEYWORD'), px()]),
              ]),
            ]),
          ]),
        ]),
        'missing callee or arguments',
      );
    });

    test('member_primary_base_required', () {
      throwsInternal(
        n('program', [
          n('source_element', [
            n('statement', [
              n('expression_statement', [
                n('member_expression', [t(';'), px()]),
              ]),
            ]),
          ]),
        ]),
        'member_expression: expected primary base',
      );
    });

    test('member_suffix_shapes_required', () {
      ASTNode root(Object member) => n('program', [
            n('source_element', [
              n('statement', [
                n('expression_statement', [member])
              ]),
            ]),
          ]);
      throwsInternal(
        root(n('member_expression', [px(), t('.')])),
        'member_expression.dot: missing property name',
      );
      throwsInternal(
        root(n('member_expression', [px(), t('[')])),
        'member_expression.computed: missing key',
      );
    });

    test('member_stray_token_skipped', () {
      final p = atExpr(n('member_expression', [px(), t(';')]));
      final item = p.body[0];
      final tagged = ((item as jsast.StatementItem).statement as jsast.Tagged)
          .statement as jsast.TaggedStatementExpression;
      final e = tagged.statement.expression;
      expect(e, isA<jsast.Identifier>(), reason: 'got $e');
    });

    test('identifier_name_node_after_dot_bridges', () {
      for (final rule in ['identifier_name', 'reserved_word']) {
        final p = atExpr(
          n('member_expression', [
            px(),
            t('.'),
            n(rule, [t('if')]),
          ]),
        );
        final item = p.body[0];
        final tagged = ((item as jsast.StatementItem).statement as jsast.Tagged)
            .statement as jsast.TaggedStatementExpression;
        final e = tagged.statement.expression;
        expect(e, isA<jsast.MemberExpression>(), reason: 'for $rule: $e');
        final prop = (e as jsast.MemberExpression).property;
        expect(prop, isA<jsast.Identifier>(), reason: 'for $rule');
        expect((prop as jsast.Identifier).name, 'if', reason: 'for $rule');
      }
    });

    test('primary_unrecognised_shape_is_internal', () {
      throwsInternal(
        n('program', [
          n('source_element', [
            n('statement', [
              n('expression_statement', [n('primary_expression', [])]),
            ]),
          ]),
        ]),
        'primary_expression: unrecognised shape',
      );
    });

    test('malformed_regex_token_is_internal', () {
      throwsInternal(
        n('program', [
          n('source_element', [
            n('statement', [
              n('expression_statement', [
                n('primary_expression', [
                  const Token(type: 'REGEX', value: 'abc', line: 1, column: 1),
                ]),
              ]),
            ]),
          ]),
        ]),
        'malformed regex literal token',
      );
    });

    test('regex_asserts_fire_on_bad_split', () {
      // A pattern with a raw line terminator trips the defence-in-depth
      // assert (only evaluated on failure).
      expect(
        () => atExpr(
          n('primary_expression', [
            const Token(type: 'REGEX', value: '/a\nb/', line: 1, column: 1),
          ]),
        ),
        throwsA(isA<AssertionError>()),
      );
      // Flags outside [dgimsuy] trip the flags assert.
      expect(
        () => atExpr(
          n('primary_expression', [
            const Token(type: 'REGEX', value: '/a/zz', line: 1, column: 1),
          ]),
        ),
        throwsA(isA<AssertionError>()),
      );
    });

    test('unparseable_number_token_is_internal', () {
      throwsInternal(
        n('program', [
          n('source_element', [
            n('statement', [
              n('expression_statement', [
                n('primary_expression', [
                  const Token(type: 'NUMBER', value: '0x', line: 1, column: 1),
                ]),
              ]),
            ]),
          ]),
        ]),
        'failed to parse numeric literal',
      );
    });

    test('over_u64_hex_is_internal', () {
      // 17 hex digits exceed the u64 bound the reference enforces.
      throwsInternal(
        n('program', [
          n('source_element', [
            n('statement', [
              n('expression_statement', [
                n('primary_expression', [
                  const Token(
                      type: 'NUMBER',
                      value: '0xFFFFFFFFFFFFFFFFFF',
                      line: 1,
                      column: 1),
                ]),
              ]),
            ]),
          ]),
        ]),
        'failed to parse numeric literal',
      );
    });

    test('keyword_expression_declines', () {
      try {
        atExpr(
          n('primary_expression', [t('super', 'KEYWORD')]),
        );
        fail('expected UnsupportedSyntax');
      } on BridgeError catch (e) {
        expect(e.isUnsupportedSyntax, isTrue);
        expect(e.message, contains('keyword-expression:super'));
      }
    });

    test('unknown_token_type_falls_back_to_identifier', () {
      final p = atExpr(
        n('primary_expression', [t('??', 'PUNCT')]),
      );
      final item = p.body[0];
      final tagged = ((item as jsast.StatementItem).statement as jsast.Tagged)
          .statement as jsast.TaggedStatementExpression;
      final e = tagged.statement.expression;
      expect(e, isA<jsast.Identifier>(), reason: 'got $e');
      expect((e as jsast.Identifier).name, '??');
    });

    test('array_spread_shapes', () {
      // A sibling `...` token declines.
      throwsUnsupported(
        n('program', [
          n('source_element', [
            n('statement', [
              n('expression_statement', [
                n('array_literal', [
                  n('element_list', [t('...')]),
                ]),
              ]),
            ]),
          ]),
        ]),
      );
      // A spread element without an expression is internal.
      throwsInternal(
        n('program', [
          n('source_element', [
            n('statement', [
              n('expression_statement', [
                n('array_literal', [
                  n('element_list', [
                    n('spread_element', [t('...')]),
                  ]),
                ]),
              ]),
            ]),
          ]),
        ]),
        'spread element: missing expression',
      );
    });

    test('array_bare_expression_child_bridges', () {
      // A single-element array with no `element_list` wrapper.
      final p = atExpr(n('array_literal', [px()]));
      final item = p.body[0];
      final tagged = ((item as jsast.StatementItem).statement as jsast.Tagged)
          .statement as jsast.TaggedStatementExpression;
      final e = tagged.statement.expression;
      expect(e, isA<jsast.ArrayExpression>(), reason: 'got $e');
      expect((e as jsast.ArrayExpression).elements.length, 1);
    });

    test('object_spread_needs_argument', () {
      throwsInternal(
        n('program', [
          n('source_element', [
            n('statement', [
              n('expression_statement', [
                n('object_literal', [
                  n('property_definition', [
                    n('object_spread_property', []),
                  ]),
                ]),
              ]),
            ]),
          ]),
        ]),
        'object spread: no argument expression',
      );
    });

    test('property_definition_shapes', () {
      // No children and no name token.
      throwsInternal(
        n('program', [
          n('source_element', [
            n('statement', [
              n('expression_statement', [
                n('object_literal', [n('property_definition', [])]),
              ]),
            ]),
          ]),
        ]),
        'property_definition: missing name',
      );
      // Three node children match no arm.
      throwsUnsupported(
        n('program', [
          n('source_element', [
            n('statement', [
              n('expression_statement', [
                n('object_literal', [
                  n('property_definition', [px(), px(), px()]),
                ]),
              ]),
            ]),
          ]),
        ]),
      );
    });

    test('property_key_shapes_required', () {
      // Computed brackets without a key expression.
      throwsInternal(
        n('program', [
          n('source_element', [
            n('statement', [
              n('expression_statement', [
                n('object_literal', [
                  n('property_definition', [
                    n('property_name', [t('[')]),
                    px(),
                  ]),
                ]),
              ]),
            ]),
          ]),
        ]),
        'computed key: missing key expression',
      );
      // No key token at all.
      throwsInternal(
        n('program', [
          n('source_element', [
            n('statement', [
              n('expression_statement', [
                n('object_literal', [
                  n('property_definition', [
                    n('property_name', []),
                    px(),
                  ]),
                ]),
              ]),
            ]),
          ]),
        ]),
        'property_name: no key token',
      );
    });

    test('line_only_location_formats', () {
      // A node with a line but no column formats as `line:?`.
      try {
        atRoot(
          n('program', [
            n(
                'source_element',
                [
                  n('bogus_thing', [], 1),
                ],
                1),
          ]),
        );
        fail('expected UnsupportedSyntax');
      } on BridgeError catch (e) {
        expect(e.isUnsupportedSyntax, isTrue);
        expect(e.message, contains('at 1:?'));
      }
    });

    test('splitter_extra_cases', () {
      // A trailing backslash escapes nothing; no closing delimiter found.
      expect(splitRegexLiteral('/a\\'), isNull);
      // An unclosed class with no closing delimiter.
      expect(splitRegexLiteral('/['), isNull);
      // Escaped chars inside a class stay inert.
      expect(splitRegexLiteral('/[\\]]/')?.pattern, '[\\]]');
    });

    test('truncated_escapes_stay_literal', () {
      jsast.Expression exprOf(String src) {
        final p = parseJavascriptProgram(src, EsVersion.es2025);
        final item = p.body[0];
        final tagged = ((item as jsast.StatementItem).statement as jsast.Tagged)
            .statement as jsast.TaggedStatementExpression;
        return tagged.statement.expression;
      }

      var e = exprOf(r'"\x";');
      expect(e, isA<jsast.StringLiteral>(), reason: 'got $e');
      expect((e as jsast.StringLiteral).value, r'\x');
      // Truncated but valid hex still decodes (take(4) takes what's there).
      e = exprOf(r'"\u12";');
      expect(e, isA<jsast.StringLiteral>(), reason: 'got $e');
      expect((e as jsast.StringLiteral).value, '\x12');
      // Truncated AND invalid hex stays literal.
      e = exprOf(r'"\u1Z";');
      expect(e, isA<jsast.StringLiteral>(), reason: 'got $e');
      expect((e as jsast.StringLiteral).value, r'\u1Z');
      // Unclosed `\u{`: the partial hex still decodes.
      e = exprOf(r'"\u{4";');
      expect(e, isA<jsast.StringLiteral>(), reason: 'got $e');
      expect((e as jsast.StringLiteral).value, '\x04');
    });

    test('labeled_break_carries_label', () {
      final p = parseJavascriptProgram(
        'a: while(x){break a;}',
        EsVersion.es2025,
      );
      final item = p.body[0];
      final labeled = ((item as jsast.StatementItem).statement as jsast.Tagged)
          .statement as jsast.TaggedStatementLabeled;
      final loop = labeled.statement.body;
      final whileStmt =
          (loop as jsast.Tagged).statement as jsast.TaggedStatementWhile;
      final block = whileStmt.statement.body;
      final stmts =
          ((block as jsast.Tagged).statement as jsast.TaggedStatementBlock)
              .statement
              .body;
      final s = stmts[0];
      expect(
        (s as jsast.Tagged).statement,
        isA<jsast.TaggedStatementBreak>(),
      );
      final b = ((s).statement as jsast.TaggedStatementBreak).statement;
      expect(b.label?.name, 'a');
    });
  });
}

// Intentionally uncovered lines in `bridge.dart` (5):
// - the `|| n.ruleName == 'assignment_expression'` operand: dead by
//   construction (`contains('expression')` already matches it), kept to
//   mirror the reference's redundant guard exactly;
// - the three `unknown * op` null arms in the fold helpers: unreachable
//   (every call site passes only spellings the parser tables accept),
//   kept as fail-closed guards mirroring the reference;
// - the trailing-backslash decode tail: unreachable through the lexer (a
//   `\` always escapes the character that follows it), kept to mirror the
//   reference's total function.
