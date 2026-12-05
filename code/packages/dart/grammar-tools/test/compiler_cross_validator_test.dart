import 'dart:io';

import 'package:coding_adventures_grammar_tools/grammar_tools.dart';
import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';

Future<void> main(List<String> args) async {
  final suite = Suite()
    ..add('cross-validate/flags-missing-and-unused-tokens', (ctx) {
      final tokenGrammar = parseTokenGrammar('''
STRING_DQ = /"[^"]*"/ -> STRING
UNUSED = "~"
''');
      final parserGrammar = parseParserGrammar(
        'program = STRING EOF MISSING ;',
      );

      final issues = crossValidate(tokenGrammar, parserGrammar);
      expect(issues).toContain(
        "Error: Grammar references token 'MISSING' which is not defined in the tokens file",
      );
      expect(issues).toContain(
        "Warning: Token 'UNUSED' (line 2) is defined but never used in the grammar",
      );
      return const Pass();
    })
    ..add('compiler/compiles-token-grammar', (ctx) {
      final grammar = parseTokenGrammar('NUMBER = /[0-9]+/');
      final source = compileTokenGrammar(grammar, sourceFile: 'json.tokens');

      expect(source).toContain('AUTO-GENERATED FILE');
      expect(source).toContain('TokenGrammar(');
      expect(source).toContain('json.tokens');
      return const Pass();
    })
    ..add('compiler/escapes-dollar-signs', (ctx) {
      // JSON escaping (the emitter's string strategy) leaves `$` bare,
      // which Dart would read as interpolation. Every `$` must come out
      // as `\$` so generated files always parse.
      final grammar = parseTokenGrammar(r'''
DOLLAR_EQUALS = "$="
BAD_STRING = /"[^"]*$/
''');
      final source = compileTokenGrammar(grammar);
      expect(source).toContain(r'pattern: "\$="');
      expect(source).toContain(r'pattern: "\"[^\"]*\$"');
      expect(source).not.toContain(r'"$="');
      return const Pass();
    })
    ..add('compiler/compiles-parser-grammar', (ctx) {
      final grammar = parseParserGrammar('program = NUMBER ;');
      final source = compileParserGrammar(grammar, sourceFile: 'json.grammar');

      expect(source).toContain('ParserGrammar(');
      expect(source).toContain('RuleReference("NUMBER"');
      expect(source).toContain('json.grammar');
      return const Pass();
    })
    ..add('compiler/empty-start-mode-and-transitions', (ctx) {
      final grammar = parseTokenGrammar('NUMBER = /[0-9]+/');
      final source = compileTokenGrammar(grammar);

      expect(source).toContain('startMode: null');
      expect(source).toContain('transitions: const []');
      return const Pass();
    })
    ..add('compiler/groups-start-mode-and-transitions', (ctx) {
      final grammar = parseTokenGrammar('''
NAME = /[a-z]+/
group div:
  SLASH = "/"
start_mode: div
transitions:
  on NAME if space_before -> set-mode div
  on SLASH -> set-mode default, enable-skip
''');
      final source = compileTokenGrammar(grammar);

      expect(source).toContain('startMode: "div"');
      expect(source).toContain(
        'ModeTransition(onTokens: ["NAME"], onValue: null, inMode: null, '
        'conditions: [TransitionCondition.spaceBefore], '
        'actions: [SetMode("div")], lineNumber: 6)',
      );
      expect(source).toContain(
        'actions: [SetMode("default"), const EnableSkip()], lineNumber: 7',
      );
      expect(source).toContain('"div": PatternGroup(');
      return const Pass();
    })
    ..add('compiler/emits-every-condition-and-action', (ctx) {
      final grammar = parseTokenGrammar('''
NAME = /[a-z]+/
BANG = "!"
group div:
  SLASH = "/"
transitions:
  on NAME if space_before && !space_before && space_after && !space_after && line_start && !line_start -> set-mode div, push div, pop, enable-skip, disable-skip
  on BANG -> refuse
''');
      final source = compileTokenGrammar(grammar);

      for (final condition in [
        'spaceBefore',
        'noSpaceBefore',
        'spaceAfter',
        'noSpaceAfter',
        'lineStart',
        'notLineStart',
      ]) {
        expect(source).toContain('TransitionCondition.$condition');
      }
      for (final action in [
        'SetMode("div")',
        'PushRegion("div")',
        'const PopRegion()',
        'const EnableSkip()',
        'const DisableSkip()',
        'const RefuseToken()',
      ]) {
        expect(source).toContain(action);
      }
      return const Pass();
    });

  exitCode = await runMain(suite, args);
}
