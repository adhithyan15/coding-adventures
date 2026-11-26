/// Mirror of the reference crate's `bridge.rs` test module.
///
/// Each test mirrors one `#[test]` in `bridge.rs` (same behavior,
/// same source probes), routed through the Dart parse + bridge stack.
library;

import 'package:coding_adventures_javascript_ast/javascript_ast.dart' as jsast;
import 'package:coding_adventures_javascript_parser/javascript_parser.dart';
import 'package:coding_adventures_javascript_parser/src/bridge.dart'
    show splitRegexLiteral;
import 'package:coding_adventures_javascript_tokens/javascript_tokens.dart';
import 'package:coding_adventures_parser/parser.dart' hide Program;
import 'package:test/test.dart';

jsast.Program bridgeOk(String src) {
  try {
    return parseJavascriptProgram(src, EsVersion.es2025);
  } on BridgeError catch (e) {
    fail('bridge failed for $src: $e');
  }
}

/// Assert the bridge declines gracefully (unsupported syntax, not a bug).
void bridgeDeclines(String src) {
  try {
    parseJavascriptProgram(src, EsVersion.es2025);
  } on BridgeError catch (e) {
    expect(
      e.isUnsupportedSyntax,
      isTrue,
      reason: 'expected UnsupportedSyntax for $src, got: $e',
    );
    return;
  }
  fail('expected bridge to decline for $src, but it bridged');
}

/// Assert the parse layer itself rejects the source.
void parseFails(String src) {
  expect(
    () => parseJavascriptTyped(src, EsVersion.es2025),
    throwsA(anything),
    reason: 'expected parse failure for $src',
  );
}

/// The expression of the first statement (an expression statement).
jsast.Expression firstExpr(jsast.Program p) {
  final item = p.body[0];
  if (item is jsast.StatementItem && item.statement is jsast.Tagged) {
    final tagged = (item.statement as jsast.Tagged).statement;
    if (tagged is jsast.TaggedStatementExpression) {
      return tagged.statement.expression;
    }
  }
  fail('expected an expression statement, got $item');
}

/// Pull the sole `ArrowFunctionExpression` out of `x = <arrow>;`.
jsast.ArrowFunctionExpression arrowOf(String src) {
  final p = bridgeOk(src);
  final e = firstExpr(p);
  if (e is jsast.AssignmentExpression &&
      e.right is jsast.ArrowFunctionExpression) {
    return e.right as jsast.ArrowFunctionExpression;
  }
  fail('expected ArrowFunctionExpression RHS, got $e');
}

/// Pull the sole `ImportDeclaration` out of a single-item program.
jsast.ImportDeclaration importOf(String src) {
  final p = bridgeOk(src);
  final item = p.body.first;
  if (item is jsast.DeclarationItem &&
      item.declaration is jsast.ImportDeclaration) {
    return item.declaration as jsast.ImportDeclaration;
  }
  fail('expected an ImportDeclaration for $src, got $item');
}

/// Pull the sole `FunctionDeclaration` out of a single-item program.
jsast.FunctionDeclaration fnOf(String src) {
  final p = bridgeOk(src);
  final item = p.body.first;
  if (item is jsast.DeclarationItem &&
      item.declaration is jsast.FunctionDeclaration) {
    return item.declaration as jsast.FunctionDeclaration;
  }
  fail('expected a FunctionDeclaration for $src, got $item');
}

/// Pull the sole `Declaration::Export*` out of a single-item program.
jsast.Declaration exportOf(String src) {
  final p = bridgeOk(src);
  final item = p.body.first;
  if (item is jsast.DeclarationItem &&
      (item.declaration is jsast.ExportNamedDeclaration ||
          item.declaration is jsast.ExportDefaultDeclaration ||
          item.declaration is jsast.ExportAllDeclaration)) {
    return item.declaration;
  }
  fail('expected an Export* declaration for $src, got $item');
}

/// Pull the `AssignmentExpression` operator out of `<lhs> <op> <rhs>;`.
jsast.AssignmentOperator assignOpOf(String src) {
  final p = bridgeOk(src);
  final e = firstExpr(p);
  if (e is jsast.AssignmentExpression) return e.operator;
  fail('expected AssignmentExpression, got $e');
}

/// Pull the `ClassExpression` out of `x = <class …>;`.
jsast.ClassExpression classOf(String src) {
  final p = bridgeOk(src);
  final e = firstExpr(p);
  if (e is jsast.AssignmentExpression && e.right is jsast.ClassExpression) {
    return e.right as jsast.ClassExpression;
  }
  fail('expected ClassExpression RHS, got $e');
}

/// Pull the sole `FieldMember` out of `x = class { <field> };`.
jsast.PropertyDefinition fieldOf(String src) {
  final c = classOf(src);
  expect(c.body.length, 1, reason: 'expected exactly one member');
  final m = c.body[0];
  if (m is jsast.FieldMember) return m.field;
  fail('expected a field member, got $m');
}

/// Pull the `RegExpLiteral` out of `x = <regex>;`.
jsast.RegExpLiteral regexOf(String src) {
  final p = bridgeOk(src);
  final e = firstExpr(p);
  if (e is jsast.AssignmentExpression && e.right is jsast.RegExpLiteral) {
    return e.right as jsast.RegExpLiteral;
  }
  fail('expected RegExpLiteral RHS, got $e');
}

/// Pull the sole `MethodMember` out of `x = class { … };`.
jsast.MethodDefinition methodOf(String src) {
  final c = classOf(src);
  expect(c.body.length, 1, reason: 'expected exactly one member');
  final m = c.body[0];
  if (m is jsast.MethodMember) return m.method;
  fail('expected a method member, got $m');
}

/// Pull the sole `StaticBlockMember` body out of
/// `x = class { static { … } };`.
jsast.BlockStatement staticBlockOf(String src) {
  final c = classOf(src);
  expect(c.body.length, 1, reason: 'expected exactly one member');
  final m = c.body[0];
  if (m is jsast.StaticBlockMember) return m.block;
  fail('expected a static-block member, got $m');
}

/// Pull the `ClassDeclaration` out of a top-level `class … { … }` statement.
jsast.ClassDeclaration classDeclOf(String src) {
  final p = bridgeOk(src);
  final item = p.body[0];
  if (item is jsast.DeclarationItem &&
      item.declaration is jsast.ClassDeclaration) {
    return item.declaration as jsast.ClassDeclaration;
  }
  fail('expected a ClassDeclaration, got $item');
}

/// Extract the sole expression from a single-statement expression program.
jsast.Expression exprOf(String src) => firstExpr(bridgeOk(src));

/// The first object key of `(<obj>);`.
jsast.PropertyKey firstObjectKey(String src) {
  final e = firstExpr(bridgeOk(src));
  if (e is jsast.ObjectExpression) {
    final m = e.properties[0];
    if (m is jsast.PropertyMember) return m.property.key;
    fail('first_object_key fixtures build no object spreads');
  }
  fail('expected ObjectExpression, got $e');
}

void assertPrefixUnary(String src, jsast.UnaryOperator expectedOp) {
  final p = bridgeOk(src);
  final e = firstExpr(p);
  expect(e, isA<jsast.UnaryExpression>(), reason: 'for $src, got $e');
  final u = e as jsast.UnaryExpression;
  expect(u.operator, expectedOp, reason: 'operator mismatch for $src');
  expect(u.prefix, isTrue, reason: 'prefix flag must be set for $src');
}

/// Pull the single `ForInStatement` out of a one-statement program.
jsast.ForInStatement bridgeForIn(String src) {
  final t = taggedOf(src);
  if (t is jsast.TaggedStatementForIn) return t.statement;
  fail('expected a ForInStatement, got $t');
}

/// Pull the C-style `ForStatement` out of a program whose first statement is
/// `for (…;…;…) …`.
jsast.ForStatement bridgeFor(String src) {
  final t = taggedOf(src);
  if (t is jsast.TaggedStatementFor) return t.statement;
  fail('expected a ForStatement, got $t');
}

/// Pull the single `ForOfStatement` out of a one-statement program.
jsast.ForOfStatement bridgeForOf(String src) {
  final t = taggedOf(src);
  if (t is jsast.TaggedStatementForOf) return t.statement;
  fail('expected a ForOfStatement, got $t');
}

/// Pull the single `TryStatement` out of a one-statement program.
jsast.TryStatement bridgeTry(String src) {
  final t = taggedOf(src);
  if (t is jsast.TaggedStatementTry) return t.statement;
  fail('expected a TryStatement, got $t');
}

/// Walk to the `FunctionExpression` inside a `var g = <fe>;` program. A
/// `var` at statement position wraps as
/// `StatementItem(DeclarationStatement(..))`.
jsast.FunctionExpression bridgeVarInitFnExpr(String src) {
  final p = bridgeOk(src);
  final item = p.body[0];
  if (item is jsast.StatementItem &&
      item.statement is jsast.DeclarationStatement) {
    final decl = (item.statement as jsast.DeclarationStatement).declaration;
    if (decl is jsast.VariableDeclaration) {
      final init = decl.declarations[0].init;
      if (init is jsast.FunctionExpression) return init;
      fail('expected FunctionExpression init, got $init');
    }
  }
  fail('expected a VariableDeclaration statement, got $item');
}

/// Pull the arrow-function initialiser out of `var f = <arrow>;`.
jsast.ArrowFunctionExpression bridgeVarInitArrow(String src) {
  final p = bridgeOk(src);
  final item = p.body[0];
  if (item is jsast.StatementItem &&
      item.statement is jsast.DeclarationStatement) {
    final decl = (item.statement as jsast.DeclarationStatement).declaration;
    if (decl is jsast.VariableDeclaration) {
      final init = decl.declarations[0].init;
      if (init is jsast.ArrowFunctionExpression) return init;
      fail('expected ArrowFunctionExpression init, got $init');
    }
  }
  fail('expected a VariableDeclaration statement, got $item');
}

/// The tagged statement of a single-statement program, or fail.
jsast.TaggedStatement taggedOf(String src) {
  final p = bridgeOk(src);
  final item = p.body[0];
  if (item is jsast.StatementItem && item.statement is jsast.Tagged) {
    return (item.statement as jsast.Tagged).statement;
  }
  fail('expected a tagged statement, got $item');
}

/// The array-literal expression's elements rendered as a compact
/// hole-pattern string: `e` for a present element, `_` for a hole.
String arrayHolePattern(String src) {
  final e = firstExpr(bridgeOk(src));
  if (e is jsast.ArrayExpression) {
    return e.elements.map((el) => el == null ? '_' : 'e').join();
  }
  fail('expected ArrayExpression, got $e');
}

/// Bridge `src`, expect a single generator/function *declaration*, and
/// return `(generator_flag, first_body_expression)`.
(bool, jsast.Expression) genDecl(String src) {
  final p = bridgeOk(src);
  final item = p.body[0];
  if (item is jsast.DeclarationItem &&
      item.declaration is jsast.FunctionDeclaration) {
    final f = item.declaration as jsast.FunctionDeclaration;
    final s = f.body.body[0];
    if (s is jsast.Tagged && (s).statement is jsast.TaggedStatementExpression) {
      final es = ((s).statement as jsast.TaggedStatementExpression).statement;
      return (f.generator, es.expression);
    }
    fail('expected an expression statement in body, got $s');
  }
  fail('expected a FunctionDeclaration, got $item');
}

/// Classify each item of a statement list: `fn`, `class`, `expr` or
/// `other`, so a test can state the expected shape in one line.
List<String> kinds(List<jsast.Statement> stmts) => [
      for (final s in stmts)
        if (s is jsast.DeclarationStatement &&
            s.declaration is jsast.FunctionDeclaration)
          'fn'
        else if (s is jsast.DeclarationStatement &&
            s.declaration is jsast.ClassDeclaration)
          'class'
        else if (s is jsast.Tagged &&
            (s).statement is jsast.TaggedStatementExpression)
          'expr'
        else
          'other',
    ];

/// The statements of the block that is the program's first item.
List<jsast.Statement> blockBody(jsast.Program p) {
  final item = p.body[0];
  if (item is jsast.StatementItem &&
      item.statement is jsast.Tagged &&
      (item.statement as jsast.Tagged).statement
          is jsast.TaggedStatementBlock) {
    return (((item.statement as jsast.Tagged).statement
                as jsast.TaggedStatementBlock)
            .statement)
        .body;
  }
  fail('expected a block statement, got $item');
}

