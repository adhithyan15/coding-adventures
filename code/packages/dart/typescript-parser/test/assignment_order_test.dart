// assignment_expression ordering (#22207).
//
// The grammar parser is an ordered-choice packrat PEG: an alternation
// commits to the FIRST alternative that matches and never revisits that
// choice when a later token fails. ts1.0, ts2.0, ts3.0, ts5.0 and ts5.8
// listed conditional_expression first, so in `x = 5;` the conditional
// matched `x`, the alternation was done, and the statement then failed at
// `=`. The conditional also matches a prefix of `(a) => a` and `x as T`, so
// arrows, `as` and `satisfies` were unreachable in ts3.0-ts5.8 (ts4.0
// included).
//
// The grammars now list the assignment form first and the conditional
// last. Which versions have which form:
//
//   form                          versions
//   ----------------------------  ---------------
//   x = 5;  a.b = c;  ...         all six
//   x ??= y;                      ts5.0, ts5.8
//   (a) => a                      ts2.0 and later
//   async arrow, as, satisfies    ts3.0 and later
//
// The negative control moves the conditional back to the front of each
// embedded grammar and checks that `x = 5;` fails again.

import 'package:coding_adventures_grammar_tools/grammar_tools.dart';
import 'package:coding_adventures_parser/parser.dart' show GrammarParser;
import 'package:coding_adventures_typescript_lexer/coding_adventures_typescript_lexer.dart'
    show tokenizeTypescript;
import 'package:coding_adventures_typescript_parser/coding_adventures_typescript_parser.dart';
import 'package:test/test.dart';

const _versions = ['ts1.0', 'ts2.0', 'ts3.0', 'ts4.0', 'ts5.0', 'ts5.8'];
const _ts2Plus = ['ts2.0', 'ts3.0', 'ts4.0', 'ts5.0', 'ts5.8'];
const _ts3Plus = ['ts3.0', 'ts4.0', 'ts5.0', 'ts5.8'];

/// Every node whose rule is [ruleName], depth first.
List<ASTNode> _findNodes(ASTNode node, String ruleName) => [
      if (node.ruleName == ruleName) node,
      for (final child in node.children)
        if (child is ASTNode) ..._findNodes(child, ruleName),
    ];

/// Every assignment_expression built by the assignment form, i.e. whose
/// first child is the left_hand_side_expression.
List<ASTNode> _assignmentNodes(ASTNode ast) => [
      for (final node in _findNodes(ast, 'assignment_expression'))
        if (node.children.first case final ASTNode first
            when first.ruleName == 'left_hand_side_expression')
          node,
    ];

/// A copy of [grammar] with conditional_expression moved back to the front
/// of assignment_expression, the order ts5.8 had before #22207.
ParserGrammar _conditionalFirst(ParserGrammar grammar) {
  GrammarRule reorder(GrammarRule rule) {
    if (rule.name != 'assignment_expression') return rule;
    final choices = (rule.body as Alternation).choices;
    bool isConditional(GrammarElement c) =>
        c is RuleReference && c.name == 'conditional_expression';
    final conditional = choices.singleWhere(isConditional);
    return GrammarRule(
      name: rule.name,
      body: Alternation(choices: [
        conditional,
        ...choices.where((c) => !isConditional(c)),
      ]),
      lineNumber: rule.lineNumber,
    );
  }

  return ParserGrammar(
    version: grammar.version,
    rules: [for (final rule in grammar.rules) reorder(rule)],
  );
}

void main() {
  group('assignment_expression order (#22207)', () {
    test('assignments parse under every version', () {
      const cases = <(String, List<String>)>[
        ('x = 5;', _versions),
        ('a.b = c;', _versions),
        ('a[i] += 1;', _versions),
        ('x = y = z;', _versions),
        ('x ??= y;', ['ts5.0', 'ts5.8']),
      ];
      for (final (source, versions) in cases) {
        for (final version in versions) {
          final nodes =
              _assignmentNodes(parseTypescript(source, version: version));
          expect(nodes, isNotEmpty, reason: '$version: $source');
          expect((nodes.first.children[1] as ASTNode).ruleName,
              'assignment_operator',
              reason: '$version: $source');
        }
      }
    });

    test('a chained assignment nests to the right', () {
      for (final version in _versions) {
        final nodes =
            _assignmentNodes(parseTypescript('x = y = z;', version: version));
        expect(nodes, hasLength(2), reason: version);
        expect(identical(nodes[0].children[2], nodes[1]), isTrue,
            reason: version);
      }
    });

    test('the other alternatives still parse', () {
      const cases = <(String, String, List<String>)>[
        ('a ? b : c;', 'conditional_expression', _versions),
        ('(a) => a;', 'arrow_function', _ts2Plus),
        ('a => a;', 'arrow_function', _ts2Plus),
        ('x = (a) => a;', 'arrow_function', _ts2Plus),
        ('async (a) => a;', 'async_arrow_function', _ts3Plus),
        ('function* g() { yield x; }', 'yield_expression', _ts3Plus),
        ('x as T;', 'ts_as_expression', _ts3Plus),
        ('x satisfies T;', 'ts_satisfies_expression', _ts3Plus),
        ('x = y as T;', 'ts_as_expression', _ts3Plus),
      ];
      for (final (source, rule, versions) in cases) {
        for (final version in versions) {
          expect(_findNodes(parseTypescript(source, version: version), rule),
              isNotEmpty,
              reason: '$version: $source has no $rule');
        }
      }
      // A conditional is not mistaken for an assignment.
      for (final version in _versions) {
        expect(
            _assignmentNodes(parseTypescript('a ? b : c;', version: version)),
            isEmpty,
            reason: version);
      }
    });

    test('negative control: the conditional-first order fails x = 5;', () {
      for (final version in _versions) {
        final legacy =
            _conditionalFirst(loadTypescriptParserGrammar(version: version));
        ASTNode parse(String source) =>
            GrammarParser(tokenizeTypescript(source, version: version), legacy)
                .parse();
        expect(() => parse('x = 5;'), throwsA(anything), reason: version);
        // The rebuilt grammar is otherwise intact.
        expect(parse('a ? b : c;').ruleName, 'program', reason: version);
      }
    });
  });
}
