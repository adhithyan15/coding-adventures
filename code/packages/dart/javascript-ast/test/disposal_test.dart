/// Mirror of the reference crate's `disposal.rs` test: disposing
/// a deep mixed tree returns (in Dart there is no recursive drop to
/// overflow — the collector reclaims the unreferenced tree — so the
/// port asserts the call completes on the same shape).
library;

import 'package:coding_adventures_javascript_ast/javascript_ast.dart';
import 'package:coding_adventures_javascript_tokens/javascript_tokens.dart';
import 'package:test/test.dart';

void main() {
  test('dispose_deep_mixed_families_and_wide_lists', () {
    // The deep child alternates among parameter defaults, computed
    // member keys, templates, optional-call arguments and array
    // slots; the wide tail carries thousands of siblings.
    Expression leaf() => const NumericLiteral(value: 1, raw: '1');
    Expression expression = leaf();
    for (var index = 0; index < 4096; index++) {
      switch (index % 5) {
        case 0:
          expression = ArrowFunctionExpression(
            params: [
              AssignmentParam(AssignmentPattern(
                left: const Identifier(name: 'p'),
                right: expression,
              ))
            ],
            body: ConciseBody(leaf()),
            isAsync: false,
          );
        case 1:
          expression = MemberExpression(
            object: expression,
            property: leaf(),
            computed: true,
          );
        case 2:
          expression = TemplateLiteral(
            quasis: const [
              TemplateElement(raw: 'a', cooked: 'a', tail: false),
              TemplateElement(raw: 'b', cooked: 'b', tail: true),
            ],
            expressions: [expression],
          );
        case 3:
          expression = OptionalCallExpression(
            callee: expression,
            arguments: [leaf()],
          );
        default:
          expression = ArrayExpression(elements: [expression]);
      }
    }
    final wide = BlockStatement(body: [
      for (var i = 0; i < 2000; i++)
        Statement.expressionStatement(ExpressionStatement(expression: leaf()))
    ]);
    final program =
        Program.untraced(EsVersion.es2025, SourceType.script).withBody([
      StatementItem(Statement.expressionStatement(ExpressionStatement(
        expression: expression,
      ))),
      StatementItem(Statement.blockStatement(wide)),
    ]);
    disposeProgram(program);
  });
}