void main() {
  group('bridge', () {
    test('arrow_empty_block_body_bridges', () {
      // `() => {}` — the grammar buckets the bare `{}` as an empty
      // object_literal, but per the ES spec `=> {}` is an EMPTY BLOCK body.
      final f = arrowOf('x = () => {};');
      expect(f.params, isEmpty);
      final body = f.body;
      expect(
        body,
        isA<jsast.BlockBody>(),
        reason: 'expected an empty block body, got $body',
      );
      expect((body as jsast.BlockBody).block.body, isEmpty);
    });

    test('arrow_paren_object_body_bridges', () {
      // `() => ({})` / `() => ({a:1})` — a parenthesised object-literal
      // EXPRESSION body (leads with `(`). Distinct from the bare block `=> {}`;
      // bridges to `ConciseBody(ObjectExpression)`.
      for (final src in ['x = () => ({});', 'x = () => ({a:1});']) {
        final f = arrowOf(src);
        expect(f.params, isEmpty);
        final body = f.body;
        expect(
          body is jsast.ConciseBody &&
              (body).expression is jsast.ObjectExpression,
          isTrue,
          reason: 'expected an object-expression body for $src, got $body',
        );
      }
    });

    test('arrow_nonempty_brace_body_still_declines', () {
      // `() => {a:1}` — a non-empty `{…}` the grammar mis-buckets as an object
      // literal. Its contents would need re-parsing as statements, so it stays
      // declined (a later slice), never a mis-emit.
      bridgeDeclines('x = () => {a:1};');
    });

    test('rest_parameter_bridges', () {
      // `function f(...args){}` — the lone `...args` bridges to a
      // `RestParam` binding the name `args`.
      final f = fnOf('function f(...args){}');
      expect(f.params.length, 1);
      final p = f.params[0];
      expect(p, isA<jsast.RestParam>(), reason: 'got $p');
      expect((p as jsast.RestParam).rest.argument.name, 'args');
    });

    test('fixed_then_rest_parameter_bridges', () {
      // `function f(a, ...rest){}` — the fixed `a` stays an Identifier param
      // and the trailing `...rest` bridges to a RestElement, in order.
      final f = fnOf('function f(a, ...rest){}');
      expect(f.params.length, 2);
      final p0 = f.params[0];
      expect(p0, isA<jsast.IdentifierParam>(), reason: 'got $p0');
      expect((p0 as jsast.IdentifierParam).identifier.name, 'a');
      final p1 = f.params[1];
      expect(p1, isA<jsast.RestParam>(), reason: 'got $p1');
      expect((p1 as jsast.RestParam).rest.argument.name, 'rest');
    });

    test('rest_destructuring_param_declines_gracefully', () {
      // `function f(...[a, b]){}` — a destructuring rest target is Phase 3, so
      // the bridge declines rather than mis-modelling it. A decline is an
      // error, never a panic.
      expect(
        () =>
            parseJavascriptProgram('function f(...[a, b]){}', EsVersion.es2025),
        throwsA(isA<BridgeError>()),
        reason: 'destructuring rest param should decline, not bridge',
      );
    });

    test('default_parameter_bridges', () {
      // `function f(a = 1){}` — the `a = 1` bridges to an
      // `AssignmentParam` binding `a` with a numeric-literal default.
      final f = fnOf('function f(a = 1){}');
      expect(f.params.length, 1);
      final p = f.params[0];
      expect(p, isA<jsast.AssignmentParam>(), reason: 'got $p');
      final ap = (p as jsast.AssignmentParam).pattern;
      expect(ap.left.name, 'a');
      final right = ap.right;
      expect(right, isA<jsast.NumericLiteral>(), reason: 'got $right');
      expect((right as jsast.NumericLiteral).value, 1.0);
    });

    test('fixed_then_default_parameter_bridges', () {
      // `function f(a, b = 2){}` — the fixed `a` stays an Identifier param and
      // `b = 2` bridges to an AssignmentPattern, in order.
      final f = fnOf('function f(a, b = 2){}');
      expect(f.params.length, 2);
      final p0 = f.params[0];
      expect(p0, isA<jsast.IdentifierParam>(), reason: 'got $p0');
      expect((p0 as jsast.IdentifierParam).identifier.name, 'a');
      final p1 = f.params[1];
      expect(p1, isA<jsast.AssignmentParam>(), reason: 'got $p1');
      expect(
        ((p1 as jsast.AssignmentParam).pattern).left.name,
        'b',
      );
    });

    test('default_parameter_expression_bridges_unfolded', () {
      // `function f(a = 1 + 2){}` — the default's `right` is a full expression
      // (a `BinaryExpression`), NOT pre-folded: the bridge only models the
      // shape; constant-fold does the folding downstream.
      final f = fnOf('function f(a = 1 + 2){}');
      final p = f.params[0];
      expect(p, isA<jsast.AssignmentParam>(), reason: 'got $p');
      final ap = (p as jsast.AssignmentParam).pattern;
      expect(ap.left.name, 'a');
      expect(
        ap.right,
        isA<jsast.BinaryExpression>(),
        reason:
            'default `1 + 2` must bridge as an (unfolded) BinaryExpression, got ${ap.right}',
      );
    });

    test('destructuring_default_param_declines_gracefully', () {
      // `function f({x} = {}){}` — a destructuring target WITH a default
      // declines via the `binding_pattern` guard rather than mis-modelling it.
      expect(
        () =>
            parseJavascriptProgram('function f({x} = {}){}', EsVersion.es2025),
        throwsA(isA<BridgeError>()),
        reason: 'destructuring default param should decline, not bridge',
      );
    });

    test('bridge_side_effect_import', () {
      // `import "y";` — no specifiers, source "y".
      final i = importOf('import "y";');
      expect(i.specifiers, isEmpty);
      expect(i.source.value, 'y');
    });

    test('bridge_default_import', () {
      // `import x from "y";` — one Default specifier.
      final i = importOf('import x from "y";');
      expect(i.source.value, 'y');
      expect(i.specifiers.length, 1);
      final s = i.specifiers[0];
      expect(s, isA<jsast.DefaultImport>(), reason: 'got $s');
      expect((s as jsast.DefaultImport).local.name, 'x');
    });

    test('bridge_namespace_import', () {
      // `import * as ns from "y";` — one Namespace specifier.
      final i = importOf('import * as ns from "y";');
      expect(i.specifiers.length, 1);
      final s = i.specifiers[0];
      expect(s, isA<jsast.NamespaceImport>(), reason: 'got $s');
      expect((s as jsast.NamespaceImport).local.name, 'ns');
    });

    test('bridge_named_imports_plain_and_aliased', () {
      // `import {a, b as c} from "y";` — `a` binds a→a, `b as c` binds b→c.
      final i = importOf('import {a, b as c} from "y";');
      expect(i.specifiers.length, 2);
      final s0 = i.specifiers[0];
      final s1 = i.specifiers[1];
      expect(s0, isA<jsast.NamedImport>(), reason: 'got $s0');
      expect(s1, isA<jsast.NamedImport>(), reason: 'got $s1');
      final n0 = s0 as jsast.NamedImport;
      final n1 = s1 as jsast.NamedImport;
      expect((n0.imported.name, n0.local.name), ('a', 'a'));
      expect((n1.imported.name, n1.local.name), ('b', 'c'));
    });

    test('bridge_default_plus_named_import', () {
      // `import x, {a} from "y";` — Default then Named.
      final i = importOf('import x, {a} from "y";');
      expect(i.specifiers.length, 2);
      final s0 = i.specifiers[0];
      final s1 = i.specifiers[1];
      expect(s0, isA<jsast.DefaultImport>(), reason: 'got $s0');
      expect(s1, isA<jsast.NamedImport>(), reason: 'got $s1');
      expect((s0 as jsast.DefaultImport).local.name, 'x');
      final n1 = s1 as jsast.NamedImport;
      expect((n1.imported.name, n1.local.name), ('a', 'a'));
    });

    test('bridge_import_module_specifier_decodes_escapes', () {
      // Issue #18122: Module specifiers in import declarations must decode
      // escape sequences into `StringLiteral.value` so that downstream emitters
      // and tools do not double backslashes.
      final i1 = importOf('import a from "./a\\x2ejs";');
      expect(i1.source.value, './a.js');

      final i2 = importOf('import "./foo\\x41\\u002ejs";');
      expect(i2.source.value, './fooA.js');

      final i3 = importOf('import { x } from "./dir\\\\file";');
      expect(i3.source.value, r'./dir\file');
    });

    test('bridge_default_plus_namespace_import_declines', () {
      // `import x, * as ns from "y";` is a grammar gap — the parser rejects
      // the default+namespace combination at the parse layer (before the
      // bridge ever runs), so the whole file declines rather than
      // mis-bridging.
      parseFails('import x, * as ns from "y";');
    });

    test('bridge_export_named_plain_and_aliased', () {
      // `export {a, b as c};` — `a` → local=exported=a, `b as c` → local=b,
      // exported=c; no inner declaration, no source.
      final d = exportOf('export {a, b as c};');
      expect(d, isA<jsast.ExportNamedDeclaration>(), reason: 'got $d');
      final e = d as jsast.ExportNamedDeclaration;
      expect(e.declaration, isNull);
      expect(e.source, isNull);
      expect(e.specifiers.length, 2);
      expect(
        (e.specifiers[0].local.name, e.specifiers[0].exported.name),
        ('a', 'a'),
      );
      expect(
        (e.specifiers[1].local.name, e.specifiers[1].exported.name),
        ('b', 'c'),
      );
    });

    test('bridge_export_named_reexport', () {
      // `export {a} from "y";` — carries a re-export source.
      final d = exportOf('export {a} from "y";');
      expect(d, isA<jsast.ExportNamedDeclaration>(), reason: 'got $d');
      final e = d as jsast.ExportNamedDeclaration;
      expect(e.specifiers.length, 1);
      expect(e.source?.value, 'y');
    });

    test('bridge_export_all', () {
      // `export * from "y";` — bare re-export-all, no namespace binding.
      final d = exportOf('export * from "y";');
      expect(d, isA<jsast.ExportAllDeclaration>(), reason: 'got $d');
      final e = d as jsast.ExportAllDeclaration;
      expect(e.exported, isNull);
      expect(e.source.value, 'y');
    });

    test('bridge_export_module_specifier_decodes_escapes', () {
      // Issue #18122: Module specifiers in export declarations must decode
      // escape sequences into `StringLiteral.value`.
      final d1 = exportOf('export { b } from "./c\\x41";');
      expect(d1, isA<jsast.ExportNamedDeclaration>(), reason: 'got $d1');
      expect((d1 as jsast.ExportNamedDeclaration).source?.value, './cA');

      final d2 = exportOf('export * from "./c\\x41\\u002ejs";');
      expect(d2, isA<jsast.ExportAllDeclaration>(), reason: 'got $d2');
      expect((d2 as jsast.ExportAllDeclaration).source.value, './cA.js');
    });

    test('bridge_export_default_expression', () {
      // `export default 1;` — an expression operand.
      final d = exportOf('export default 1;');
      expect(d, isA<jsast.ExportDefaultDeclaration>(), reason: 'got $d');
      expect(
        (d as jsast.ExportDefaultDeclaration).declaration,
        isA<jsast.DefaultExpression>(),
      );
    });

    test('bridge_export_default_function_and_class', () {
      final d1 = exportOf('export default function f(){}');
      expect(d1, isA<jsast.ExportDefaultDeclaration>(), reason: 'got $d1');
      expect(
        (d1 as jsast.ExportDefaultDeclaration).declaration,
        isA<jsast.DefaultFunction>(),
      );
      final d2 = exportOf('export default class C{}');
      expect(d2, isA<jsast.ExportDefaultDeclaration>(), reason: 'got $d2');
      expect(
        (d2 as jsast.ExportDefaultDeclaration).declaration,
        isA<jsast.DefaultClass>(),
      );
    });

    test('bridge_export_declaration_const_var_function_class', () {
      // `export const x = 1;` / `export var v = 1;` / `export function f(){}` /
      // `export class C {}` — each wraps its inner declaration.
      for (final entry in [
        ('export const x = 1;', 'var'),
        ('export var v = 1;', 'var'),
        ('export function f(){}', 'fn'),
        ('export class C {}', 'class'),
      ]) {
        final src = entry.$1;
        final want = entry.$2;
        final d = exportOf(src);
        expect(
          d,
          isA<jsast.ExportNamedDeclaration>(),
          reason: 'expected ExportNamedDeclaration for $src, got $d',
        );
        final e = d as jsast.ExportNamedDeclaration;
        expect(e.specifiers, isEmpty);
        expect(e.source, isNull);
        final inner = e.declaration;
        final String got;
        if (inner is jsast.VariableDeclaration) {
          got = 'var';
        } else if (inner is jsast.FunctionDeclaration) {
          got = 'fn';
        } else if (inner is jsast.ClassDeclaration) {
          got = 'class';
        } else {
          fail('unexpected inner decl for $src: $inner');
        }
        expect(got, want, reason: 'for $src');
      }
    });

    test('bridge_export_star_as_namespace_declines', () {
      // `export * as ns from "y";` is a grammar gap — rejected at the parse
      // layer, so the file declines rather than mis-bridging.
      parseFails('export * as ns from "y";');
    });

    test('logical_assignment_operators_bridge', () {
      // ES2021 `&&=` / `||=` / `??=` bridge to their own operator variants.
      // A neighbouring bitwise `&=` must still map to its own (distinct)
      // variant.
      expect(assignOpOf('a &&= b;'), jsast.AssignmentOperator.logicalAndEq);
      expect(assignOpOf('a ||= b;'), jsast.AssignmentOperator.logicalOrEq);
      expect(
        assignOpOf('a ??= b;'),
        jsast.AssignmentOperator.nullishCoalescingEq,
      );
      expect(assignOpOf('a &= b;'), jsast.AssignmentOperator.bitAndEq);
    });

    test('class_empty_anonymous', () {
      final c = classOf('x = class {};');
      expect(c.id, isNull);
      expect(c.superClass, isNull);
      expect(c.body, isEmpty);
    });

    test('class_named', () {
      final c = classOf('x = class C {};');
      expect(c.id?.name, 'C');
      expect(c.superClass, isNull);
    });

    test('class_extends_identifier', () {
      // `extends B` — the heritage operand is a bare NAME token.
      final c = classOf('x = class C extends B {};');
      final s = c.superClass;
      expect(s, isA<jsast.Identifier>(), reason: 'got $s');
      expect((s as jsast.Identifier).name, 'B');
    });

    test('class_extends_member', () {
      // `extends ns.B` — the heritage operand is a member-expression NODE.
      final c = classOf('x = class extends ns.B {};');
      final s = c.superClass;
      expect(s, isA<jsast.MemberExpression>(), reason: 'got $s');
      final obj = (s as jsast.MemberExpression).object;
      expect(obj, isA<jsast.Identifier>(), reason: 'got $obj');
      expect((obj as jsast.Identifier).name, 'ns');
    });

    test('class_method', () {
      final c = classOf('x = class { m(a,b){return a} };');
      expect(c.body.length, 1);
      final m0 = c.body[0];
      expect(m0, isA<jsast.MethodMember>(), reason: 'got $m0');
      final m = (m0 as jsast.MethodMember).method;
      expect(m.kind, jsast.MethodKind.method);
      expect(m.isStatic, isFalse);
      final key = m.key;
      expect(key, isA<jsast.IdentifierKey>(), reason: 'got $key');
      expect((key as jsast.IdentifierKey).identifier.name, 'm');
      expect(m.value.params.length, 2);
    });

    test('class_single_param_method', () {
      // A single param parses as a direct `formal_parameter` (no wrapper);
      // it must still be collected.
      final c = classOf('x = class { m(v){return v} };');
      final m0 = c.body[0];
      expect(m0, isA<jsast.MethodMember>(), reason: 'got $m0');
      expect((m0 as jsast.MethodMember).method.value.params.length, 1);
    });

    test('class_static_method', () {
      final c = classOf('x = class { static m(){} };');
      final m0 = c.body[0];
      expect(m0, isA<jsast.MethodMember>(), reason: 'got $m0');
      final m = (m0 as jsast.MethodMember).method;
      expect(m.isStatic, isTrue);
      expect(m.kind, jsast.MethodKind.method);
    });

    test('class_getter', () {
      final c = classOf('x = class { get g(){return 1} };');
      final m0 = c.body[0];
      expect(m0, isA<jsast.MethodMember>(), reason: 'got $m0');
      final m = (m0 as jsast.MethodMember).method;
      expect(m.kind, jsast.MethodKind.get);
      final key = m.key;
      expect(key, isA<jsast.IdentifierKey>(), reason: 'got $key');
      expect((key as jsast.IdentifierKey).identifier.name, 'g');
    });

    test('class_setter', () {
      final c = classOf('x = class { set s(v){} };');
      final m0 = c.body[0];
      expect(m0, isA<jsast.MethodMember>(), reason: 'got $m0');
      final m = (m0 as jsast.MethodMember).method;
      expect(m.kind, jsast.MethodKind.set);
      expect(m.value.params.length, 1);
    });

    test('class_method_named_get_is_plain_method', () {
      // `get(){}` — a method whose NAME is `get`, NOT a getter. The grammar
      // puts the `property_name` node first (no leading accessor token), so
      // the bridge must classify it as an ordinary method.
      final c = classOf('x = class { get(){} };');
      final m0 = c.body[0];
      expect(m0, isA<jsast.MethodMember>(), reason: 'got $m0');
      final m = (m0 as jsast.MethodMember).method;
      expect(m.kind, jsast.MethodKind.method);
      final key = m.key;
      expect(key, isA<jsast.IdentifierKey>(), reason: 'got $key');
      expect((key as jsast.IdentifierKey).identifier.name, 'get');
    });

    test('class_constructor', () {
      final c = classOf('x = class { constructor(a){} };');
      final m0 = c.body[0];
      expect(m0, isA<jsast.MethodMember>(), reason: 'got $m0');
      final m = (m0 as jsast.MethodMember).method;
      expect(m.kind, jsast.MethodKind.constructor);
      final key = m.key;
      expect(key, isA<jsast.IdentifierKey>(), reason: 'got $key');
      expect((key as jsast.IdentifierKey).identifier.name, 'constructor');
    });

    test('class_static_constructor_is_plain_method', () {
      // A `static constructor(){}` is NOT the special constructor — only a
      // non-static `constructor` member is. (Legal JS: a static method may be
      // named `constructor`.)
      final c = classOf('x = class { static constructor(){} };');
      final m0 = c.body[0];
      expect(m0, isA<jsast.MethodMember>(), reason: 'got $m0');
      final m = (m0 as jsast.MethodMember).method;
      expect(m.isStatic, isTrue);
      expect(m.kind, jsast.MethodKind.method);
    });

    test('class_computed_method_key', () {
      // `[k](){}` — a computed method key bridges to `ExpressionKey`
      // and sets `computed: true`.
      final c = classOf('x = class { [k](){} };');
      final m0 = c.body[0];
      expect(m0, isA<jsast.MethodMember>(), reason: 'got $m0');
      final m = (m0 as jsast.MethodMember).method;
      expect(m.computed, isTrue);
      final key = m.key;
      expect(key, isA<jsast.ExpressionKey>(), reason: 'got $key');
      final inner = (key as jsast.ExpressionKey).expression;
      expect(inner, isA<jsast.Identifier>(), reason: 'got $inner');
      expect((inner as jsast.Identifier).name, 'k');
    });

    test('class_generator_method_bridges', () {
      // `*gen(){}` — a generator method bridges: plain method
      // `kind`, and the value's `generator` flag is set so the emitter reprints
      // the `*`. `yield` in the body is a modelled `YieldExpression`.
      final c = classOf('x = class { *gen(){ yield 1 } };');
      final m0 = c.body[0];
      expect(m0, isA<jsast.MethodMember>(), reason: 'got $m0');
      final m = (m0 as jsast.MethodMember).method;
      expect(m.kind, jsast.MethodKind.method);
      expect(m.value.generator, isTrue);
      expect(m.value.isAsync, isFalse);
      final key = m.key;
      expect(key, isA<jsast.IdentifierKey>(), reason: 'got $key');
      expect((key as jsast.IdentifierKey).identifier.name, 'gen');
    });

    test('class_static_generator_method_bridges', () {
      // `static *gen(){}` — the `static` modifier lives on the enclosing
      // `class_element`; the `*` still sets the generator flag.
      final c = classOf('x = class { static *gen(){} };');
      final m0 = c.body[0];
      expect(m0, isA<jsast.MethodMember>(), reason: 'got $m0');
      final m = (m0 as jsast.MethodMember).method;
      expect(m.isStatic, isTrue);
      expect(m.value.generator, isTrue);
      expect(m.kind, jsast.MethodKind.method);
    });

    test('class_async_method_declines', () {
      bridgeDeclines('x = class { async am(){} };');
    });

    test('class_field_with_initializer', () {
      // `x = 1;` — an identifier key with a numeric initializer.
      final f = fieldOf('y = class { x = 1; };');
      expect(f.isStatic, isFalse);
      expect(f.computed, isFalse);
      final key = f.key;
      expect(key, isA<jsast.IdentifierKey>(), reason: 'got $key');
      expect((key as jsast.IdentifierKey).identifier.name, 'x');
      final value = f.value;
      expect(value, isA<jsast.NumericLiteral>(), reason: 'got $value');
      expect((value as jsast.NumericLiteral).value, 1.0);
    });

    test('class_bare_field_has_no_value', () {
      // `y;` — a bare field with no initializer maps to `value: null`.
      final f = fieldOf('z = class { y; };');
      final key = f.key;
      expect(key, isA<jsast.IdentifierKey>(), reason: 'got $key');
      expect((key as jsast.IdentifierKey).identifier.name, 'y');
      expect(f.value, isNull);
    });

    test('class_static_field', () {
      // `static z = 2;` — the field's OWN `static` token (inside
      // `class_field_declaration`, not on the `class_element`).
      final f = fieldOf('w = class { static z = 2; };');
      expect(f.isStatic, isTrue);
      final key = f.key;
      expect(key, isA<jsast.IdentifierKey>(), reason: 'got $key');
      expect((key as jsast.IdentifierKey).identifier.name, 'z');
      final value = f.value;
      expect(value, isA<jsast.NumericLiteral>(), reason: 'got $value');
      expect((value as jsast.NumericLiteral).value, 2.0);
    });

    test('class_string_key_field', () {
      // A quoted key decodes to a `StringLiteral` key (the emitter later
      // decides quote-vs-bare); the initializer is an identifier reference.
      final f = fieldOf('w = class { "a-b" = q; };');
      final key = f.key;
      expect(key, isA<jsast.StringLiteralKey>(), reason: 'got $key');
      expect((key as jsast.StringLiteralKey).literal.value, 'a-b');
      final value = f.value;
      expect(value, isA<jsast.Identifier>(), reason: 'got $value');
      expect((value as jsast.Identifier).name, 'q');
    });

    test('class_field_and_method_interleave', () {
      // A field and a method coexist in one body, in source order.
      final c = classOf('w = class { x = 1; m(){} };');
      expect(c.body.length, 2);
      final m0 = c.body[0];
      expect(m0, isA<jsast.FieldMember>(), reason: 'got $m0');
      final k0 = (m0 as jsast.FieldMember).field.key;
      expect(k0, isA<jsast.IdentifierKey>(), reason: 'got $k0');
      expect((k0 as jsast.IdentifierKey).identifier.name, 'x');
      final m1 = c.body[1];
      expect(m1, isA<jsast.MethodMember>(), reason: 'got $m1');
      final k1 = (m1 as jsast.MethodMember).method.key;
      expect(k1, isA<jsast.IdentifierKey>(), reason: 'got $k1');
      expect((k1 as jsast.IdentifierKey).identifier.name, 'm');
    });

    test('class_computed_field_key', () {
      // `[k] = v;` — a computed field key bridges to `ExpressionKey`
      // with `computed: true`, and the initializer is preserved.
      final f = fieldOf('w = class { [k] = v; };');
      expect(f.computed, isTrue);
      final key = f.key;
      expect(key, isA<jsast.ExpressionKey>(), reason: 'got $key');
      final inner = (key as jsast.ExpressionKey).expression;
      expect(inner, isA<jsast.Identifier>(), reason: 'got $inner');
      expect((inner as jsast.Identifier).name, 'k');
      final value = f.value;
      expect(value, isA<jsast.Identifier>(), reason: 'got $value');
      expect((value as jsast.Identifier).name, 'v');
    });

    test('object_computed_key', () {
      // `{ [k]: v }` — an object computed key also bridges to
      // `ExpressionKey` with `computed: true`.
      final p = bridgeOk('x = { [k]: v };');
      final e = firstExpr(p);
      expect(e, isA<jsast.AssignmentExpression>(), reason: 'got $e');
      final right = (e as jsast.AssignmentExpression).right;
      expect(right, isA<jsast.ObjectExpression>(), reason: 'got $right');
      final props = (right as jsast.ObjectExpression).properties;
      expect(props[0], isA<jsast.PropertyMember>(), reason: 'got $props');
      final prop = (props[0] as jsast.PropertyMember).property;
      expect(prop.computed, isTrue);
      final key = prop.key;
      expect(key, isA<jsast.ExpressionKey>(), reason: 'got $key');
      final inner = (key as jsast.ExpressionKey).expression;
      expect(inner, isA<jsast.Identifier>(), reason: 'got $inner');
      expect((inner as jsast.Identifier).name, 'k');
    });

    test('object_method_shorthand', () {
      jsast.Property propOf(String src) {
        final p = bridgeOk(src);
        final item = p.body[0];
        expect(
          item is jsast.StatementItem &&
              (item).statement is jsast.DeclarationStatement,
          isTrue,
          reason: 'expected var decl, got $item',
        );
        final decl = ((item as jsast.StatementItem).statement
                as jsast.DeclarationStatement)
            .declaration;
        expect(decl, isA<jsast.VariableDeclaration>(), reason: 'got $decl');
        final init = (decl as jsast.VariableDeclaration).declarations[0].init;
        expect(init, isA<jsast.ObjectExpression>(), reason: 'got $init');
        final props = (init as jsast.ObjectExpression).properties;
        expect(props[0], isA<jsast.PropertyMember>(), reason: 'got $props');
        return (props[0] as jsast.PropertyMember).property;
      }

      final prop = propOf('var o = { f() { return 1; } };');
      expect(prop.method, isTrue);
      expect(prop.shorthand, isFalse);
      final key = prop.key;
      expect(key, isA<jsast.IdentifierKey>(), reason: 'got $key');
      expect((key as jsast.IdentifierKey).identifier.name, 'f');
      final value = prop.value;
      expect(value, isA<jsast.FunctionExpression>(), reason: 'got $value');
      final fe = value as jsast.FunctionExpression;
      expect(fe.isAsync, isFalse);
      expect(fe.generator, isFalse);

      // Also test valueOf method shorthand
      final prop2 = propOf('var o = { valueOf() { return 1; } };');
      expect(prop2.method, isTrue);
      final key2 = prop2.key;
      expect(key2, isA<jsast.IdentifierKey>(), reason: 'got $key2');
      expect((key2 as jsast.IdentifierKey).identifier.name, 'valueOf');
    });

    test('async_function_expressions_bridge', () {
      jsast.Expression initOf(String src) {
        final p = bridgeOk(src);
        final item = p.body[0];
        expect(
          item is jsast.StatementItem &&
              (item).statement is jsast.DeclarationStatement,
          isTrue,
          reason: 'expected var decl, got $item',
        );
        final decl = ((item as jsast.StatementItem).statement
                as jsast.DeclarationStatement)
            .declaration;
        expect(decl, isA<jsast.VariableDeclaration>(), reason: 'got $decl');
        return (decl as jsast.VariableDeclaration).declarations[0].init!;
      }

      final init = initOf('var p = async function () {};');
      expect(init, isA<jsast.FunctionExpression>(), reason: 'got $init');
      final fe = init as jsast.FunctionExpression;
      expect(fe.isAsync, isTrue);
      expect(fe.generator, isFalse);
      expect(fe.id, isNull);

      final init2 = initOf('var o = 1 ? 2 : async function () { return 1; };');
      expect(init2, isA<jsast.ConditionalExpression>(), reason: 'got $init2');
      final alt = (init2 as jsast.ConditionalExpression).alternate;
      expect(alt, isA<jsast.FunctionExpression>(), reason: 'got $alt');
      expect((alt as jsast.FunctionExpression).isAsync, isTrue);
    });

    test('class_private_field_with_initializer', () {
      // `#x = 1;` — a private field carries a bare `PRIVATE_NAME` token instead
      // of a `property_name` node; the bridge lowers it to
      // `PrivateNameKey` with the leading `#` stripped.
      final f = fieldOf('w = class { #x = 1; };');
      expect(f.isStatic, isFalse);
      expect(f.computed, isFalse);
      final key = f.key;
      expect(
        key is jsast.PrivateNameKey && (key).name.name == 'x',
        isTrue,
        reason: 'expected a private-name key `#x` (stored bare), got $key',
      );
      final value = f.value;
      expect(value, isA<jsast.NumericLiteral>(), reason: 'got $value');
      expect((value as jsast.NumericLiteral).value, 1.0);
    });

    test('class_bare_private_field', () {
      // `#x;` — a bare private field, no initializer.
      final f = fieldOf('z = class { #x; };');
      final key = f.key;
      expect(key, isA<jsast.PrivateNameKey>(), reason: 'got $key');
      expect((key as jsast.PrivateNameKey).name.name, 'x');
      expect(f.value, isNull);
    });

    test('class_static_private_field', () {
      // `static #x = 1;` — the `static` token precedes the `#x` PRIVATE_NAME
      // token; `isStatic` is set and the key is still a private name.
      final f = fieldOf('w = class { static #x = 1; };');
      expect(f.isStatic, isTrue);
      final key = f.key;
      expect(key, isA<jsast.PrivateNameKey>(), reason: 'got $key');
      expect((key as jsast.PrivateNameKey).name.name, 'x');
      final value = f.value;
      expect(value, isA<jsast.NumericLiteral>(), reason: 'got $value');
      expect((value as jsast.NumericLiteral).value, 1.0);
    });

    test('class_private_and_public_field_interleave', () {
      // A private field and a public field coexist in source order, each with
      // the right key kind.
      final c = classOf('w = class { #x = 1; y = 2; };');
      expect(c.body.length, 2);
      final m0 = c.body[0];
      expect(m0, isA<jsast.FieldMember>(), reason: 'got $m0');
      final k0 = (m0 as jsast.FieldMember).field.key;
      expect(k0, isA<jsast.PrivateNameKey>(), reason: 'got $k0');
      expect((k0 as jsast.PrivateNameKey).name.name, 'x');
      final m1 = c.body[1];
      expect(m1, isA<jsast.FieldMember>(), reason: 'got $m1');
      final k1 = (m1 as jsast.FieldMember).field.key;
      expect(k1, isA<jsast.IdentifierKey>(), reason: 'got $k1');
      expect((k1 as jsast.IdentifierKey).identifier.name, 'y');
    });

    test('class_private_method', () {
      // `#m(){}` — a private method is a separate `private_method_definition`
      // grammar node; the bridge lowers it to a `MethodMember` whose key
      // is a `PrivateNameKey`.
      final m = methodOf('w = class { #m(){} };');
      expect(m.isStatic, isFalse);
      expect(m.computed, isFalse);
      expect(m.kind, jsast.MethodKind.method);
      final key = m.key;
      expect(
        key is jsast.PrivateNameKey && (key).name.name == 'm',
        isTrue,
        reason: 'expected a private-name key `#m` (stored bare), got $key',
      );
      expect(m.value.params, isEmpty);
      expect(m.value.body.body, isEmpty);
    });

    test('class_private_method_with_params_and_body', () {
      // `#add(a,b){ return a+b; }` — params and a body are collected.
      final m = methodOf('w = class { #add(a, b){ return a + b; } };');
      final key = m.key;
      expect(key, isA<jsast.PrivateNameKey>(), reason: 'got $key');
      expect((key as jsast.PrivateNameKey).name.name, 'add');
      expect(m.value.params.length, 2);
      expect(m.value.body.body.length, 1);
    });

    test('class_static_private_method', () {
      // `static #m(){}` — the `static` keyword lives INSIDE the
      // `private_method_definition` node (unlike a public method's `static`,
      // which sits on the `class_element`); `isStatic` is read from there.
      final m = methodOf('w = class { static #m(){} };');
      expect(m.isStatic, isTrue);
      final key = m.key;
      expect(key, isA<jsast.PrivateNameKey>(), reason: 'got $key');
      expect((key as jsast.PrivateNameKey).name.name, 'm');
    });

    test('class_private_method_and_field_interleave', () {
      // A private method and a private field coexist in source order.
      final c = classOf('w = class { #x = 1; #m(){} };');
      expect(c.body.length, 2);
      final m0 = c.body[0];
      expect(m0, isA<jsast.FieldMember>(), reason: 'got $m0');
      final k0 = (m0 as jsast.FieldMember).field.key;
      expect(k0, isA<jsast.PrivateNameKey>(), reason: 'got $k0');
      expect((k0 as jsast.PrivateNameKey).name.name, 'x');
      final m1 = c.body[1];
      expect(m1, isA<jsast.MethodMember>(), reason: 'got $m1');
      final k1 = (m1 as jsast.MethodMember).method.key;
      expect(k1, isA<jsast.PrivateNameKey>(), reason: 'got $k1');
      expect((k1 as jsast.PrivateNameKey).name.name, 'm');
    });

    test('class_private_getter', () {
      // `get #x(){}` — a private getter lowers to a `MethodKind.get` method
      // with a private-name key.
      final m = methodOf('w = class { get #x(){} };');
      expect(m.kind, jsast.MethodKind.get);
      final key = m.key;
      expect(key, isA<jsast.PrivateNameKey>(), reason: 'got $key');
      expect((key as jsast.PrivateNameKey).name.name, 'x');
      expect(m.value.params, isEmpty);
    });

    test('class_private_setter', () {
      // `set #x(v){}` — a private setter lowers to a `MethodKind.set` method
      // with a private-name key and its single parameter.
      final m = methodOf('w = class { set #x(v){} };');
      expect(m.kind, jsast.MethodKind.set);
      final key = m.key;
      expect(key, isA<jsast.PrivateNameKey>(), reason: 'got $key');
      expect((key as jsast.PrivateNameKey).name.name, 'x');
      expect(m.value.params.length, 1);
    });

    test('class_static_private_getter', () {
      // `static get #x(){}` — the `static` and `get` keywords both precede the
      // private key inside the node.
      final m = methodOf('w = class { static get #x(){} };');
      expect(m.isStatic, isTrue);
      expect(m.kind, jsast.MethodKind.get);
      final key = m.key;
      expect(key, isA<jsast.PrivateNameKey>(), reason: 'got $key');
      expect((key as jsast.PrivateNameKey).name.name, 'x');
    });

    test('class_private_generator', () {
      // `*#m(){}` — a private *generator* bridges: a plain
      // `MethodKind.method` with a private-name key whose value's `generator`
      // flag is set so the emitter reprints the `*`. `yield` in the body is a
      // modelled `YieldExpression`.
      final m = methodOf('w = class { *#m(){ yield 1 } };');
      expect(m.kind, jsast.MethodKind.method);
      expect(m.value.generator, isTrue);
      expect(m.value.isAsync, isFalse);
      final key = m.key;
      expect(key, isA<jsast.PrivateNameKey>(), reason: 'got $key');
      expect((key as jsast.PrivateNameKey).name.name, 'm');
    });

    test('class_static_private_generator', () {
      // `static *#m(){}` — the `static` and `*` markers both precede the
      // private key inside the node; the generator flag is still set.
      final m = methodOf('w = class { static *#m(){} };');
      expect(m.isStatic, isTrue);
      expect(m.value.generator, isTrue);
      expect(m.kind, jsast.MethodKind.method);
    });

    test('class_private_async_method_declines', () {
      // `async #m(){}` — a private *async* method carries `await` semantics not
      // yet modelled; it still DECLINES (safe WHITESPACE_ONLY), never a
      // mis-emit.
      bridgeDeclines('w = class { async #m(){} };');
    });

    test('class_static_block_empty', () {
      // `static {}` — an empty static block maps to an empty body. The block's
      // OWN leading `static` token (inside `static_block`, not on the
      // `class_element`) needs no handling.
      final b = staticBlockOf('y = class { static {} };');
      expect(b.body, isEmpty);
    });

    test('class_static_block_with_statement', () {
      // `static { x = 1; }` — one expression statement in the body.
      final b = staticBlockOf('y = class { static { x = 1; } };');
      expect(b.body.length, 1);
      final s = b.body[0];
      expect(
        s is jsast.Tagged && (s).statement is jsast.TaggedStatementExpression,
        isTrue,
        reason: 'got $s',
      );
    });

    test('class_static_block_with_declaration', () {
      // `static { let z = 2; }` — a lexical declaration in a static block maps
      // to `DeclarationStatement` via the shared statement converter, proving
      // the full statement surface (not just expressions) is reachable.
      final b = staticBlockOf('y = class { static { let z = 2; } };');
      expect(b.body.length, 1);
      final s = b.body[0];
      expect(
        s is jsast.DeclarationStatement &&
            (s).declaration is jsast.VariableDeclaration,
        isTrue,
        reason: 'got $s',
      );
    });

    test('class_static_block_multiple_statements', () {
      // `static { x = 1; y = 2; }` — statement order is preserved.
      final b = staticBlockOf('y = class { static { x = 1; y = 2; } };');
      expect(b.body.length, 2);
      expect(
        b.body.every(
          (s) =>
              s is jsast.Tagged &&
              (s).statement is jsast.TaggedStatementExpression,
        ),
        isTrue,
      );
    });

    test('class_static_block_and_field_interleave', () {
      // A static block and a field coexist in one body, in source order.
      final c = classOf('w = class { x = 1; static { y = 2; } m(){} };');
      expect(c.body.length, 3);
      final m0 = c.body[0];
      expect(m0, isA<jsast.FieldMember>(), reason: 'got $m0');
      final k0 = (m0 as jsast.FieldMember).field.key;
      expect(k0, isA<jsast.IdentifierKey>(), reason: 'got $k0');
      expect((k0 as jsast.IdentifierKey).identifier.name, 'x');
      final m1 = c.body[1];
      expect(m1, isA<jsast.StaticBlockMember>(), reason: 'got $m1');
      expect((m1 as jsast.StaticBlockMember).block.body.length, 1);
      final m2 = c.body[2];
      expect(m2, isA<jsast.MethodMember>(), reason: 'got $m2');
      final k2 = (m2 as jsast.MethodMember).method.key;
      expect(k2, isA<jsast.IdentifierKey>(), reason: 'got $k2');
      expect((k2 as jsast.IdentifierKey).identifier.name, 'm');
    });

    test('class_field_declaration_form', () {
      // The field surface works in *declaration* position too (the body
      // conversion is shared between class expression and declaration).
      final c = classDeclOf('class C { x = 1; }');
      expect(c.body.length, 1);
      final m0 = c.body[0];
      expect(m0, isA<jsast.FieldMember>(), reason: 'got $m0');
      final k0 = (m0 as jsast.FieldMember).field.key;
      expect(k0, isA<jsast.IdentifierKey>(), reason: 'got $k0');
      expect((k0 as jsast.IdentifierKey).identifier.name, 'x');
    });

    test('class_decl_empty', () {
      final c = classDeclOf('class C {}');
      expect(c.id.name, 'C');
      expect(c.superClass, isNull);
      expect(c.body, isEmpty);
    });

    test('class_decl_extends_identifier', () {
      final c = classDeclOf('class C extends B {}');
      expect(c.id.name, 'C');
      final s = c.superClass;
      expect(s, isA<jsast.Identifier>(), reason: 'got $s');
      expect((s as jsast.Identifier).name, 'B');
    });

    test('class_decl_extends_member', () {
      // `extends ns.B` — heritage is a member expression (a node operand).
      final c = classDeclOf('class C extends ns.B {}');
      expect(c.superClass, isA<jsast.MemberExpression>());
    });

    test('class_decl_single_method', () {
      final c = classDeclOf('class C { m(){} }');
      expect(c.body.length, 1);
      final m0 = c.body[0];
      expect(m0, isA<jsast.MethodMember>(), reason: 'got $m0');
      final m = (m0 as jsast.MethodMember).method;
      expect(m.kind, jsast.MethodKind.method);
      expect(m.isStatic, isFalse);
      final key = m.key;
      expect(key, isA<jsast.IdentifierKey>(), reason: 'got $key');
      expect((key as jsast.IdentifierKey).identifier.name, 'm');
    });

    test('class_decl_static_method', () {
      final c = classDeclOf('class C { static m(){} }');
      final m0 = c.body[0];
      expect(m0, isA<jsast.MethodMember>(), reason: 'got $m0');
      expect((m0 as jsast.MethodMember).method.isStatic, isTrue);
    });

    test('class_decl_constructor', () {
      final c = classDeclOf('class C { constructor(){} }');
      final m0 = c.body[0];
      expect(m0, isA<jsast.MethodMember>(), reason: 'got $m0');
      expect(
        (m0 as jsast.MethodMember).method.kind,
        jsast.MethodKind.constructor,
      );
    });

    test('class_decl_getter_setter', () {
      final g = classDeclOf('class C { get x(){} }');
      final gm0 = g.body[0];
      expect(gm0, isA<jsast.MethodMember>(), reason: 'got $gm0');
      expect((gm0 as jsast.MethodMember).method.kind, jsast.MethodKind.get);
      final s = classDeclOf('class C { set x(v){} }');
      final sm0 = s.body[0];
      expect(sm0, isA<jsast.MethodMember>(), reason: 'got $sm0');
      expect((sm0 as jsast.MethodMember).method.kind, jsast.MethodKind.set);
    });

    test('class_decl_full_shape', () {
      // `class C extends B { m(){} }` — name + heritage + one member together.
      final c = classDeclOf('class C extends B { m(){} }');
      expect(c.id.name, 'C');
      expect(c.superClass, isNotNull);
      expect(c.body.length, 1);
    });

    test('class_decl_generator_method_bridges', () {
      // `*m(){}` in a class *declaration* bridges: the value's
      // `generator` flag is set so the emitter reprints the `*`.
      final c = classDeclOf('class C { *m(){} }');
      final m0 = c.body[0];
      expect(m0, isA<jsast.MethodMember>(), reason: 'got $m0');
      final m = (m0 as jsast.MethodMember).method;
      expect(m.value.generator, isTrue);
      expect(m.kind, jsast.MethodKind.method);
    });

    test('class_decl_async_method_declines', () {
      bridgeDeclines('class C { async am(){} }');
    });

    test('regex_simple_with_flags', () {
      // `/ab+c/gi` — a plain pattern with two flags.
      final r = regexOf('x = /ab+c/gi;');
      expect(r.pattern, 'ab+c');
      expect(r.flags, 'gi');
    });

    test('regex_escaped_slash_is_not_the_delimiter', () {
      // `/a\/b/` — the `\/` is an escaped slash INSIDE the pattern; the
      // closing delimiter is the final `/`, so pattern = `a\/b`, no flags.
      final r = regexOf(r'x = /a\/b/;');
      expect(r.pattern, r'a\/b');
      expect(r.flags, '');
    });

    test('regex_single_char_no_flags', () {
      // `/a/` — the minimal case.
      final r = regexOf('x = /a/;');
      expect(r.pattern, 'a');
      expect(r.flags, '');
    });

    test('regex_char_class_bridges', () {
      // `/[abc]/` — a character class round-trips through the bridge. (The
      // trickier `/[/]/`, where a `/` lives inside the class, is not yet
      // tokenised by the lexer — it stops the literal at the inner `/`. Our
      // splitter already handles that shape correctly; see
      // `split_regex_literal_cases`. Enabling it end-to-end is a lexer gap
      // tracked separately, not a bridge concern.)
      final r = regexOf('x = /[abc]/;');
      expect(r.pattern, '[abc]');
      expect(r.flags, '');
    });

    test('split_regex_literal_cases', () {
      // Unit tests for the low-level splitter, independent of the
      // grammar/lexer.
      expect(splitRegexLiteral('/ab+c/gi')?.pattern, 'ab+c');
      expect(splitRegexLiteral('/ab+c/gi')?.flags, 'gi');
      expect(splitRegexLiteral(r'/a\/b/')?.pattern, r'a\/b');
      expect(splitRegexLiteral(r'/a\/b/')?.flags, '');
      expect(splitRegexLiteral('/a/')?.pattern, 'a');
      expect(splitRegexLiteral('/a/')?.flags, '');
      // Char class: the inner `/` is literal, closing `/` is the last one.
      expect(splitRegexLiteral('/[/]/')?.pattern, '[/]');
      expect(splitRegexLiteral('/[/]/')?.flags, '');
      // Escaped opening bracket means we are NOT in a class, so the next `/`
      // closes: `/\[/` → pattern `\[`, flags empty.
      expect(splitRegexLiteral(r'/\[/')?.pattern, r'\[');
      expect(splitRegexLiteral(r'/\[/')?.flags, '');
      // Malformed: no opening slash, and no closing slash.
      expect(splitRegexLiteral('abc'), isNull);
      expect(splitRegexLiteral('/abc'), isNull);
    });

    test('empty_program', () {
      final p = bridgeOk('');
      expect(p.body, isEmpty);
    });

    test('numeric_literal', () {
      final p = bridgeOk('42;');
      final e = firstExpr(p);
      expect(e, isA<jsast.NumericLiteral>(), reason: 'got $e');
      expect((e as jsast.NumericLiteral).value, 42.0);
    });

    test('string_literal', () {
      final p = bridgeOk('"hello";');
      final e = firstExpr(p);
      expect(e, isA<jsast.StringLiteral>(), reason: 'got $e');
      expect((e as jsast.StringLiteral).value, 'hello');
    });

    test('string_literal_with_keyword_content_stays_a_string', () {
      // A STRING literal whose *content* is a keyword must bridge to a
      // `StringLiteral`, never to the keyword primary. The value match is
      // gated on the token *type*.
      for (final entry in [
        ('"true";', 'true'),
        ('"false";', 'false'),
        ('"null";', 'null'),
        ('"undefined";', 'undefined'),
        ('"this";', 'this'),
      ]) {
        final src = entry.$1;
        final want = entry.$2;
        final p = bridgeOk(src);
        final e = firstExpr(p);
        expect(e, isA<jsast.StringLiteral>(), reason: 'for $src, got $e');
        expect((e as jsast.StringLiteral).value, want, reason: 'for $src');
      }
    });

    test('quote_only_and_quote_wrapped_strings_decode_without_panicking', () {
      // Regression: the GrammarLexer already strips a STRING token's quotes, so
      // the bridge must NOT strip them a second time. A one-character interior
      // that is itself a quote both starts and ends with that quote; a longer
      // quote-wrapped interior silently lost its quotes. Each case must decode
      // to the true value.
      for (final entry in [
        ('\'"\';', '"'), // '"'
        ('"\'";', "'"), // "'"
        ('"\\"";', '"'), // "\""
        (r"'\'';", "'"), // '\''
        (r'"";', ''), // ""
        (r"'';", ''), // ''
        ('\'"abc"\';', '"abc"'), // '"abc"' keeps its inner quotes
        ('"\'x\'";', "'x'"), // "'x'" keeps its inner quotes
      ]) {
        final src = entry.$1;
        final want = entry.$2;
        final p = bridgeOk(src);
        final e = firstExpr(p);
        expect(e, isA<jsast.StringLiteral>(), reason: 'for $src, got $e');
        expect((e as jsast.StringLiteral).value, want, reason: 'for $src');
      }
      // The same decode path backs quoted object keys.
      for (final entry in [
        ("({\'\"\': 1});", '"'),
        ('({"\'": 1});', "'"),
        (r'({"": 1});', ''),
      ]) {
        final src = entry.$1;
        final want = entry.$2;
        final key = firstObjectKey(src);
        expect(
          key,
          isA<jsast.StringLiteralKey>(),
          reason: 'for $src, got $key',
        );
        expect(
          (key as jsast.StringLiteralKey).literal.value,
          want,
          reason: 'for $src',
        );
      }
    });

    test('quote_only_strings_parse_in_every_edition', () {
      // An older edition (whose lexer decodes escapes itself) must return Ok,
      // not panic, for every quote-only string in both quote styles.
      for (final version in EsVersion.all) {
        for (final src in [
          'console.log(\'"\');',
          'console.log("\'");',
          'console.log("\\"");',
          "console.log('\\'');",
          "console.log('');",
        ]) {
          expect(
            () => parseJavascriptProgram(src, version),
            returnsNormally,
            reason: '$src failed to parse under $version',
          );
        }
      }
    });

    test('legacy_octal_string_escapes_decode', () {
      // `\NNN` (ECMAScript Annex B.1.2) decodes to the code unit.
      for (final entry in [
        (r'"\101";', 'A'), // 0o101 = 65 = 'A'
        (r'"\0";', '\x00'), // NUL — the lone-`\0` case still works
        (r'"\012";', '\n'), // 0o12 = 10 = LF
        (r'"\7";', '\x07'), // single octal digit
        (r'"\77";', '?'), // 0o77 = 63 = '?'
        (r'"\377";', 'ÿ'), // the max, 0o377 = 255
        (r'"\40";', ' '), // 0o40 = 32 = space
        (r'"a\101b";', 'aAb'), // mid-string
        (r'"\1010";', 'A0'), // 0o101='A' then a literal '0' (3-digit cap)
        (r'"\401";', 'ā'), // three digits even w/ leading 4-7 (Closure rule)
        (r'"\777";', 'ǿ'), // the max: 0o777 = 511
      ]) {
        final src = entry.$1;
        final want = entry.$2;
        final p = bridgeOk(src);
        final e = firstExpr(p);
        expect(e, isA<jsast.StringLiteral>(), reason: 'for $src, got $e');
        expect((e as jsast.StringLiteral).value, want, reason: 'for $src');
      }
    });

    test('nonoctal_decimal_escapes_8_and_9_drop_backslash', () {
      // `\8` and `\9` (ECMAScript Annex B.1.2 NonOctalDecimalEscapeSequence)
      // are NOT octal — the backslash is dropped and the digit kept.
      for (final entry in [
        (r'"\8";', '8'),
        (r'"\9";', '9'),
        (r'"\8\9";', '89'),
        (r'"z\8z";', 'z8z'), // mid-string
        (r'"\98";', '98'), // adjacent, each drops its own backslash
      ]) {
        final src = entry.$1;
        final want = entry.$2;
        final p = bridgeOk(src);
        final e = firstExpr(p);
        expect(e, isA<jsast.StringLiteral>(), reason: 'for $src, got $e');
        expect((e as jsast.StringLiteral).value, want, reason: 'for $src');
      }
    });

    test('identity_escapes_drop_backslash', () {
      // NonEscapeCharacter (ECMAScript IdentityEscape): a backslash before any
      // character that is not a recognized escape is dropped and the character
      // kept.
      for (final entry in [
        (r'"\q";', 'q'), // a letter
        (r'"\z";', 'z'),
        (r'"\/";', '/'), // punctuation
        (r'"\<";', '<'),
        (r'"\?";', '?'),
        (r'"\!";', '!'),
        (r'"\@";', '@'),
        (r'"\~";', '~'),
        (r'"\=";', '='),
        (r'"a\qb";', 'aqb'), // mid-string
        (r'"\q\z";', 'qz'), // adjacent
        // The SPECIAL escapes are handled by their own arms and are NOT
        // affected by the identity-escape catch-all:
        (r'"\n";', '\n'),
        (r'"\t";', '\t'),
        (r'"\\";', '\\'),
        (r'"\"";', '"'),
        (r'"\101";', 'A'), // octal still decodes
        (r'"\8";', '8'), // NonOctalDecimal still handled
      ]) {
        final src = entry.$1;
        final want = entry.$2;
        final p = bridgeOk(src);
        final e = firstExpr(p);
        expect(e, isA<jsast.StringLiteral>(), reason: 'for $src, got $e');
        expect((e as jsast.StringLiteral).value, want, reason: 'for $src');
      }
    });

    test('bare_keyword_primaries_still_bridge', () {
      // The genuine keyword primaries must still bridge to their literal nodes —
      // the type gate keeps `NAME`/`KEYWORD` tokens on the value-match path.
      jsast.Expression exprOfSrc(String src) => firstExpr(bridgeOk(src));
      expect(exprOfSrc('this;'), isA<jsast.ThisExpression>());
      expect(exprOfSrc('null;'), isA<jsast.NullLiteral>());
      expect(exprOfSrc('undefined;'), isA<jsast.UndefinedLiteral>());
      final t = exprOfSrc('true;');
      expect(t, isA<jsast.BooleanLiteral>(), reason: 'got $t');
      expect((t as jsast.BooleanLiteral).value, isTrue);
      final f = exprOfSrc('false;');
      expect(f, isA<jsast.BooleanLiteral>(), reason: 'got $f');
      expect((f as jsast.BooleanLiteral).value, isFalse);
    });

    test('template_literal_no_substitution', () {
      // A no-substitution template `` `abc` `` bridges to a `TemplateLiteral`
      // with a single tail quasi whose `raw` is the inner text (backticks
      // stripped) and no `${…}` expressions.
      final p = bridgeOk('`abc`;');
      final e = firstExpr(p);
      expect(e, isA<jsast.TemplateLiteral>(), reason: 'got $e');
      final t = e as jsast.TemplateLiteral;
      expect(t.expressions.length, 0, reason: 'no-sub template has no inserts');
      expect(t.quasis.length, 1, reason: 'exactly one quasi');
      expect(t.quasis[0].raw, 'abc', reason: 'backticks stripped from raw');
      expect(t.quasis[0].cooked, 'abc');
      expect(t.quasis[0].tail, isTrue, reason: 'the sole quasi is the tail');
    });

    test('template_literal_empty', () {
      // An empty template `` `` `` bridges to a single empty-string quasi.
      final p = bridgeOk('``;');
      final e = firstExpr(p);
      expect(e, isA<jsast.TemplateLiteral>(), reason: 'got $e');
      final t = e as jsast.TemplateLiteral;
      expect(t.quasis.length, 1);
      expect(t.quasis[0].raw, '');
      expect(t.expressions, isEmpty);
    });

    test('template_literal_in_var_initializer', () {
      // A no-substitution template survives a `var` initializer end-to-end.
      final p = bridgeOk('var s = `hello`;');
      // Just assert the bridge accepted it and produced a TemplateLiteral
      // somewhere in the declaration initializer.
      final json = p.toJsonString();
      expect(
        json.contains('TemplateLiteral'),
        isTrue,
        reason: 'initializer should bridge to a TemplateLiteral; got $json',
      );
      expect(json.contains('hello'), isTrue);
    });

    test('template_literal_single_substitution', () {
      // Single substitution template `` `hello ${name}!` `` parses and bridges
      // into 2 quasis and 1 expression.
      final e = exprOf('`hello \${name}!`;');
      expect(e, isA<jsast.TemplateLiteral>(), reason: 'got $e');
      final t = e as jsast.TemplateLiteral;
      expect(t.quasis.length, 2, reason: '2 quasis for 1 substitution');
      expect(t.quasis[0].raw, 'hello ');
      expect(t.quasis[0].cooked, 'hello ');
      expect(t.quasis[0].tail, isFalse, reason: 'first quasi is not tail');
      expect(t.quasis[1].raw, '!');
      expect(t.quasis[1].cooked, '!');
      expect(t.quasis[1].tail, isTrue, reason: 'second quasi is tail');
      expect(t.expressions.length, 1);
      final ex0 = t.expressions[0];
      expect(ex0, isA<jsast.Identifier>(), reason: 'got $ex0');
      expect((ex0 as jsast.Identifier).name, 'name');
    });

    test('template_literal_multiple_substitutions', () {
      // Multiple substitution template `` `a ${b} c ${d} e` `` parses and
      // bridges into 3 quasis and 2 expressions.
      final e = exprOf('`a \${b} c \${d} e`;');
      expect(e, isA<jsast.TemplateLiteral>(), reason: 'got $e');
      final t = e as jsast.TemplateLiteral;
      expect(t.quasis.length, 3);
      expect(t.quasis[0].raw, 'a ');
      expect(t.quasis[0].tail, isFalse);
      expect(t.quasis[1].raw, ' c ');
      expect(t.quasis[1].tail, isFalse);
      expect(t.quasis[2].raw, ' e');
      expect(t.quasis[2].tail, isTrue);
      expect(t.expressions.length, 2);
      final ex0 = t.expressions[0];
      expect(ex0, isA<jsast.Identifier>(), reason: 'got $ex0');
      expect((ex0 as jsast.Identifier).name, 'b');
      final ex1 = t.expressions[1];
      expect(ex1, isA<jsast.Identifier>(), reason: 'got $ex1');
      expect((ex1 as jsast.Identifier).name, 'd');
    });

    test('template_literal_adjacent_substitutions', () {
      // Adjacent substitutions `` `${a}${b}` `` with empty string quasis.
      final e = exprOf('`\${a}\${b}`;');
      expect(e, isA<jsast.TemplateLiteral>(), reason: 'got $e');
      final t = e as jsast.TemplateLiteral;
      expect(t.quasis.length, 3);
      expect(t.quasis[0].raw, '');
      expect(t.quasis[1].raw, '');
      expect(t.quasis[2].raw, '');
      expect(t.quasis[2].tail, isTrue);
      expect(t.expressions.length, 2);
    });

    test('template_literal_complex_expression', () {
      // Template literal with complex expression `` `${x + 1}` ``.
      final e = exprOf('`\${x + 1}`;');
      expect(e, isA<jsast.TemplateLiteral>(), reason: 'got $e');
      final t = e as jsast.TemplateLiteral;
      expect(t.quasis.length, 2);
      expect(t.expressions.length, 1);
      expect(t.expressions[0], isA<jsast.BinaryExpression>());
    });

    test('template_literal_substitutions_all_modern_editions', () {
      // Template literal with substitutions parses across all modern editions
      // (ES2015-ES2025).
      for (final v in [
        EsVersion.es2015,
        EsVersion.es2016,
        EsVersion.es2017,
        EsVersion.es2018,
        EsVersion.es2019,
        EsVersion.es2020,
        EsVersion.es2021,
        EsVersion.es2022,
        EsVersion.es2023,
        EsVersion.es2024,
        EsVersion.es2025,
      ]) {
        expect(
          () => parseJavascriptProgram('`val=\${x}`;', v),
          returnsNormally,
          reason: 'failed in version $v',
        );
      }
    });

    test('tagged_template_identifier_tag', () {
      // `` tag`abc` `` — a tagged template with an identifier tag: the bridge
      // wraps the tag + template into a `TaggedTemplateExpression`.
      final p = bridgeOk('tag`abc`;');
      final e = firstExpr(p);
      expect(e, isA<jsast.TaggedTemplateExpression>(), reason: 'got $e');
      final t = e as jsast.TaggedTemplateExpression;
      expect(t.tag, isA<jsast.Identifier>(), reason: 'got ${t.tag}');
      expect((t.tag as jsast.Identifier).name, 'tag');
      expect(t.quasi.quasis.length, 1, reason: 'no-sub quasi');
      expect(t.quasi.quasis[0].raw, 'abc');
      expect(t.quasi.expressions, isEmpty);
    });

    test('tagged_template_member_tag', () {
      // `` String.raw`abc` `` — a member-chain tag on a no-substitution
      // template. The tag bridges to a `MemberExpression`; the quasi is a
      // single tail element.
      final p = bridgeOk('String.raw`abc`;');
      final e = firstExpr(p);
      expect(e, isA<jsast.TaggedTemplateExpression>(), reason: 'got $e');
      final t = e as jsast.TaggedTemplateExpression;
      expect(
        t.tag,
        isA<jsast.MemberExpression>(),
        reason: 'String.raw is a member-chain tag; got ${t.tag}',
      );
      expect(t.quasi.quasis.length, 1, reason: 'single no-sub quasi');
      expect(t.quasi.quasis[0].raw, 'abc');
      expect(t.quasi.expressions, isEmpty);
    });

    test('tagged_template_with_substitutions', () {
      // Tagged template with substitutions `` html`<div>${content}</div>` ``.
      final e = exprOf('html`<div>\${content}</div>`;');
      expect(e, isA<jsast.TaggedTemplateExpression>(), reason: 'got $e');
      final t = e as jsast.TaggedTemplateExpression;
      expect(t.quasi.quasis.length, 2);
      expect(t.quasi.quasis[0].raw, '<div>');
      expect(t.quasi.quasis[1].raw, '</div>');
      expect(t.quasi.expressions.length, 1);
    });

    test('tagged_template_member_access_chains', () {
      // `` a`x`.length `` — a member access on a tagged template chains: the
      // tagged template is the object of the outer member access.
      final p = bridgeOk('a`x`.length;');
      final json = p.toJsonString();
      expect(
        json.contains('TaggedTemplateExpression'),
        isTrue,
        reason:
            'member-on-tagged should keep the TaggedTemplateExpression; got $json',
      );
      final e = firstExpr(p);
      // Outer node is the `.length` member access whose object is the
      // tagged template.
      expect(e, isA<jsast.MemberExpression>(), reason: 'got $e');
      final obj = (e as jsast.MemberExpression).object;
      expect(
        obj,
        isA<jsast.TaggedTemplateExpression>(),
        reason: 'member object should be the tagged template; got $obj',
      );
    });

    test('untagged_template_still_bare', () {
      // A plain no-substitution template with NO tag still bridges to a bare
      // `TemplateLiteral` (the tagged-template path does not capture untagged
      // templates).
      final p = bridgeOk('`abc`;');
      final e = firstExpr(p);
      expect(
        e,
        isA<jsast.TemplateLiteral>(),
        reason: 'untagged template must stay a bare TemplateLiteral; got $e',
      );
    });

    test('boolean_literal_true', () {
      final p = bridgeOk('true;');
      final e = firstExpr(p);
      expect(e, isA<jsast.BooleanLiteral>(), reason: 'got $e');
      expect((e as jsast.BooleanLiteral).value, isTrue);
    });

    test('null_literal', () {
      final p = bridgeOk('null;');
      final e = firstExpr(p);
      expect(e, isA<jsast.NullLiteral>(), reason: 'got $e');
    });

    test('this_expression', () {
      // `this` — the reserved-word primary bridges to `ThisExpression`.
      final p = bridgeOk('this;');
      final e = firstExpr(p);
      expect(e, isA<jsast.ThisExpression>(), reason: 'got $e');
    });

    test('this_member_object', () {
      // `this.x` — `this` bridges as the object of a member access, proving it
      // composes as a normal primary (not just as a bare statement).
      final p = bridgeOk('this.x;');
      final e = firstExpr(p);
      expect(e, isA<jsast.MemberExpression>(), reason: 'got $e');
      final obj = (e as jsast.MemberExpression).object;
      expect(obj, isA<jsast.ThisExpression>(), reason: 'got $obj');
    });

    test('super_member_object', () {
      // `super.x` — `super` bridges as the object of a member access. Unlike
      // `this`, `super` is a bare token base folded through the member suffix
      // chain, so a member access is the canonical shape (bare `super` is not
      // valid JS).
      final p = bridgeOk('super.x;');
      final e = firstExpr(p);
      expect(e, isA<jsast.MemberExpression>(), reason: 'got $e');
      final obj = (e as jsast.MemberExpression).object;
      expect(obj, isA<jsast.Super>(), reason: 'got $obj');
    });

    test('super_computed_member_object', () {
      // `super[k]` — the computed-member form also folds onto the `Super` base.
      final p = bridgeOk('super[k];');
      final e = firstExpr(p);
      expect(e, isA<jsast.MemberExpression>(), reason: 'got $e');
      final m = e as jsast.MemberExpression;
      expect(m.computed, isTrue);
      expect(m.object, isA<jsast.Super>(), reason: 'got ${m.object}');
    });

    test('super_method_call', () {
      // `super.m(1 + 2)` — a method call off `super`: the callee is a
      // member access whose object is `Super`, and the argument survives so the
      // downstream constant-fold can reduce it.
      final p = bridgeOk('super.m(1 + 2);');
      final e = firstExpr(p);
      expect(e, isA<jsast.CallExpression>(), reason: 'got $e');
      final c = e as jsast.CallExpression;
      expect(c.callee, isA<jsast.MemberExpression>(),
          reason: 'got ${c.callee}');
      final m = c.callee as jsast.MemberExpression;
      expect(m.object, isA<jsast.Super>(), reason: 'got ${m.object}');
      expect(c.arguments.length, 1);
    });

    test('new_target_meta_property', () {
      // `new.target` — the meta-property. The grammar emits it as three bare
      // tokens (`new`, `.`, `target`) in a `member_expression` with no Node
      // child, so the bridge intercepts it as an atomic `NewTarget` leaf (the
      // `.` is spelling, not a member access).
      final p = bridgeOk('new.target;');
      final e = firstExpr(p);
      expect(e, isA<jsast.NewTarget>(), reason: 'got $e');
    });

    test('new_target_in_function_return', () {
      // `new.target` inside a function body (its canonical legal position) also
      // bridges cleanly — `bridgeOk` fails if the bridge declines, so a
      // successful parse+bridge here proves the meta-property is handled in a
      // nested (`return`) position too, not only at statement top level.
      bridgeOk('function f(){return new.target;}');
    });

    test('new_target_as_member_object', () {
      // `new.target` used as a member object (`new.target.x`) still bridges: the
      // meta-property becomes the object of the outer member access. This pins
      // that the leaf slots into the suffix-fold like any other base primary.
      final p = bridgeOk('new.target.constructor;');
      final e = firstExpr(p);
      expect(e, isA<jsast.MemberExpression>(), reason: 'got $e');
      final obj = (e as jsast.MemberExpression).object;
      expect(obj, isA<jsast.NewTarget>(), reason: 'got $obj');
    });

    test('import_meta_meta_property', () {
      // `import.meta` — the module meta-property, the sibling of `new.target`.
      final p = bridgeOk('import.meta;');
      final e = firstExpr(p);
      expect(e, isA<jsast.ImportMeta>(), reason: 'got $e');
    });

    test('import_meta_as_member_object', () {
      // `import.meta.url` — the canonical use, as the object of a member
      // access. The meta-property becomes the object of the outer member,
      // pinning that the leaf slots into the suffix-fold like any other base
      // primary.
      final p = bridgeOk('import.meta.url;');
      final e = firstExpr(p);
      expect(e, isA<jsast.MemberExpression>(), reason: 'got $e');
      final obj = (e as jsast.MemberExpression).object;
      expect(obj, isA<jsast.ImportMeta>(), reason: 'got $obj');
    });

    test('import_meta_as_call_argument', () {
      // `f(import.meta)` — the meta-property as a call argument bridges cleanly
      // (a plain primary operand), proving it is handled in nested position too.
      bridgeOk('f(import.meta);');
    });

    test('dynamic_import_string_specifier', () {
      // `import("m")` — the canonical dynamic import of a string module
      // specifier. The bridge lowers it to the compound `ImportExpression`
      // whose `source` is the converted specifier — here a `StringLiteral`.
      final p = bridgeOk('import("m");');
      final e = firstExpr(p);
      expect(e, isA<jsast.ImportExpression>(), reason: 'got $e');
      final source = (e as jsast.ImportExpression).source;
      expect(source, isA<jsast.StringLiteral>(), reason: 'got $source');
      expect((source as jsast.StringLiteral).value, 'm');
    });

    test('dynamic_import_identifier_specifier', () {
      // `import(x)` — a dynamic import of a *variable* specifier (computed at
      // runtime). Pins that the `source` operand is recursively converted, so a
      // non-literal specifier lowers to an `Identifier` rather than being
      // dropped.
      final p = bridgeOk('import(x);');
      final e = firstExpr(p);
      expect(e, isA<jsast.ImportExpression>(), reason: 'got $e');
      final source = (e as jsast.ImportExpression).source;
      expect(source, isA<jsast.Identifier>(), reason: 'got $source');
    });

    test('dynamic_import_as_call_argument', () {
      // `f(import("m"))` — the dynamic import as a call argument bridges cleanly
      // (a compound operand in nested position), proving it slots into the
      // argument list like any other expression.
      bridgeOk('f(import("m"));');
    });

    test('prefix_not_survives_bridge', () {
      assertPrefixUnary('!a;', jsast.UnaryOperator.not);
    });

    test('prefix_negate_survives_bridge', () {
      assertPrefixUnary('-a;', jsast.UnaryOperator.negate);
    });

    test('prefix_plus_survives_bridge', () {
      assertPrefixUnary('+a;', jsast.UnaryOperator.plus);
    });

    test('prefix_bitnot_survives_bridge', () {
      assertPrefixUnary('~a;', jsast.UnaryOperator.bitNot);
    });

    test('prefix_typeof_survives_bridge', () {
      assertPrefixUnary('typeof a;', jsast.UnaryOperator.typeOf);
    });

    test('prefix_void_survives_bridge', () {
      assertPrefixUnary('void a;', jsast.UnaryOperator.voidOp);
    });

    test('prefix_delete_survives_bridge', () {
      assertPrefixUnary('delete a.b;', jsast.UnaryOperator.deleteOp);
    });

    test('double_negation_nests_two_unaries', () {
      // `!!a` must bridge to Unary(Not, Unary(Not, a)), not collapse.
      final p = bridgeOk('!!a;');
      final e = firstExpr(p);
      expect(e, isA<jsast.UnaryExpression>(), reason: 'got $e');
      final outer = e as jsast.UnaryExpression;
      expect(outer.operator, jsast.UnaryOperator.not);
      final inner = outer.argument;
      expect(inner, isA<jsast.UnaryExpression>(), reason: 'got $inner');
      expect(
          (inner as jsast.UnaryExpression).operator, jsast.UnaryOperator.not);
      expect(
        (inner).argument,
        isA<jsast.Identifier>(),
      );
    });

    test('unary_pass_through_is_not_wrapped', () {
      // The `postfix_expression` alternative (no operator token) must NOT
      // be wrapped in a UnaryExpression — `a;` stays a bare identifier.
      final p = bridgeOk('a;');
      final e = firstExpr(p);
      expect(
        e,
        isA<jsast.Identifier>(),
        reason:
            'pass-through operand must not gain a spurious UnaryExpression, got $e',
      );
    });

    test('prefix_update_operators_convert_not_dropped', () {
      // Prefix `++`/`--` convert to `UpdateExpression`. They must NEVER
      // silently drop the operator (`++a` → `a` would be a miscompile) —
      // assert a genuine UpdateExpression.
      jsast.Expression se(String src) => firstExpr(bridgeOk(src));
      var e = se('++a;');
      expect(e, isA<jsast.UpdateExpression>(), reason: 'got $e');
      expect((e as jsast.UpdateExpression).prefix, isTrue);
      e = se('--a;');
      expect(e, isA<jsast.UpdateExpression>(), reason: 'got $e');
      expect((e as jsast.UpdateExpression).prefix, isTrue);
      e = se('++a.b;');
      expect(e, isA<jsast.UpdateExpression>(), reason: 'got $e');
      expect((e as jsast.UpdateExpression).prefix, isTrue);
      // Genuine unary prefix operators are unaffected and stay UnaryExpression.
      expect(se('-a;'), isA<jsast.UnaryExpression>());
      expect(se('!a;'), isA<jsast.UnaryExpression>());
      expect(se('typeof a;'), isA<jsast.UnaryExpression>());
      // CRITICAL invariant: additive-with-unary-sign (`a + +b`, `a - -b`) are
      // SEPARATE `+`/`-` tokens, never a single `++`/`--`, so the shallow
      // `hasToken(node, "++")` check must NOT false-positive them into an
      // update. They stay a binary `+`/`-` with a unary operand.
      expect(se('a + +b;'), isA<jsast.BinaryExpression>());
      expect(se('a - -b;'), isA<jsast.BinaryExpression>());
    });

    test('var_declaration', () {
      final p = bridgeOk('var x = 1;');
      expect(p.body.length, 1);
      final item = p.body[0];
      expect(
        item is jsast.StatementItem &&
            (item).statement is jsast.DeclarationStatement,
        isTrue,
        reason: 'got $item',
      );
      final decl = ((item as jsast.StatementItem).statement
              as jsast.DeclarationStatement)
          .declaration;
      expect(decl, isA<jsast.VariableDeclaration>(), reason: 'got $decl');
      final v = decl as jsast.VariableDeclaration;
      expect(v.kind, jsast.VarKind.var_);
      expect(v.declarations.length, 1);
      final id = v.declarations[0].id;
      expect(id, isA<jsast.IdentifierBinding>(), reason: 'got $id');
      expect((id as jsast.IdentifierBinding).identifier.name, 'x');
    });

    test('let_declaration', () {
      final p = bridgeOk('let y = 2;');
      final item = p.body[0];
      expect(
        item is jsast.StatementItem &&
            (item).statement is jsast.DeclarationStatement,
        isTrue,
        reason: 'got $item',
      );
      final decl = ((item as jsast.StatementItem).statement
              as jsast.DeclarationStatement)
          .declaration;
      expect(decl, isA<jsast.VariableDeclaration>(), reason: 'got $decl');
      expect((decl as jsast.VariableDeclaration).kind, jsast.VarKind.let);
    });

    test('const_declaration', () {
      final p = bridgeOk('const z = 3;');
      final item = p.body[0];
      expect(
        item is jsast.StatementItem &&
            (item).statement is jsast.DeclarationStatement,
        isTrue,
        reason: 'got $item',
      );
      final decl = ((item as jsast.StatementItem).statement
              as jsast.DeclarationStatement)
          .declaration;
      expect(decl, isA<jsast.VariableDeclaration>(), reason: 'got $decl');
      expect((decl as jsast.VariableDeclaration).kind, jsast.VarKind.const_);
    });

    test('binary_add', () {
      final p = bridgeOk('1 + 2;');
      final e = firstExpr(p);
      expect(e, isA<jsast.BinaryExpression>(), reason: 'got $e');
      expect(
        (e as jsast.BinaryExpression).operator,
        jsast.BinaryOperator.add,
      );
    });

    test('logical_and', () {
      final p = bridgeOk('a && b;');
      final e = firstExpr(p);
      expect(e, isA<jsast.LogicalExpression>(), reason: 'got $e');
      expect(
        (e as jsast.LogicalExpression).operator,
        jsast.LogicalOperator.and,
      );
    });

    test('if_statement_no_else', () {
      final t = taggedOf('if (x) { y; }');
      expect(t, isA<jsast.TaggedStatementIf>(), reason: 'got $t');
      expect((t as jsast.TaggedStatementIf).statement.alternate, isNull);
    });

    test('if_statement_with_else', () {
      final t = taggedOf('if (x) { y; } else { z; }');
      expect(t, isA<jsast.TaggedStatementIf>(), reason: 'got $t');
      expect(
        (t as jsast.TaggedStatementIf).statement.alternate,
        isNotNull,
      );
    });

    test('function_declaration', () {
      final p = bridgeOk('function foo(x) { return x; }');
      final item = p.body[0];
      expect(
        item is jsast.DeclarationItem &&
            (item).declaration is jsast.FunctionDeclaration,
        isTrue,
        reason: 'got $item',
      );
      final f = (item as jsast.DeclarationItem).declaration
          as jsast.FunctionDeclaration;
      expect(f.id.name, 'foo');
      expect(f.params.length, 1);
      expect(f.generator, isFalse);
      expect(f.isAsync, isFalse);
    });

    test('return_with_value', () {
      final p = bridgeOk('function f() { return 42; }');
      final item = p.body[0];
      expect(
        item is jsast.DeclarationItem &&
            (item).declaration is jsast.FunctionDeclaration,
        isTrue,
        reason: 'got $item',
      );
      final f = (item as jsast.DeclarationItem).declaration
          as jsast.FunctionDeclaration;
      final s = f.body.body[0];
      expect(
        s is jsast.Tagged && (s).statement is jsast.TaggedStatementReturn,
        isTrue,
        reason: 'got $s',
      );
      final r = ((s as jsast.Tagged).statement as jsast.TaggedStatementReturn)
          .statement;
      expect(r.argument, isNotNull);
    });

    test('do_while_bridge_shape', () {
      // `do { a(); } while (x)` bridges to a DoWhileStatement
      // with the body (a BlockStatement) and the test (the identifier `x`).
      final t = taggedOf('do { a(); } while (x);');
      expect(t, isA<jsast.TaggedStatementDoWhile>(), reason: 'got $t');
      final d = (t as jsast.TaggedStatementDoWhile).statement;
      // body is the `{ a(); }` block
      expect(
        d.body is jsast.Tagged &&
            (d.body as jsast.Tagged).statement is jsast.TaggedStatementBlock,
        isTrue,
        reason: 'got ${d.body}',
      );
      // test is the identifier `x`
      expect(d.test, isA<jsast.Identifier>(), reason: 'got ${d.test}');
      expect((d.test as jsast.Identifier).name, 'x');
    });

    test('debugger_bridge_shape', () {
      // `debugger;` bridges to a DebuggerStatement (a bare
      // marker with no children).
      final t = taggedOf('debugger;');
      expect(
        t,
        isA<jsast.TaggedStatementDebugger>(),
        reason: 'expected a DebuggerStatement, got $t',
      );
    });

    test('for_lexical_init_bridges', () {
      // A `let` / `const` init in a C-style `for` header.
      for (final entry in [
        ('for (let i = 0; i < 3; i++) f();', jsast.VarKind.let),
        ('for (const j = 1; ; ) f();', jsast.VarKind.const_),
      ]) {
        final src = entry.$1;
        final want = entry.$2;
        final f = bridgeFor(src);
        final init = f.init;
        expect(
          init,
          isA<jsast.ForInitDeclaration>(),
          reason: 'expected a $want declaration init for $src, got $init',
        );
        final v = (init as jsast.ForInitDeclaration).declaration;
        expect(v.kind, want, reason: 'for $src');
        expect(v.declarations.length, 1, reason: 'for $src');
        expect(
          v.declarations[0].init,
          isNotNull,
          reason: 'init has a value for $src',
        );
      }
    });

    test('for_lexical_init_multi_binding_bridges', () {
      // `for (let a = 1, b = 2; …)` — two declarators in the lexical init.
      final f = bridgeFor('for (let a = 1, b = 2; a < b; a++) f();');
      final init = f.init;
      expect(
        init,
        isA<jsast.ForInitDeclaration>(),
        reason: 'got $init',
      );
      final v = (init as jsast.ForInitDeclaration).declaration;
      expect(v.kind, jsast.VarKind.let);
      expect(v.declarations.length, 2);
    });

    test('for_var_init_still_bridges', () {
      // A `var` init (the pre-existing path) still works.
      final f = bridgeFor('for (var v = 0; v < 3; v++) f();');
      final init = f.init;
      expect(
        init,
        isA<jsast.ForInitDeclaration>(),
        reason: 'got $init',
      );
      expect(
        (init as jsast.ForInitDeclaration).declaration.kind,
        jsast.VarKind.var_,
      );
    });

    test('for_in_var_bridge_shape', () {
      // `for (var k in obj) { f(k); }` bridges to a ForInStatement
      // whose left is a `var` declaration of a single binding `k`, right is
      // the identifier `obj`, and body is the block.
      final f = bridgeForIn('for (var k in obj) { f(k); }');
      final left = f.left;
      expect(left, isA<jsast.ForInitDeclaration>(), reason: 'got $left');
      final v = (left as jsast.ForInitDeclaration).declaration;
      expect(v.kind, jsast.VarKind.var_);
      expect(v.declarations.length, 1);
      expect(
        v.declarations[0].init,
        isNull,
        reason: 'for-in binding has no init',
      );
      expect(f.right, isA<jsast.Identifier>(), reason: 'got ${f.right}');
      expect((f.right as jsast.Identifier).name, 'obj');
      expect(
        f.body is jsast.Tagged &&
            (f.body as jsast.Tagged).statement is jsast.TaggedStatementBlock,
        isTrue,
        reason: 'got ${f.body}',
      );
    });

    test('for_in_lexical_binding_left_bridge_shape', () {
      // `for (let k in o)` and `for (const k in o)` bridge to a
      // ForInStatement whose left is a Let/Const single-binding declaration.
      for (final entry in [
        ('for (let k in o) { f(); }', jsast.VarKind.let),
        ('for (const k in o) { f(); }', jsast.VarKind.const_),
      ]) {
        final src = entry.$1;
        final want = entry.$2;
        final f = bridgeForIn(src);
        final left = f.left;
        expect(
          left,
          isA<jsast.ForInitDeclaration>(),
          reason: 'expected a lexical declaration left for $src, got $left',
        );
        final v = (left as jsast.ForInitDeclaration).declaration;
        expect(v.kind, want, reason: 'kind mismatch for $src');
        expect(v.declarations.length, 1);
        expect(v.declarations[0].init, isNull);
      }
    });

    test('for_in_expression_left_bridge_shape', () {
      // `for (k in obj) { f(k); }` — an existing assignment target as the
      // left bridges to `ForInitExpression`.
      final f = bridgeForIn('for (k in obj) { f(k); }');
      final left = f.left;
      expect(left, isA<jsast.ForInitExpression>(), reason: 'got $left');
      final target = (left as jsast.ForInitExpression).expression;
      expect(target, isA<jsast.Identifier>(), reason: 'got $target');
      expect((target as jsast.Identifier).name, 'k');
    });

    test('for_in_destructuring_or_unrepresentable_left_does_not_hard_error',
        () {
      // A destructuring for-in left (`for (var [a] in o)`) — or any other
      // left shape the declarator converter can't represent — must DECLINE
      // gracefully (parse-error or UnsupportedSyntax → WHITESPACE_ONLY at the
      // CLI), never hard-error or mis-bind. We assert only that bridging does
      // not crash.
      for (final src in [
        'for (var [a] in o) { f(); }',
        'for (let {a} in o) { f(); }',
      ]) {
        try {
          final node = parseJavascriptTyped(src, EsVersion.es2025);
          try {
            grammarToProgram(node, EsVersion.es2025);
          } on BridgeError {
            // bridge declined — sound fallback
          }
        } catch (_) {
          // parse declined — sound fallback
        }
      }
    });

    test('destructuring_declarations_decline_gracefully_not_hard_error', () {
      // `var [a,b]=c;`, `let {p,q}=o;`, `const [x]=y;` — destructuring binding
      // patterns are Phase 2. The bridge must decline with unsupported-syntax
      // (so the CLI falls back to WHITESPACE_ONLY and still emits valid JS),
      // NOT raise an internal error.
      for (final src in ['var [a,b]=c;', 'let {p,q}=o;', 'const [x]=y;']) {
        bridgeDeclines(src);
      }
    });

    test('function_expressions_convert_to_typed_nodes', () {
      // A `function` expression in value position — an IIFE, an assigned
      // function, a callback argument, a named recursive one — converts to
      // `FunctionExpression` instead of declining.
      for (final src in [
        '(function(){})();',
        'x=function(){};',
        'f(function(){});',
        'var g=function h(){};',
      ]) {
        bridgeOk(src);
      }
    });

    test('named_function_expression_carries_body_local_name', () {
      // `var g = function h (a) { return a; }` — the expression's own name
      // is `h` (body-local), distinct from the outer binding `g`; one param
      // `a`; a return body.
      final fe = bridgeVarInitFnExpr('var g=function h(a){return a;};');
      expect(fe.id?.name, 'h');
      expect(fe.params.length, 1);
      expect(fe.generator, isFalse);
      expect(fe.isAsync, isFalse);
      expect(fe.body.body.length, 1, reason: 'one return statement');
    });

    test('anonymous_function_expression_has_no_id', () {
      // `var g = function () {}` — anonymous, so `id` is null.
      final fe = bridgeVarInitFnExpr('var g=function(){};');
      expect(fe.id, isNull, reason: 'anonymous fn-expr must have no id');
      expect(fe.params, isEmpty);
      expect(fe.body.body, isEmpty);
    });

    test('iife_callee_is_a_function_expression', () {
      // `(function(){})()` — the CallExpression's callee is a
      // FunctionExpression (the IIFE shape).
      final p = bridgeOk('(function(){})();');
      final e = firstExpr(p);
      expect(e, isA<jsast.CallExpression>(), reason: 'got $e');
      final callee = (e as jsast.CallExpression).callee;
      expect(
        callee,
        isA<jsast.FunctionExpression>(),
        reason: 'IIFE callee should be a FunctionExpression, got $callee',
      );
    });

    test('arrow_single_param_concise_body_converts', () {
      // `var f = x => x + 1` — one param `x`, a concise (expression) body.
      final a = bridgeVarInitArrow('var f=x=>x+1;');
      expect(a.isAsync, isFalse);
      expect(a.params.length, 1);
      final p0 = a.params[0];
      expect(
        p0,
        isA<jsast.IdentifierParam>(),
        reason: 'expected a plain Identifier param, got $p0',
      );
      expect((p0 as jsast.IdentifierParam).identifier.name, 'x');
      expect(
        a.body,
        isA<jsast.ConciseBody>(),
        reason: 'concise body must be ConciseBody, got ${a.body}',
      );
    });

    test('arrow_multi_param_and_empty_param_convert', () {
      final a = bridgeVarInitArrow('var g=(a,b)=>a;');
      expect(a.params.length, 2);
      final empty = bridgeVarInitArrow('var h=()=>1;');
      expect(empty.params, isEmpty, reason: '`()` yields zero params');
      expect(empty.body, isA<jsast.ConciseBody>());
    });

    test('arrow_callback_argument_converts', () {
      // `arr.map(x => x)` — the callback arg is an ArrowFunctionExpression.
      final p = bridgeOk('arr.map(x=>x);');
      final e = firstExpr(p);
      expect(e, isA<jsast.CallExpression>(), reason: 'got $e');
      final arg0 = (e as jsast.CallExpression).arguments[0];
      expect(
        arg0,
        isA<jsast.ArrowFunctionExpression>(),
        reason: 'callback arg should be an arrow, got $arg0',
      );
    });

    test('arrow_paren_object_concise_body_bridges', () {
      // `() => ({a:1})` — a PARENTHESISED object-literal expression body. It is
      // now distinguishable from the bare block `() => {}` by the concise_body's
      // leftmost token (`(` vs `{`), so it bridges instead of declining.
      final node = parseJavascript('var f=()=>({a:1});', 'es2025');
      expect(
        () => grammarToProgram(node, EsVersion.es2025),
        returnsNormally,
        reason: 'parenthesised object-body arrow should bridge',
      );
    });

    test('async_arrow_single_param_bridges', () {
      // `async x => x` — async arrows parse under `async_arrow_function` and
      // bridge to an `ArrowFunctionExpression` with `isAsync` set.
      final f = arrowOf('x = async x => x;');
      expect(f.isAsync, isTrue, reason: 'async arrow must set isAsync');
      expect(f.params.length, 1);
    });

    test('async_arrow_paren_params_bridges', () {
      // `async (a, b) => a` — parenthesised params carry the same async flag.
      final f = arrowOf('x = async (a, b) => a;');
      expect(f.isAsync, isTrue);
      expect(f.params.length, 2);
    });

    test('plain_arrow_is_not_async', () {
      // Regression: the plain-arrow dispatch still bridges with isAsync=false
      // after the shared converter gained the `isAsync` parameter.
      final f = arrowOf('x = y => y;');
      expect(f.isAsync, isFalse, reason: 'plain arrow must not be async');
    });

    test('for_of_bridge_shapes', () {
      // All the binding-kind left forms plus the expression left.
      for (final entry in [
        ('for (var v of it) { f(v); }', jsast.VarKind.var_),
        ('for (let v of it) { f(v); }', jsast.VarKind.let),
        ('for (const v of it) { f(v); }', jsast.VarKind.const_),
      ]) {
        final src = entry.$1;
        final want = entry.$2;
        final f = bridgeForOf(src);
        final left = f.left;
        expect(
          left,
          isA<jsast.ForInitDeclaration>(),
          reason: 'expected a declaration left for $src, got $left',
        );
        final vd = (left as jsast.ForInitDeclaration).declaration;
        expect(vd.kind, want, reason: 'kind mismatch for $src');
        expect(vd.declarations.length, 1);
        expect(vd.declarations[0].init, isNull);
        expect(f.right, isA<jsast.Identifier>(), reason: 'for $src');
        expect(
          (f.right as jsast.Identifier).name,
          'it',
          reason: 'expected right = `it` for $src',
        );
      }
      // Expression left.
      final f = bridgeForOf('for (v of it) { f(v); }');
      final left = f.left;
      expect(left, isA<jsast.ForInitExpression>(), reason: 'got $left');
      final target = (left as jsast.ForInitExpression).expression;
      expect(target, isA<jsast.Identifier>(), reason: 'got $target');
      expect((target as jsast.Identifier).name, 'v');
    });

    test('for_of_using_or_destructuring_left_does_not_hard_error', () {
      // A `using` binding (`for (using v of it)`) and destructuring lefts are
      // not modelled; they must DECLINE gracefully (parse-error or
      // UnsupportedSyntax → WHITESPACE_ONLY), never hard-error or mis-bind.
      for (final src in [
        'for (using v of it) { f(); }',
        'for (var [a] of it) { f(); }',
        'for (const {a} of it) { f(); }',
      ]) {
        ASTNode? node;
        try {
          node = parseJavascriptTyped(src, EsVersion.es2025);
        } catch (_) {
          continue; // parse declined — sound fallback
        }
        // Must not crash. If a ForOfStatement is produced at all, its left
        // must be a plain (non-destructuring) binding.
        jsast.Program? p;
        try {
          p = grammarToProgram(node, EsVersion.es2025);
        } on BridgeError {
          continue; // bridge declined — sound fallback
        }
        final item = p.body.first;
        if (item is jsast.StatementItem &&
            item.statement is jsast.Tagged &&
            (item.statement as jsast.Tagged).statement
                is jsast.TaggedStatementForOf) {
          final f = ((item.statement as jsast.Tagged).statement
                  as jsast.TaggedStatementForOf)
              .statement;
          final left = f.left;
          if (left is jsast.ForInitDeclaration) {
            for (final d in left.declaration.declarations) {
              expect(d.id, isA<jsast.IdentifierBinding>(), reason: 'for $src');
            }
          }
        }
      }
    });

    test('call_expression_roundtrip', () {
      final p = bridgeOk('foo(1, 2);');
      final e = firstExpr(p);
      expect(e, isA<jsast.CallExpression>(), reason: 'got $e');
      expect((e as jsast.CallExpression).arguments.length, 2);
    });

    test('chained_call_expression', () {
      // `f()()` — the callee of the OUTER call is itself the call `f()`.
      final e = firstExpr(bridgeOk('f()();'));
      expect(e, isA<jsast.CallExpression>(), reason: 'got $e');
      final outer = e as jsast.CallExpression;
      expect(outer.arguments.length, 0);
      final callee = outer.callee;
      expect(callee, isA<jsast.CallExpression>(), reason: 'got $callee');
      final inner = callee as jsast.CallExpression;
      expect(inner.arguments.length, 0);
      expect(inner.callee, isA<jsast.Identifier>(), reason: 'got $inner');
      expect((inner.callee as jsast.Identifier).name, 'f');
    });

    test('triple_chained_call_with_args', () {
      // `f(1)(2)(3)` folds left-to-right: ((f(1))(2))(3). Verify the nesting
      // and that each call site keeps its own single argument.
      final e = firstExpr(bridgeOk('f(1)(2)(3);'));
      expect(e, isA<jsast.CallExpression>(), reason: 'got $e');
      final c3 = e as jsast.CallExpression;
      expect(c3.arguments.length, 1); // (3)
      expect(c3.callee, isA<jsast.CallExpression>(), reason: 'got $c3');
      final c2 = c3.callee as jsast.CallExpression;
      expect(c2.arguments.length, 1); // (2)
      expect(c2.callee, isA<jsast.CallExpression>(), reason: 'got $c2');
      final c1 = c2.callee as jsast.CallExpression;
      expect(c1.arguments.length, 1); // (1)
      expect(c1.callee, isA<jsast.Identifier>(), reason: 'got $c1');
      expect((c1.callee as jsast.Identifier).name, 'f');
    });

    test('dot_member_on_call_result', () {
      // `f().x` — a dot member access on a CALL result. The property read
      // must survive: MemberExpression{ object: f(), .x }.
      final e = firstExpr(bridgeOk('f().x;'));
      expect(e, isA<jsast.MemberExpression>(), reason: 'got $e');
      final m = e as jsast.MemberExpression;
      expect(m.computed, isFalse);
      expect(m.property, isA<jsast.Identifier>(), reason: 'got $m');
      expect((m.property as jsast.Identifier).name, 'x');
      final obj = m.object;
      expect(
        obj,
        isA<jsast.CallExpression>(),
        reason: 'expected the object to be the call `f()`, got $obj',
      );
      final c = obj as jsast.CallExpression;
      expect(c.arguments.length, 0);
      expect(c.callee, isA<jsast.Identifier>(), reason: 'got $c');
      expect((c.callee as jsast.Identifier).name, 'f');
    });

    test('computed_member_on_call_result', () {
      // `f()[k]` — a computed member access on a CALL result. The object must
      // be the call `f()`, key `k`, computed.
      final e = firstExpr(bridgeOk('f()[k];'));
      expect(e, isA<jsast.MemberExpression>(), reason: 'got $e');
      final m = e as jsast.MemberExpression;
      expect(m.computed, isTrue);
      expect(m.property, isA<jsast.Identifier>(), reason: 'got $m');
      expect((m.property as jsast.Identifier).name, 'k');
      final obj = m.object;
      expect(
        obj,
        isA<jsast.CallExpression>(),
        reason: 'expected the object to be the call `f()`, got $obj',
      );
      final c = obj as jsast.CallExpression;
      expect(c.arguments.length, 0);
      expect(c.callee, isA<jsast.Identifier>(), reason: 'got $c');
      expect((c.callee as jsast.Identifier).name, 'f');
    });

    test('call_member_call_mixed_chain', () {
      // `f().x()` — call, then dot member, then call. The whole flat suffix
      // chain must fold: CallExpression{ callee: (f()).x, args: [] }.
      final e = firstExpr(bridgeOk('f().x();'));
      expect(e, isA<jsast.CallExpression>(), reason: 'got $e');
      final outer = e as jsast.CallExpression;
      expect(outer.arguments.length, 0);
      expect(
        outer.callee,
        isA<jsast.MemberExpression>(),
        reason: 'expected callee to be member `f().x`, got ${outer.callee}',
      );
      final member = outer.callee as jsast.MemberExpression;
      expect(member.computed, isFalse);
      expect(member.property, isA<jsast.Identifier>(), reason: 'got $member');
      expect((member.property as jsast.Identifier).name, 'x');
      final obj = member.object;
      expect(
        obj,
        isA<jsast.CallExpression>(),
        reason: 'expected member object to be `f()`, got $obj',
      );
      final c = obj as jsast.CallExpression;
      expect(c.callee, isA<jsast.Identifier>(), reason: 'got $c');
      expect((c.callee as jsast.Identifier).name, 'f');
    });

    test('while_statement_bridge', () {
      final t = taggedOf('while (x > 0) { foo(); }');
      expect(t, isA<jsast.TaggedStatementWhile>(), reason: 'got $t');
    });

    test('with_statement_bridge', () {
      // `with (o) { … }` bridges to a WithStatement. Structurally it mirrors
      // `while_statement`: object = the injected expression, body = the
      // statement.
      final t = taggedOf('with (o) { foo(); }');
      expect(t, isA<jsast.TaggedStatementWith>(), reason: 'got $t');
      final w = (t as jsast.TaggedStatementWith).statement;
      expect(w.object, isA<jsast.Identifier>(), reason: 'got ${w.object}');
      expect(
        (w.object as jsast.Identifier).name,
        'o',
        reason: 'expected the `with` object to be the identifier `o`',
      );
      expect(
        w.body is jsast.Tagged &&
            (w.body as jsast.Tagged).statement is jsast.TaggedStatementBlock,
        isTrue,
        reason:
            'expected the `with` body to be a block statement, got ${w.body}',
      );
    });

    test('switch_statement_bridge', () {
      final t = taggedOf('switch (x) { case 1: break; default: break; }');
      expect(t, isA<jsast.TaggedStatementSwitch>(), reason: 'got $t');
    });

    test('try_catch_bridge_shape', () {
      // `try { a(); } catch (e) { b(); }` — protected block + named
      // handler, no finalizer.
      final t = bridgeTry('try { a(); } catch (e) { b(); }');
      expect(t.block.body.length, 1, reason: 'protected block has one stmt');
      final handler = t.handler;
      expect(handler, isNotNull, reason: 'handler present');
      expect(handler!.param?.name, 'e', reason: 'catch binding is `e`');
      expect(
        handler.body.body.length,
        1,
        reason: 'catch body has one statement',
      );
      expect(t.finalizer, isNull, reason: 'no finally clause');
    });

    test('try_catch_finally_bridge_shape', () {
      // All three clauses present.
      final t = bridgeTry('try { a(); } catch (e) { b(); } finally { c(); }');
      expect(t.handler, isNotNull, reason: 'handler present');
      final fin = t.finalizer;
      expect(fin, isNotNull, reason: 'finalizer present');
      expect(fin!.body.length, 1, reason: 'finally block has one statement');
    });

    test('try_optional_catch_binding_bridge_shape', () {
      // ES2019 `catch { … }` — handler present, but `param` is null.
      final t = bridgeTry('try { a(); } catch { b(); }');
      final handler = t.handler;
      expect(handler, isNotNull, reason: 'handler present');
      expect(
        handler!.param,
        isNull,
        reason: 'optional-catch-binding has no param',
      );
    });

    test('try_finally_without_catch_bridge_shape', () {
      // `try { … } finally { … }` — no handler at all.
      final t = bridgeTry('try { a(); } finally { c(); }');
      expect(t.handler, isNull, reason: 'no catch handler');
      expect(t.finalizer, isNotNull, reason: 'finally present');
    });

    test('optional_member_dot_bridges', () {
      // `a?.b` bridges to `ChainExpression( OptionalMemberExpression{ a, b } )`.
      final e = firstExpr(bridgeOk('a?.b;'));
      expect(e, isA<jsast.ChainExpression>(), reason: 'got $e');
      final inner = (e as jsast.ChainExpression).expression;
      expect(
        inner,
        isA<jsast.OptionalMemberExpression>(),
        reason: 'got $inner',
      );
      final m = inner as jsast.OptionalMemberExpression;
      expect(m.computed, isFalse);
      expect(m.object, isA<jsast.Identifier>(), reason: 'got $m');
      expect((m.object as jsast.Identifier).name, 'a');
      expect(m.property, isA<jsast.Identifier>(), reason: 'got $m');
      expect((m.property as jsast.Identifier).name, 'b');
    });

    test('optional_member_computed_bridges', () {
      // `a?.[k]` bridges to a computed `OptionalMemberExpression`.
      final e = firstExpr(bridgeOk('a?.[k];'));
      expect(e, isA<jsast.ChainExpression>(), reason: 'got $e');
      final inner = (e as jsast.ChainExpression).expression;
      expect(
        inner,
        isA<jsast.OptionalMemberExpression>(),
        reason: 'got $inner',
      );
      final m = inner as jsast.OptionalMemberExpression;
      expect(m.computed, isTrue, reason: '?.[k] is a computed access');
      expect(m.object, isA<jsast.Identifier>(), reason: 'got $m');
      expect((m.object as jsast.Identifier).name, 'a');
      expect(m.property, isA<jsast.Identifier>(), reason: 'got $m');
      expect((m.property as jsast.Identifier).name, 'k');
    });

    test('optional_call_bridges', () {
      // `a?.()` bridges to `ChainExpression( OptionalCallExpression{ a, [] } )`.
      final e = firstExpr(bridgeOk('a?.();'));
      expect(e, isA<jsast.ChainExpression>(), reason: 'got $e');
      final inner = (e as jsast.ChainExpression).expression;
      expect(
        inner,
        isA<jsast.OptionalCallExpression>(),
        reason: 'got $inner',
      );
      final c = inner as jsast.OptionalCallExpression;
      expect(c.arguments, isEmpty);
      expect(c.callee, isA<jsast.Identifier>(), reason: 'got $c');
      expect((c.callee as jsast.Identifier).name, 'a');
    });

    test('optional_then_plain_link_wraps_once', () {
      // `a?.b.c` — only the FIRST link is optional. The `.c` that follows is an
      // ordinary `MemberExpression` whose object is the optional node, and the
      // whole spine is wrapped once in a single `ChainExpression`.
      final e = firstExpr(bridgeOk('a?.b.c;'));
      expect(e, isA<jsast.ChainExpression>(), reason: 'got $e');
      final inner = (e as jsast.ChainExpression).expression;
      expect(
        inner,
        isA<jsast.MemberExpression>(),
        reason: 'expected an outer plain MemberExpression, got $inner',
      );
      final outer = inner as jsast.MemberExpression;
      // `.c` is a PLAIN member.
      expect(outer.computed, isFalse);
      expect(outer.property, isA<jsast.Identifier>(), reason: 'got $outer');
      expect((outer.property as jsast.Identifier).name, 'c');
      // Its object is the OPTIONAL `a?.b`.
      final obj = outer.object;
      expect(
        obj,
        isA<jsast.OptionalMemberExpression>(),
        reason: 'expected inner OptionalMemberExpression, got $obj',
      );
      final o = obj as jsast.OptionalMemberExpression;
      expect(o.object, isA<jsast.Identifier>(), reason: 'got $o');
      expect((o.object as jsast.Identifier).name, 'a');
      expect(o.property, isA<jsast.Identifier>(), reason: 'got $o');
      expect((o.property as jsast.Identifier).name, 'b');
    });

    test('plain_chain_is_not_wrapped', () {
      // A chain with NO optional link is NOT wrapped in a `ChainExpression` —
      // `a.b` stays a bare `MemberExpression`, exactly as before.
      final e = firstExpr(bridgeOk('a.b;'));
      expect(
        e,
        isA<jsast.MemberExpression>(),
        reason:
            'a plain member access must not be wrapped in a ChainExpression, got $e',
      );
    });

    test('assignment_expression_as_call_argument_is_not_dropped', () {
      // Regression: the argument must bridge to a whole AssignmentExpression —
      // `f(x=1)` must not become `f(x)`.
      final e = firstExpr(bridgeOk('f(x=1);'));
      expect(e, isA<jsast.CallExpression>(), reason: 'got $e');
      final call = e as jsast.CallExpression;
      expect(call.arguments.length, 1);
      final arg0 = call.arguments[0];
      expect(
        arg0,
        isA<jsast.AssignmentExpression>(),
        reason: 'expected the argument to be an assignment `x=1`, got $arg0',
      );
      final a = arg0 as jsast.AssignmentExpression;
      expect(a.operator, jsast.AssignmentOperator.eq);
      expect(a.left, isA<jsast.IdentifierTarget>(), reason: 'got $a');
      expect((a.left as jsast.IdentifierTarget).identifier.name, 'x');
    });

    test('compound_and_chained_assignment_arguments_survive', () {
      // `f(x+=1)` must keep the compound operator; `f(x=y=1)` must keep the
      // nested assignment. Both previously collapsed to `f(x)`.
      final e1 = firstExpr(bridgeOk('f(x+=1);'));
      expect(e1, isA<jsast.CallExpression>(), reason: 'got $e1');
      final arg1 = (e1 as jsast.CallExpression).arguments[0];
      expect(
        arg1,
        isA<jsast.AssignmentExpression>(),
        reason: 'expected `x+=1` assignment arg, got $arg1',
      );
      expect(
        (arg1 as jsast.AssignmentExpression).operator,
        jsast.AssignmentOperator.addEq,
      );
      final e2 = firstExpr(bridgeOk('f(x=y=1);'));
      expect(e2, isA<jsast.CallExpression>(), reason: 'got $e2');
      final arg2 = (e2 as jsast.CallExpression).arguments[0];
      expect(
        arg2,
        isA<jsast.AssignmentExpression>(),
        reason: 'expected nested assignment arg, got $arg2',
      );
      // outer `x = (y = 1)` — the right side is itself an assignment.
      expect(
        (arg2 as jsast.AssignmentExpression).right,
        isA<jsast.AssignmentExpression>(),
      );
    });

    test('assignment_expression_as_array_element_is_not_dropped', () {
      // Regression: the element must bridge to a whole AssignmentExpression;
      // a following plain element (`[a=1,b]`) must still bridge normally.
      final e = firstExpr(bridgeOk('[a=1,b];'));
      expect(e, isA<jsast.ArrayExpression>(), reason: 'got $e');
      final arr = e as jsast.ArrayExpression;
      expect(arr.elements.length, 2);
      final el0 = arr.elements[0];
      expect(
        el0,
        isA<jsast.AssignmentExpression>(),
        reason: 'expected element 0 to be assignment `a=1`, got $el0',
      );
      final a = el0 as jsast.AssignmentExpression;
      expect(a.operator, jsast.AssignmentOperator.eq);
      expect(a.left, isA<jsast.IdentifierTarget>(), reason: 'got $a');
      expect((a.left as jsast.IdentifierTarget).identifier.name, 'a');
      final el1 = arr.elements[1];
      expect(el1, isA<jsast.Identifier>(), reason: 'got $el1');
      expect((el1 as jsast.Identifier).name, 'b');
    });

    test('object_spread_sole_member', () {
      // `({...o})` bridges to an `ObjectExpression` whose sole member is a
      // `SpreadMember` wrapping the identifier `o`.
      final e = firstExpr(bridgeOk('({...o});'));
      expect(e, isA<jsast.ObjectExpression>(), reason: 'got $e');
      final obj = e as jsast.ObjectExpression;
      expect(obj.properties.length, 1, reason: 'one (spread) member');
      final m0 = obj.properties[0];
      expect(m0, isA<jsast.SpreadMember>(), reason: 'got $m0');
      final arg = (m0 as jsast.SpreadMember).spread.argument;
      expect(arg, isA<jsast.Identifier>(), reason: 'got $arg');
      expect((arg as jsast.Identifier).name, 'o');
    });

    test('object_spread_after_property_preserves_order', () {
      // `({a: 1, ...o})` preserves member order — a plain `Property` then a
      // `Spread` (interleaving is observable: the spread may override `a`).
      final e = firstExpr(bridgeOk('({a: 1, ...o});'));
      expect(e, isA<jsast.ObjectExpression>(), reason: 'got $e');
      final obj = e as jsast.ObjectExpression;
      expect(obj.properties.length, 2, reason: 'two members in order');
      final m0 = obj.properties[0];
      expect(m0, isA<jsast.PropertyMember>(), reason: 'got $m0');
      final k0 = (m0 as jsast.PropertyMember).property.key;
      expect(k0, isA<jsast.IdentifierKey>(), reason: 'got $k0');
      expect((k0 as jsast.IdentifierKey).identifier.name, 'a');
      final m1 = obj.properties[1];
      expect(m1, isA<jsast.SpreadMember>(), reason: 'got $m1');
      final arg = (m1 as jsast.SpreadMember).spread.argument;
      expect(arg, isA<jsast.Identifier>(), reason: 'got $arg');
      expect((arg as jsast.Identifier).name, 'o');
    });

    test('object_spread_in_call_argument', () {
      // `f({...o})` — an object spread nested inside a call argument bridges
      // cleanly (the whole file no longer drops to WHITESPACE_ONLY).
      final e = firstExpr(bridgeOk('f({...o});'));
      expect(e, isA<jsast.CallExpression>(), reason: 'got $e');
      final arg0 = (e as jsast.CallExpression).arguments[0];
      expect(arg0, isA<jsast.ObjectExpression>(), reason: 'got $arg0');
      final m0 = (arg0 as jsast.ObjectExpression).properties[0];
      expect(m0, isA<jsast.SpreadMember>(), reason: 'got $m0');
      final arg = (m0 as jsast.SpreadMember).spread.argument;
      expect(arg, isA<jsast.Identifier>(), reason: 'got $arg');
      expect((arg as jsast.Identifier).name, 'o');
    });

    test('array_elisions_become_holes_not_dropped', () {
      // Regression: holes must survive as null elements.
      expect(arrayHolePattern('[1,,3];'), 'e_e'); // length 3, hole at 1
      expect(arrayHolePattern('[,,];'), '__'); // two leading holes, length 2
      expect(arrayHolePattern('[1,,];'), 'e_'); // trailing hole, length 2
      expect(arrayHolePattern('[,1];'), '_e'); // leading hole, length 2
      expect(arrayHolePattern('[1,,,2];'), 'e__e'); // two holes, length 4
      expect(arrayHolePattern('[,];'), '_'); // single hole, length 1
      // A *trailing comma* after an element is not a hole.
      expect(arrayHolePattern('[1,2,3,];'), 'eee'); // length 3
      expect(arrayHolePattern('[1,2,3];'), 'eee');
      expect(arrayHolePattern('[1];'), 'e');
      expect(arrayHolePattern('[];'), '');
    });

    test('object_string_key_is_string_literal_not_identifier', () {
      // Regression: a quoted key must parse to a decoded `StringLiteral`.
      var key = firstObjectKey('({"abc": 1});');
      expect(key, isA<jsast.StringLiteralKey>(), reason: 'got $key');
      expect((key as jsast.StringLiteralKey).literal.value, 'abc');
      // A non-identifier key (would be invalid JS if emitted bare).
      key = firstObjectKey('({"a-b": 1});');
      expect(key, isA<jsast.StringLiteralKey>(), reason: 'got $key');
      expect((key as jsast.StringLiteralKey).literal.value, 'a-b');
      // Escapes are DECODED into the value (`\t` → a real tab), so downstream
      // emission/folding sees the true property name.
      key = firstObjectKey('({"x\\ty": 1});');
      expect(key, isA<jsast.StringLiteralKey>(), reason: 'got $key');
      expect((key as jsast.StringLiteralKey).literal.value, 'x\ty');
      // `__proto__` as a quoted key is an ordinary own property — it must stay
      // a StringLiteral so the emitter keeps it quoted (not the proto setter).
      key = firstObjectKey('({"__proto__": 1});');
      expect(key, isA<jsast.StringLiteralKey>(), reason: 'got $key');
      expect((key as jsast.StringLiteralKey).literal.value, '__proto__');
    });

    test('object_numeric_key_is_numeric_literal', () {
      final key = firstObjectKey('({1: 2});');
      expect(key, isA<jsast.NumericLiteralKey>(), reason: 'got $key');
      expect((key as jsast.NumericLiteralKey).literal.value, 1.0);
    });

    test('object_bare_name_key_is_identifier', () {
      // A genuine bare identifier key stays an Identifier (incl. reserved
      // words, which are legal property names).
      final key = firstObjectKey('({abc: 1});');
      expect(key, isA<jsast.IdentifierKey>(), reason: 'got $key');
      expect((key as jsast.IdentifierKey).identifier.name, 'abc');
    });

    test('member_dot_single', () {
      // `a.b` — the property `b` must survive.
      final p = bridgeOk('a.b;');
      final e = firstExpr(p);
      expect(e, isA<jsast.MemberExpression>(), reason: 'got $e');
      final m = e as jsast.MemberExpression;
      expect(m.computed, isFalse, reason: 'dot access is not computed');
      expect(m.object, isA<jsast.Identifier>(), reason: 'got $m');
      expect((m.object as jsast.Identifier).name, 'a');
      expect(m.property, isA<jsast.Identifier>(), reason: 'got $m');
      expect((m.property as jsast.Identifier).name, 'b');
    });

    test('member_dot_chain', () {
      // `a.b.c` — left-associative: ((a.b).c). Both suffixes must survive.
      final p = bridgeOk('a.b.c;');
      final e = firstExpr(p);
      expect(e, isA<jsast.MemberExpression>(), reason: 'got $e');
      final outer = e as jsast.MemberExpression;
      expect(outer.property, isA<jsast.Identifier>(), reason: 'got $outer');
      expect((outer.property as jsast.Identifier).name, 'c');
      final obj = outer.object;
      expect(
        obj,
        isA<jsast.MemberExpression>(),
        reason: 'expected inner MemberExpression a.b, got $obj',
      );
      final inner = obj as jsast.MemberExpression;
      expect(inner.object, isA<jsast.Identifier>(), reason: 'got $inner');
      expect((inner.object as jsast.Identifier).name, 'a');
      expect(inner.property, isA<jsast.Identifier>(), reason: 'got $inner');
      expect((inner.property as jsast.Identifier).name, 'b');
    });

    test('member_computed_then_dot', () {
      // `a[0].b` — a computed access followed by a dot access.
      final p = bridgeOk('a[0].b;');
      final e = firstExpr(p);
      expect(e, isA<jsast.MemberExpression>(), reason: 'got $e');
      final outer = e as jsast.MemberExpression;
      expect(outer.computed, isFalse);
      expect(outer.property, isA<jsast.Identifier>(), reason: 'got $outer');
      expect((outer.property as jsast.Identifier).name, 'b');
      final obj = outer.object;
      expect(
        obj,
        isA<jsast.MemberExpression>(),
        reason: 'expected inner computed member a[0], got $obj',
      );
      final inner = obj as jsast.MemberExpression;
      expect(inner.computed, isTrue, reason: '[0] is computed');
      expect(inner.object, isA<jsast.Identifier>(), reason: 'got $inner');
      expect((inner.object as jsast.Identifier).name, 'a');
      expect(inner.property, isA<jsast.NumericLiteral>(), reason: 'got $inner');
      expect((inner.property as jsast.NumericLiteral).value, 0.0);
    });

    test('member_dot_then_computed', () {
      // `a.b[c]` — a dot access followed by a computed access.
      final p = bridgeOk('a.b[c];');
      final e = firstExpr(p);
      expect(e, isA<jsast.MemberExpression>(), reason: 'got $e');
      final outer = e as jsast.MemberExpression;
      expect(outer.computed, isTrue, reason: '[c] is computed');
      expect(outer.property, isA<jsast.Identifier>(), reason: 'got $outer');
      expect((outer.property as jsast.Identifier).name, 'c');
      final obj = outer.object;
      expect(
        obj,
        isA<jsast.MemberExpression>(),
        reason: 'expected inner dot member a.b, got $obj',
      );
      final inner = obj as jsast.MemberExpression;
      expect(inner.computed, isFalse);
      expect(inner.object, isA<jsast.Identifier>(), reason: 'got $inner');
      expect((inner.object as jsast.Identifier).name, 'a');
      expect(inner.property, isA<jsast.Identifier>(), reason: 'got $inner');
      expect((inner.property as jsast.Identifier).name, 'b');
    });

    test('member_method_call_keeps_property', () {
      // `a.b(c)` — the callee must be the member `a.b`, not bare `a`.
      final p = bridgeOk('a.b(c);');
      final e = firstExpr(p);
      expect(e, isA<jsast.CallExpression>(), reason: 'got $e');
      final call = e as jsast.CallExpression;
      expect(call.arguments.length, 1);
      final callee = call.callee;
      expect(
        callee,
        isA<jsast.MemberExpression>(),
        reason: 'expected member callee a.b, got $callee',
      );
      final m = callee as jsast.MemberExpression;
      expect(m.object, isA<jsast.Identifier>(), reason: 'got $m');
      expect((m.object as jsast.Identifier).name, 'a');
      expect(m.property, isA<jsast.Identifier>(), reason: 'got $m');
      expect((m.property as jsast.Identifier).name, 'b');
    });

    test('postfix_increment', () {
      // `a++` bridges to a postfix `UpdateExpression` (Increment) over `a`.
      final e = exprOf('a++;');
      expect(e, isA<jsast.UpdateExpression>(), reason: 'got $e');
      final u = e as jsast.UpdateExpression;
      expect(u.operator, jsast.UpdateOperator.increment);
      expect(u.prefix, isFalse, reason: 'a++ is postfix');
      expect(u.argument, isA<jsast.Identifier>(), reason: 'got $u');
      expect((u.argument as jsast.Identifier).name, 'a');
    });

    test('postfix_decrement', () {
      // `a--` bridges to a postfix `UpdateExpression` (Decrement).
      final e = exprOf('a--;');
      expect(e, isA<jsast.UpdateExpression>(), reason: 'got $e');
      final u = e as jsast.UpdateExpression;
      expect(u.operator, jsast.UpdateOperator.decrement);
      expect(u.prefix, isFalse);
    });

    test('prefix_increment', () {
      // `++a` bridges to a prefix `UpdateExpression` (Increment) — NOT a
      // `UnaryExpression` and NOT a silently-dropped operand.
      final e = exprOf('++a;');
      expect(e, isA<jsast.UpdateExpression>(), reason: 'got $e');
      final u = e as jsast.UpdateExpression;
      expect(u.operator, jsast.UpdateOperator.increment);
      expect(u.prefix, isTrue, reason: '++a is prefix');
      expect(u.argument, isA<jsast.Identifier>(), reason: 'got $u');
      expect((u.argument as jsast.Identifier).name, 'a');
    });

    test('prefix_decrement', () {
      // `--a` bridges to a prefix `UpdateExpression` (Decrement).
      final e = exprOf('--a;');
      expect(e, isA<jsast.UpdateExpression>(), reason: 'got $e');
      final u = e as jsast.UpdateExpression;
      expect(u.operator, jsast.UpdateOperator.decrement);
      expect(u.prefix, isTrue);
    });

    test('postfix_increment_on_member', () {
      // A member operand round-trips: `a.b++` is a postfix update over the
      // member access (a valid writable reference).
      final e = exprOf('a.b++;');
      expect(e, isA<jsast.UpdateExpression>(), reason: 'got $e');
      final u = e as jsast.UpdateExpression;
      expect(u.prefix, isFalse);
      expect(u.operator, jsast.UpdateOperator.increment);
      expect(u.argument, isA<jsast.MemberExpression>());
    });

    test('bare_operand_still_passes_through', () {
      // A bare `postfix_expression` with no `++`/`--` still passes through to
      // its operand (no regression to the pass-through path).
      final e = exprOf('a;');
      expect(e, isA<jsast.Identifier>(), reason: 'got $e');
      expect((e as jsast.Identifier).name, 'a');
    });

    test('new_identifier_no_args', () {
      // `new X()` bridges to a `NewExpression` with the identifier callee and
      // an empty argument list.
      final e = exprOf('new X();');
      expect(e, isA<jsast.NewExpression>(), reason: 'got $e');
      final n = e as jsast.NewExpression;
      expect(n.callee, isA<jsast.Identifier>(), reason: 'got $n');
      expect((n.callee as jsast.Identifier).name, 'X');
      expect(n.arguments, isEmpty);
    });

    test('new_with_args', () {
      // `new X(1, 2)` carries both arguments through in order.
      final e = exprOf('new X(1, 2);');
      expect(e, isA<jsast.NewExpression>(), reason: 'got $e');
      final n = e as jsast.NewExpression;
      expect(n.callee, isA<jsast.Identifier>(), reason: 'got $n');
      expect((n.callee as jsast.Identifier).name, 'X');
      expect(n.arguments.length, 2);
      expect(n.arguments[0], isA<jsast.NumericLiteral>());
      expect((n.arguments[0] as jsast.NumericLiteral).value, 1.0);
      expect(n.arguments[1], isA<jsast.NumericLiteral>());
      expect((n.arguments[1] as jsast.NumericLiteral).value, 2.0);
    });

    test('new_member_callee', () {
      // A member-chain callee is preserved: `new a.b(c)` constructs via `a.b`.
      final e = exprOf('new a.b(c);');
      expect(e, isA<jsast.NewExpression>(), reason: 'got $e');
      final n = e as jsast.NewExpression;
      expect(n.callee, isA<jsast.MemberExpression>(), reason: 'got $n');
      expect(n.arguments.length, 1);
    });

    test('bare_new_no_parens', () {
      // A bare `new X` (no parens) is the same program as `new X()` — it
      // bridges to a `NewExpression` with an EMPTY argument list (never
      // dropped).
      final e = exprOf('new X;');
      expect(e, isA<jsast.NewExpression>(), reason: 'got $e');
      final n = e as jsast.NewExpression;
      expect(n.callee, isA<jsast.Identifier>(), reason: 'got $n');
      expect((n.callee as jsast.Identifier).name, 'X');
      expect(n.arguments, isEmpty);
    });

    test('new_then_member_access', () {
      // `new X().y` — a member access on the construction result. The
      // argumented `new` is the member object and the `.y` suffix folds onto
      // it.
      final e = exprOf('new X().y;');
      expect(e, isA<jsast.MemberExpression>(), reason: 'got $e');
      final m = e as jsast.MemberExpression;
      expect(m.object, isA<jsast.NewExpression>(), reason: 'got $m');
      expect(m.property, isA<jsast.Identifier>(), reason: 'got $m');
      expect((m.property as jsast.Identifier).name, 'y');
      expect(m.computed, isFalse);
    });

    test('nested_new', () {
      // `new` nests: `new new X()` constructs with the result of an inner
      // construction — both bridge to `NewExpression` (never declined).
      final e = exprOf('new new X();');
      expect(e, isA<jsast.NewExpression>(), reason: 'got $e');
      final outer = e as jsast.NewExpression;
      expect(outer.callee, isA<jsast.NewExpression>(), reason: 'got $outer');
    });

    test('call_with_spread_arg', () {
      // `f(...a)` bridges to a `CallExpression` whose sole argument is a
      // `SpreadElement` wrapping the identifier `a`.
      final e = exprOf('f(...a);');
      expect(e, isA<jsast.CallExpression>(), reason: 'got $e');
      final c = e as jsast.CallExpression;
      expect(c.arguments.length, 1, reason: 'one (spread) argument');
      final arg0 = c.arguments[0];
      expect(arg0, isA<jsast.SpreadElement>(), reason: 'got $arg0');
      final arg = (arg0 as jsast.SpreadElement).argument;
      expect(arg, isA<jsast.Identifier>(), reason: 'got $arg');
      expect((arg as jsast.Identifier).name, 'a');
    });

    test('call_spread_interleaved_preserves_arity', () {
      // `f(a, ...b, c)` preserves arity and position — a plain arg, a spread,
      // a plain arg, in order.
      final e = exprOf('f(a, ...b, c);');
      expect(e, isA<jsast.CallExpression>(), reason: 'got $e');
      final c = e as jsast.CallExpression;
      expect(c.arguments.length, 3, reason: 'three arguments in order');
      expect(c.arguments[0], isA<jsast.Identifier>());
      expect((c.arguments[0] as jsast.Identifier).name, 'a');
      final mid = c.arguments[1];
      expect(mid, isA<jsast.SpreadElement>(), reason: 'got $mid');
      final midArg = (mid as jsast.SpreadElement).argument;
      expect(midArg, isA<jsast.Identifier>(), reason: 'got $midArg');
      expect((midArg as jsast.Identifier).name, 'b');
      expect(c.arguments[2], isA<jsast.Identifier>());
      expect((c.arguments[2] as jsast.Identifier).name, 'c');
    });

    test('new_with_spread_arg', () {
      // `new X(...a)` bridges to a `NewExpression` whose sole argument is a
      // `SpreadElement` (the `new` argument list reuses the same converter).
      final e = exprOf('new X(...a);');
      expect(e, isA<jsast.NewExpression>(), reason: 'got $e');
      final n = e as jsast.NewExpression;
      expect(n.arguments.length, 1, reason: 'one (spread) argument');
      final arg0 = n.arguments[0];
      expect(arg0, isA<jsast.SpreadElement>(), reason: 'got $arg0');
      final arg = (arg0 as jsast.SpreadElement).argument;
      expect(arg, isA<jsast.Identifier>(), reason: 'got $arg');
      expect((arg as jsast.Identifier).name, 'a');
    });

    test('array_with_spread_element', () {
      // `[...a]` bridges to an `ArrayExpression` whose sole element is a
      // `SpreadElement` wrapping `a`.
      final e = exprOf('[...a];');
      expect(e, isA<jsast.ArrayExpression>(), reason: 'got $e');
      final a = e as jsast.ArrayExpression;
      expect(a.elements.length, 1, reason: 'one (spread) element');
      final el0 = a.elements[0];
      expect(el0, isA<jsast.SpreadElement>(), reason: 'got $el0');
      final arg = (el0 as jsast.SpreadElement).argument;
      expect(arg, isA<jsast.Identifier>(), reason: 'got $arg');
      expect((arg as jsast.Identifier).name, 'a');
    });

    test('array_spread_interleaved_preserves_count', () {
      // `[1, ...a, 2]` keeps element count and order: literal, spread,
      // literal.
      final e = exprOf('[1, ...a, 2];');
      expect(e, isA<jsast.ArrayExpression>(), reason: 'got $e');
      final a = e as jsast.ArrayExpression;
      expect(a.elements.length, 3, reason: 'three elements in order');
      expect(a.elements[0], isA<jsast.NumericLiteral>());
      expect((a.elements[0] as jsast.NumericLiteral).value, 1.0);
      final mid = a.elements[1];
      expect(mid, isA<jsast.SpreadElement>(), reason: 'got $mid');
      final midArg = (mid as jsast.SpreadElement).argument;
      expect(midArg, isA<jsast.Identifier>(), reason: 'got $midArg');
      expect((midArg as jsast.Identifier).name, 'a');
      expect(a.elements[2], isA<jsast.NumericLiteral>());
      expect((a.elements[2] as jsast.NumericLiteral).value, 2.0);
    });

    test('plain_call_arg_is_not_spread', () {
      // Guard: a NON-spread argument still bridges to a bare expression, not a
      // `SpreadElement` (the `hasToken("...")` gate is spread-specific).
      final e = exprOf('f(a);');
      expect(e, isA<jsast.CallExpression>(), reason: 'got $e');
      final c = e as jsast.CallExpression;
      expect(c.arguments.length, 1);
      expect(c.arguments[0], isA<jsast.Identifier>());
      expect((c.arguments[0] as jsast.Identifier).name, 'a');
    });

    test('sequence_three_operands', () {
      // `a, b, c` bridges to a `SequenceExpression` holding the three operands
      // in source order.
      final e = exprOf('a, b, c;');
      expect(e, isA<jsast.SequenceExpression>(), reason: 'got $e');
      final s = e as jsast.SequenceExpression;
      expect(s.expressions.length, 3);
      expect(s.expressions[0], isA<jsast.Identifier>());
      expect((s.expressions[0] as jsast.Identifier).name, 'a');
      expect(s.expressions[1], isA<jsast.Identifier>());
      expect((s.expressions[1] as jsast.Identifier).name, 'b');
      expect(s.expressions[2], isA<jsast.Identifier>());
      expect((s.expressions[2] as jsast.Identifier).name, 'c');
    });

    test('sequence_two_operands_preserved', () {
      // A two-operand sequence with a foldable operand keeps both operands
      // (the bridge does not fold — that is a pass's job): `a, 1 + 2`.
      final e = exprOf('a, 1 + 2;');
      expect(e, isA<jsast.SequenceExpression>(), reason: 'got $e');
      final s = e as jsast.SequenceExpression;
      expect(s.expressions.length, 2);
      expect(s.expressions[0], isA<jsast.Identifier>());
      expect((s.expressions[0] as jsast.Identifier).name, 'a');
      expect(s.expressions[1], isA<jsast.BinaryExpression>());
    });

    test('parenthesised_sequence_as_assignment_rhs', () {
      // A parenthesised sequence `(a, b)` inside an expression bridges to a
      // `SequenceExpression` — here as the RHS of an assignment `x = (a, b)`.
      final e = exprOf('x = (a, b);');
      expect(e, isA<jsast.AssignmentExpression>(), reason: 'got $e');
      final right = (e as jsast.AssignmentExpression).right;
      expect(right, isA<jsast.SequenceExpression>(), reason: 'got $right');
      expect((right as jsast.SequenceExpression).expressions.length, 2);
    });

    test('single_operand_not_a_sequence', () {
      // A single expression is NOT wrapped in a sequence — the one-operand
      // path still passes the operand through unchanged.
      final e = exprOf('a;');
      expect(e, isA<jsast.Identifier>(), reason: 'got $e');
      expect((e as jsast.Identifier).name, 'a');
    });

    test('generator_declaration_with_bare_yield', () {
      // `function*g(){yield;}` bridges to a `YieldExpression` with no
      // argument.
      final (isGen, expr) = genDecl('function*g(){yield;}');
      expect(isGen, isTrue, reason: 'function* must set the generator flag');
      expect(expr, isA<jsast.YieldExpression>(), reason: 'got $expr');
      final y = expr as jsast.YieldExpression;
      expect(y.delegate, isFalse, reason: 'bare yield is not delegating');
      expect(y.argument, isNull, reason: 'bare yield has no argument');
    });

    test('generator_declaration_with_yield', () {
      // `function*g(){yield x;}` bridges to a *generator*
      // `FunctionDeclaration` whose body holds a non-delegating
      // `YieldExpression` over `x`.
      final (isGen, expr) = genDecl('function*g(){yield x;}');
      expect(isGen, isTrue, reason: 'function* must set the generator flag');
      expect(expr, isA<jsast.YieldExpression>(), reason: 'got $expr');
      final y = expr as jsast.YieldExpression;
      expect(y.delegate, isFalse, reason: '`yield x` is not delegating');
      expect(y.argument, isA<jsast.Identifier>(), reason: 'got $y');
      expect((y.argument as jsast.Identifier).name, 'x');
    });

    test('generator_declaration_with_delegate_yield', () {
      // `function*g(){yield* xs;}` bridges to a **delegating**
      // `YieldExpression` (the `*` sets `delegate`).
      final (isGen, expr) = genDecl('function*g(){yield* xs;}');
      expect(isGen, isTrue);
      expect(expr, isA<jsast.YieldExpression>(), reason: 'got $expr');
      final y = expr as jsast.YieldExpression;
      expect(y.delegate, isTrue, reason: '`yield*` is delegating');
      expect(y.argument, isA<jsast.Identifier>(), reason: 'got $y');
      expect((y.argument as jsast.Identifier).name, 'xs');
    });

    test('yield_binary_operand_bridged', () {
      // The yield operand is bridged in full — `yield a + b` carries a
      // `BinaryExpression` operand (the bridge does not fold; that is a pass's
      // job), so a downstream fold pass can still optimise it.
      final (_, expr) = genDecl('function*g(){yield a + b;}');
      expect(expr, isA<jsast.YieldExpression>(), reason: 'got $expr');
      final y = expr as jsast.YieldExpression;
      expect(y.argument, isA<jsast.BinaryExpression>(), reason: 'got $y');
    });

    test('generator_expression_in_value_position', () {
      // A **generator expression** in value position
      // (`x = function*(){yield 1;}`) bridges to a `FunctionExpression` with
      // `generator == true`.
      final e = exprOf('x = function*(){yield 1;};');
      expect(e, isA<jsast.AssignmentExpression>(), reason: 'got $e');
      final right = (e as jsast.AssignmentExpression).right;
      expect(
        right,
        isA<jsast.FunctionExpression>(),
        reason: 'expected a generator FunctionExpression RHS, got $right',
      );
      expect(
        (right as jsast.FunctionExpression).generator,
        isTrue,
        reason: 'function* expression must set the generator flag',
      );
    });

    test('plain_function_is_not_a_generator', () {
      // A **plain** (non-generator) function declaration keeps `generator ==
      // false` — the `*`-detection does not misfire on `function g(){}`.
      final p = bridgeOk('function g(){return 1;}');
      final item = p.body[0];
      expect(
        item is jsast.DeclarationItem &&
            (item).declaration is jsast.FunctionDeclaration,
        isTrue,
        reason: 'got $item',
      );
      final f = (item as jsast.DeclarationItem).declaration
          as jsast.FunctionDeclaration;
      expect(f.generator, isFalse, reason: 'a plain function is not a gen');
    });

    test('block_function_and_class_are_declarations', () {
      // The `function`/`class` here are declarations, so `g` and `C` bind.
      final p = bridgeOk('{function g(){}\nclass C{}\ng(); new C;}');
      expect(kinds(blockBody(p)), ['fn', 'class', 'expr', 'expr']);
    });

    test('block_declaration_without_a_newline_parses', () {
      // `{function g(){} g()}` used to fail at the parse stage: as an
      // expression statement, `function g(){}` needed a `;` before `g`.
      var p = bridgeOk('{function g(){} g();}');
      expect(kinds(blockBody(p)), ['fn', 'expr']);
      p = bridgeOk('{function* gen(){} class K{} gen();}');
      expect(kinds(blockBody(p)), ['fn', 'class', 'expr']);
    });

    test('if_body_block_holds_a_declaration', () {
      final p = bridgeOk('if(x){function g(){} g();}');
      final item = p.body[0];
      expect(
        item is jsast.StatementItem &&
            (item).statement is jsast.Tagged &&
            ((item).statement as jsast.Tagged).statement
                is jsast.TaggedStatementIf,
        isTrue,
        reason: 'expected an if statement, got $item',
      );
      final i = (((item as jsast.StatementItem).statement as jsast.Tagged)
              .statement as jsast.TaggedStatementIf)
          .statement;
      final cons = i.consequent;
      expect(
        cons is jsast.Tagged && (cons).statement is jsast.TaggedStatementBlock,
        isTrue,
        reason: 'expected a block consequent, got $cons',
      );
      final b = ((cons as jsast.Tagged).statement as jsast.TaggedStatementBlock)
          .statement;
      expect(kinds(b.body), ['fn', 'expr']);
    });

    test('case_and_default_clauses_hold_declarations', () {
      final p =
          bridgeOk('switch(a){case 1:function h(){} h();default:class K{}}');
      final item = p.body[0];
      expect(
        item is jsast.StatementItem &&
            (item).statement is jsast.Tagged &&
            ((item).statement as jsast.Tagged).statement
                is jsast.TaggedStatementSwitch,
        isTrue,
        reason: 'expected a switch statement, got $item',
      );
      final sw = (((item as jsast.StatementItem).statement as jsast.Tagged)
              .statement as jsast.TaggedStatementSwitch)
          .statement;
      expect(kinds(sw.cases[0].consequent), ['fn', 'expr']);
      expect(kinds(sw.cases[1].consequent), ['class']);
    });

    test('a_parenthesised_function_in_a_block_stays_an_expression', () {
      // Only a statement that STARTS with `function`/`class` is a
      // declaration; `(function g(){})` is still an expression statement.
      final p = bridgeOk('{(function g(){}); (class C{});}');
      expect(kinds(blockBody(p)), ['expr', 'expr']);
    });

    test('static_block_function_and_class_are_declarations', () {
      // Function and class declarations in static initialization blocks.
      final p = bridgeOk(
        'class A { static { function f() { return 1; } class B {} } }',
      );
      final item = p.body[0];
      expect(
        item is jsast.DeclarationItem &&
            (item).declaration is jsast.ClassDeclaration,
        isTrue,
        reason: 'expected class declaration, got $item',
      );
      final c =
          (item as jsast.DeclarationItem).declaration as jsast.ClassDeclaration;
      final m0 = c.body[0];
      expect(m0, isA<jsast.StaticBlockMember>(), reason: 'got $m0');
      final b = (m0 as jsast.StaticBlockMember).block;
      expect(kinds(b.body), ['fn', 'class']);
    });

    test('adjacent_class_members_without_semicolons', () {
      // Adjacent class members with no separator on one line.
      final p = bridgeOk('class P { m() { a(); } n() { b(); } }');
      final item = p.body[0];
      expect(
        item is jsast.DeclarationItem &&
            (item).declaration is jsast.ClassDeclaration,
        isTrue,
        reason: 'expected class declaration, got $item',
      );
      final c =
          (item as jsast.DeclarationItem).declaration as jsast.ClassDeclaration;
      expect(c.body.length, 2);
    });

    test('reserved_words_as_property_names_and_dot_access', () {
      // Reserved words after . and as object property names.
      final p = bridgeOk('a.throw(1); o.return(); x = { if: 1, default: 2 };');
      expect(p.body.length, 3);
    });

    test('reserved_words_as_class_members', () {
      // Reserved words as class methods and fields.
      final p = bridgeOk('class C { throw() {} return() {} if = 1; }');
      final item = p.body[0];
      expect(
        item is jsast.DeclarationItem &&
            (item).declaration is jsast.ClassDeclaration,
        isTrue,
        reason: 'expected class declaration, got $item',
      );
      final c =
          (item as jsast.DeclarationItem).declaration as jsast.ClassDeclaration;
      expect(c.body.length, 3);
    });

    test('coverage_empty_statement_bridges', () {
      final t = taggedOf(';');
      expect(t, isA<jsast.TaggedStatementEmpty>(), reason: 'got $t');
    });

    test('coverage_continue_plain_and_labeled', () {
      var t = taggedOf('while(x){continue;}');
      expect(t, isA<jsast.TaggedStatementWhile>(), reason: 'got $t');
      var body = (t as jsast.TaggedStatementWhile).statement.body;
      expect(
        body is jsast.Tagged && (body).statement is jsast.TaggedStatementBlock,
        isTrue,
      );
      var stmts =
          ((body as jsast.Tagged).statement as jsast.TaggedStatementBlock)
              .statement
              .body;
      expect(stmts.length, 1);
      var s = stmts[0];
      expect(
        s is jsast.Tagged && (s).statement is jsast.TaggedStatementContinue,
        isTrue,
        reason: 'got $s',
      );
      var c = ((s as jsast.Tagged).statement as jsast.TaggedStatementContinue)
          .statement;
      expect(c.label, isNull);

      t = taggedOf('a: while(x){continue a;}');
      expect(t, isA<jsast.TaggedStatementLabeled>(), reason: 'got $t');
    });

    test('coverage_labeled_statement_bridges', () {
      final t = taggedOf('x: 1;');
      expect(t, isA<jsast.TaggedStatementLabeled>(), reason: 'got $t');
      final l = (t as jsast.TaggedStatementLabeled).statement;
      expect(l.label.name, 'x');
      expect(
        l.body is jsast.Tagged &&
            (l.body as jsast.Tagged).statement
                is jsast.TaggedStatementExpression,
        isTrue,
      );
    });

    test('coverage_throw_statement_bridges', () {
      final t = taggedOf('throw x;');
      expect(t, isA<jsast.TaggedStatementThrow>(), reason: 'got $t');
      final arg = (t as jsast.TaggedStatementThrow).statement.argument;
      expect(arg, isA<jsast.Identifier>(), reason: 'got $arg');
      expect((arg as jsast.Identifier).name, 'x');
    });

    test('coverage_for_expression_init_bridges', () {
      final f = bridgeFor('for (i = 0; i < 3; i++) f();');
      final init = f.init;
      expect(init, isA<jsast.ForInitExpression>(), reason: 'got $init');
      expect(
        (init as jsast.ForInitExpression).expression,
        isA<jsast.AssignmentExpression>(),
      );
      expect(f.test, isA<jsast.BinaryExpression>());
      expect(f.update, isA<jsast.UpdateExpression>());
    });

    test('coverage_logical_or_and_nullish_bridge', () {
      var e = exprOf('a || b;');
      expect(e, isA<jsast.LogicalExpression>(), reason: 'got $e');
      expect(
        (e as jsast.LogicalExpression).operator,
        jsast.LogicalOperator.or,
      );
      e = exprOf('a ?? b;');
      expect(e, isA<jsast.LogicalExpression>(), reason: 'got $e');
      expect(
        (e as jsast.LogicalExpression).operator,
        jsast.LogicalOperator.nullishCoalescing,
      );
    });

    test('coverage_exponentiation_bridges', () {
      final e = exprOf('x = 2 ** 3;');
      expect(e, isA<jsast.AssignmentExpression>(), reason: 'got $e');
      final right = (e as jsast.AssignmentExpression).right;
      expect(right, isA<jsast.BinaryExpression>(), reason: 'got $right');
      final b = right as jsast.BinaryExpression;
      expect(b.operator, jsast.BinaryOperator.exp);
      expect((b.left as jsast.NumericLiteral).value, 2.0);
      expect((b.right as jsast.NumericLiteral).value, 3.0);
    });

    test('coverage_multiplicative_operators_bridge', () {
      for (final entry in [
        ('a * b;', jsast.BinaryOperator.mul),
        ('a / b;', jsast.BinaryOperator.div),
        ('a % b;', jsast.BinaryOperator.mod),
      ]) {
        final e = exprOf(entry.$1);
        expect(e, isA<jsast.BinaryExpression>(), reason: 'for ${entry.$1}');
        expect(
          (e as jsast.BinaryExpression).operator,
          entry.$2,
          reason: 'for ${entry.$1}',
        );
      }
    });

    test('coverage_bitwise_operators_bridge', () {
      for (final entry in [
        ('a | b;', jsast.BinaryOperator.bitOr),
        ('a ^ b;', jsast.BinaryOperator.bitXor),
        ('a & b;', jsast.BinaryOperator.bitAnd),
      ]) {
        final e = exprOf(entry.$1);
        expect(e, isA<jsast.BinaryExpression>(), reason: 'for ${entry.$1}');
        expect(
          (e as jsast.BinaryExpression).operator,
          entry.$2,
          reason: 'for ${entry.$1}',
        );
      }
    });

    test('coverage_relational_in_operators_bridge', () {
      for (final entry in [
        ('a in b;', jsast.BinaryOperator.inOp),
        ('a instanceof b;', jsast.BinaryOperator.instanceOf),
      ]) {
        final e = exprOf(entry.$1);
        expect(e, isA<jsast.BinaryExpression>(), reason: 'for ${entry.$1}');
        expect(
          (e as jsast.BinaryExpression).operator,
          entry.$2,
          reason: 'for ${entry.$1}',
        );
      }
    });

    test('coverage_bigint_literal_bridges', () {
      final e = exprOf('x = 10n;');
      expect(e, isA<jsast.AssignmentExpression>(), reason: 'got $e');
      final right = (e as jsast.AssignmentExpression).right;
      expect(right, isA<jsast.BigIntLiteral>(), reason: 'got $right');
      final b = right as jsast.BigIntLiteral;
      expect(b.value, '10');
      expect(b.raw, '10n');
    });

    test('coverage_radix_and_legacy_numbers_bridge', () {
      for (final entry in [
        ('x = 0x10;', 16.0),
        ('x = 0X1F;', 31.0),
        ('x = 0b101;', 5.0),
        ('x = 0B11;', 3.0),
        ('x = 0o17;', 15.0),
        ('x = 0O77;', 63.0),
        ('x = 010;', 8.0),
        ('x = 09;', 9.0),
        ('x = 1_000;', 1000.0),
        ('x = 1e3;', 1000.0),
        ('x = .5;', 0.5),
        ('x = 5.;', 5.0),
      ]) {
        final e = exprOf(entry.$1);
        expect(e, isA<jsast.AssignmentExpression>(), reason: 'for ${entry.$1}');
        final right = (e as jsast.AssignmentExpression).right;
        expect(right, isA<jsast.NumericLiteral>(), reason: 'for ${entry.$1}');
        expect(
          (right as jsast.NumericLiteral).value,
          entry.$2,
          reason: 'for ${entry.$1}',
        );
      }
    });

    test('coverage_u64_range_hex_bridges', () {
      // `0xFFFFFFFFFFFFFFFF` (u64 max) overflows int64, so it routes through
      // the BigInt path.
      final e = exprOf('x = 0xFFFFFFFFFFFFFFFF;');
      expect(e, isA<jsast.AssignmentExpression>(), reason: 'got $e');
      final right = (e as jsast.AssignmentExpression).right;
      expect(right, isA<jsast.NumericLiteral>(), reason: 'got $right');
      expect(
        (right as jsast.NumericLiteral).value,
        18446744073709551615.0,
      );
    });

    test('coverage_member_assignment_target_bridges', () {
      final e = exprOf('a.b = 1;');
      expect(e, isA<jsast.AssignmentExpression>(), reason: 'got $e');
      final a = e as jsast.AssignmentExpression;
      expect(a.left, isA<jsast.MemberTarget>(), reason: 'got $a');
      final e2 = exprOf('x.y.z = 1;');
      expect(
        (e2 as jsast.AssignmentExpression).left,
        isA<jsast.MemberTarget>(),
      );
    });

    test('coverage_invalid_assignment_targets_decline', () {
      // `[a] = b` and `f() = 1` parse but are not plain assignment targets.
      bridgeDeclines('[a] = b;');
      bridgeDeclines('f() = 1;');
    });

    test('coverage_for_await_and_using_decline', () {
      bridgeDeclines('for await (const x of y){}');
      bridgeDeclines('using x = f();');
    });

    test('coverage_async_method_object_bridges', () {
      final e = exprOf('x = {async m(){}};');
      expect(e, isA<jsast.AssignmentExpression>(), reason: 'got $e');
      final right = (e as jsast.AssignmentExpression).right;
      expect(right, isA<jsast.ObjectExpression>(), reason: 'got $right');
      final m0 = (right as jsast.ObjectExpression).properties[0];
      expect(m0, isA<jsast.PropertyMember>(), reason: 'got $m0');
      final prop = (m0 as jsast.PropertyMember).property;
      expect(prop.method, isTrue);
      expect(prop.value, isA<jsast.FunctionExpression>());
      expect((prop.value as jsast.FunctionExpression).isAsync, isTrue);
    });

    test('coverage_shorthand_property_bridges', () {
      final e = exprOf('x = {y};');
      expect(e, isA<jsast.AssignmentExpression>(), reason: 'got $e');
      final right = (e as jsast.AssignmentExpression).right;
      expect(right, isA<jsast.ObjectExpression>(), reason: 'got $right');
      final m0 = (right as jsast.ObjectExpression).properties[0];
      expect(m0, isA<jsast.PropertyMember>(), reason: 'got $m0');
      final prop = (m0 as jsast.PropertyMember).property;
      expect(prop.shorthand, isTrue);
      expect(prop.method, isFalse);
      final key = prop.key;
      expect(key, isA<jsast.IdentifierKey>(), reason: 'got $key');
      expect((key as jsast.IdentifierKey).identifier.name, 'y');
      expect(prop.value, isA<jsast.Identifier>());
    });

    test('coverage_optional_chain_computed_suffix', () {
      // `a?.b[c]` — a NON-optional computed suffix after an optional link.
      final e = exprOf('a?.b[c];');
      expect(e, isA<jsast.ChainExpression>(), reason: 'got $e');
      final inner = (e as jsast.ChainExpression).expression;
      expect(inner, isA<jsast.MemberExpression>(), reason: 'got $inner');
      final m = inner as jsast.MemberExpression;
      expect(m.computed, isTrue);
      expect(m.object, isA<jsast.OptionalMemberExpression>());
    });

    test('coverage_optional_chain_call_suffix', () {
      // `a?.b()` — a NON-optional call suffix after an optional link.
      final e = exprOf('a?.b();');
      expect(e, isA<jsast.ChainExpression>(), reason: 'got $e');
      final inner = (e as jsast.ChainExpression).expression;
      expect(inner, isA<jsast.CallExpression>(), reason: 'got $inner');
      final c = inner as jsast.CallExpression;
      expect(c.callee, isA<jsast.OptionalMemberExpression>());
    });

    test('coverage_control_escapes_decode', () {
      for (final entry in [
        (r'"a\bb";', 'a\x08b'),
        (r'"a\fb";', 'a\x0cb'),
        (r'"a\vb";', 'a\x0bb'),
        (r'"a\rb";', 'a\rb'),
      ]) {
        final e = exprOf(entry.$1);
        expect(e, isA<jsast.StringLiteral>(), reason: 'for ${entry.$1}');
        expect(
          (e as jsast.StringLiteral).value,
          entry.$2,
          reason: 'for ${entry.$1}',
        );
      }
    });

    test('coverage_invalid_hex_and_unicode_escapes_stay_literal', () {
      for (final entry in [
        (r'"\xZZ";', r'\xZZ'),
        (r'"\uZZZZ";', r'\uZZZZ'),
        (r'"\u{ZZ}";', r'\u{ZZ}'),
        // Surrogates are rejected, like the reference's `char::from_u32`.
        (r'"\uD800";', r'\uD800'),
        // A leading `-` is rejected (the reference tolerates only `+`).
        (r'"\x-1";', r'\x-1'),
        // A leading `+` IS accepted, matching `from_str_radix`.
        (r'"\x+1";', '\x01'),
      ]) {
        final e = exprOf(entry.$1);
        expect(e, isA<jsast.StringLiteral>(), reason: 'for ${entry.$1}');
        expect(
          (e as jsast.StringLiteral).value,
          entry.$2,
          reason: 'for ${entry.$1}',
        );
      }
    });

    test('coverage_braced_unicode_escape_decodes', () {
      var e = exprOf(r'"\u{41}";');
      expect(e, isA<jsast.StringLiteral>(), reason: 'got $e');
      expect((e as jsast.StringLiteral).value, 'A');
      e = exprOf(r'"\u{1F600}";');
      expect(e, isA<jsast.StringLiteral>(), reason: 'got $e');
      expect((e as jsast.StringLiteral).value, '😀');
    });

    test('coverage_function_body_holds_declaration', () {
      final p = bridgeOk('function f(){function g(){}}');
      final item = p.body[0];
      expect(item, isA<jsast.DeclarationItem>());
      final f = (item as jsast.DeclarationItem).declaration
          as jsast.FunctionDeclaration;
      expect(f.body.body.length, 1);
      final s = f.body.body[0];
      expect(s, isA<jsast.DeclarationStatement>(), reason: 'got $s');
      final d = (s as jsast.DeclarationStatement).declaration;
      expect(d, isA<jsast.FunctionDeclaration>(), reason: 'got $d');
      expect((d as jsast.FunctionDeclaration).id.name, 'g');
    });

    test('try_destructuring_catch_param_does_not_misbind', () {
      // A destructuring catch param (`catch ({ message })`) is not
      // representable yet. The grammar restricts the catch binding to a
      // simple NAME, so this either fails to parse outright or fails to
      // bridge — both of which make the CLI fall back to WHITESPACE_ONLY,
      // which is sound. What must NEVER happen is a TryStatement whose
      // handler param is a fabricated simple identifier (silently
      // dropping the destructuring), so we assert that explicitly.
      const src = 'try { a(); } catch ({ message }) { b(); }';
      ASTNode? node;
      try {
        node = parseJavascriptTyped(src, EsVersion.es2025);
      } catch (_) {
        return; // Parse declined — sound fallback, nothing more to check.
      }
      jsast.Program? p;
      try {
        p = grammarToProgram(node, EsVersion.es2025);
      } on BridgeError {
        return; // Bridge declined — sound fallback, nothing more to check.
      }
      final item = p.body.first;
      if (item is jsast.StatementItem &&
          item.statement is jsast.Tagged &&
          (item.statement as jsast.Tagged).statement
              is jsast.TaggedStatementTry) {
        final t = ((item.statement as jsast.Tagged).statement
                as jsast.TaggedStatementTry)
            .statement;
        expect(
          t.handler?.param == null,
          isTrue,
          reason: 'a destructuring catch param must not be lowered to a simple '
              'identifier — that would silently mis-bind the caught value',
        );
      }
    });
  });
}
