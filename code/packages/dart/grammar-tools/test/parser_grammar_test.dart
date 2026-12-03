import 'dart:io';

import 'package:coding_adventures_grammar_tools/grammar_tools.dart';
import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';

T _expectThrows<T extends Object>(void Function() body) {
  try {
    body();
  } on T catch (err) {
    return err;
  }
  throw BootstrapAssertionError('expected $T to be thrown');
}

Future<void> main(List<String> args) async {
  final suite = Suite()
    ..add('parse-parser-grammar/sequences-and-alternations', (ctx) {
      final grammar = parseParserGrammar(
        'assignment = NAME EQUALS NUMBER | STRING ;',
      );
      final rule = grammar.rules.single;
      expect(rule.name).toBe('assignment');
      expect(rule.body).toBeInstanceOf<Alternation>();
      return const Pass();
    })
    ..add('parse-parser-grammar/repetition-optional-grouping-lookahead',
        (ctx) {
      final grammar = parseParserGrammar(
        'expression = term { ( PLUS | MINUS ) term } [ SEMI ] &EOF ;',
      );
      final rule = grammar.rules.single;
      final body = rule.body as Sequence;

      expect(body.elements[1]).toBeInstanceOf<Repetition>();
      expect(body.elements[2]).toBeInstanceOf<Optional>();
      expect(body.elements[3]).toBeInstanceOf<PositiveLookahead>();
      return const Pass();
    })
    ..add('parse-parser-grammar/separated-repetition-one-or-more', (ctx) {
      final grammar = parseParserGrammar('args = { expression // COMMA }+ ;');
      final rule = grammar.rules.single;
      const expected = SeparatedRepetition(
        element: RuleReference('expression', isToken: false),
        separator: RuleReference('COMMA', isToken: true),
        atLeastOne: true,
      );
      expect(rule.body == expected).toBeTruthy();
      return const Pass();
    })
    ..add('parse-parser-grammar/version-magic-comments', (ctx) {
      final grammar = parseParserGrammar('''
# @version 2
program = NUMBER ;
''');
      expect(grammar.version).toBe(2);
      return const Pass();
    })
    ..add('parse-parser-grammar/throws-on-malformed-grammar', (ctx) {
      _expectThrows<ParserGrammarError>(
        () => parseParserGrammar('program = NUMBER'),
      );
      return const Pass();
    })
    ..add('validate-parser-grammar/undefined-and-unreachable-rules', (ctx) {
      final grammar = parseParserGrammar('''
program = expression ;
expression = NUMBER ;
unused = STRING ;
''');

      final issues = validateParserGrammar(grammar, tokenNames: {'NUMBER'});

      expect(issues).toContain("Undefined token reference: 'STRING'");
      expect(
        issues.any(
          (issue) =>
              issue.contains("Rule 'unused' is defined but never referenced"),
        ),
      ).toBeTruthy();
      return const Pass();
    });

  exitCode = await runMain(suite, args);
}
