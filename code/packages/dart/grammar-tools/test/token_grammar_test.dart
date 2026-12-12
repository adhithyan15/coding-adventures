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
  String patternOf(String body) =>
      parseTokenGrammar('X = /$body/').definitions.single.pattern;

  final suite = Suite()
    ..add('parse-token-grammar/regex-and-literal-definitions', (ctx) {
      final grammar = parseTokenGrammar('''NUMBER = /[0-9]+/
PLUS = "+"
''');

      expect(grammar.definitions.length).toBe(2);
      const expectedFirst = TokenDefinition(
        name: 'NUMBER',
        pattern: '[0-9]+',
        isRegex: true,
        lineNumber: 1,
      );
      expect(grammar.definitions.first == expectedFirst).toBeTruthy();
      expect(grammar.definitions[1].isRegex).toBeFalsy();
      expect(grammar.definitions[1].pattern).toBe('+');
      return const Pass();
    })
    ..add('parse-token-grammar/literals-end-at-first-quote', (ctx) {
      // No lane unescapes literal bodies, so the closer is the first
      // `"` — `"\"` is the one-backslash pattern (apl.tokens SCAN),
      // exactly like the Rust (`rest.find('"')`) and Go
      // (`strings.Index`) parsers. Escape-skipping would reject it.
      final grammar = parseTokenGrammar(r'SCAN = "\"');
      expect(grammar.definitions.length).toBe(1);
      expect(grammar.definitions.first.isRegex).toBeFalsy();
      expect(grammar.definitions.first.pattern).toBe(r'\');
      return const Pass();
    })
    ..add('parse-token-grammar/keywords-reserved-skip-errors-aliases', (ctx) {
      final grammar = parseTokenGrammar('''
NAME = /[a-z]+/
STRING_DQ = /"[^"]*"/ -> STRING
mode: indentation
escapes: none
case_sensitive: false
keywords:
  if
reserved:
  class
skip:
  SPACE = /[ \t]+/
errors:
  BAD = /@+/
context_keywords:
  async
soft_keywords:
  match
''');

      expect(grammar.mode).toBe('indentation');
      expect(grammar.escapeMode).toBe('none');
      expect(grammar.caseSensitive).toBeFalsy();
      expect(grammar.keywords).toEqual(['if']);
      expect(grammar.reservedKeywords).toEqual(['class']);
      expect(grammar.skipDefinitions.single.name).toBe('SPACE');
      expect(grammar.errorDefinitions.single.name).toBe('BAD');
      expect(grammar.contextKeywords).toEqual(['async']);
      expect(grammar.softKeywords).toEqual(['match']);
      expect(grammar.definitions[1].alias).toBe('STRING');
      return const Pass();
    })
    ..add('parse-token-grammar/pattern-groups', (ctx) {
      final grammar = parseTokenGrammar('''
TEXT = /[^<]+/
group tag:
  TAG_NAME = /[a-z]+/
  EQUALS = "="
''');

      expect(grammar.groups.keys.toList()).toEqual(['tag']);
      expect(grammar.groups['tag']!.definitions.length).toBe(2);
      return const Pass();
    })
    ..add('parse-token-grammar/malformed-definitions-line-numbers', (ctx) {
      final err = _expectThrows<TokenGrammarError>(
        () => parseTokenGrammar('NUMBER /[0-9]+/'),
      );
      expect(err.lineNumber).toBe(1);
      return const Pass();
    })
    ..add('validate-token-grammar/duplicate-names-and-invalid-mode', (ctx) {
      final grammar = parseTokenGrammar('''
name = /[a-z]+/
name = /[a-z0-9]+/
mode: weird
''');

      final issues = validateTokenGrammar(grammar);
      expect(
        issues.any((issue) => issue.contains('Duplicate token name')),
      ).toBeTruthy();
      expect(
        issues.any((issue) => issue.contains("Unknown lexer mode 'weird'")),
      ).toBeTruthy();
      expect(
        issues.any(
          (issue) => issue.contains("Token name 'name' should be UPPER_CASE"),
        ),
      ).toBeTruthy();
      return const Pass();
    })
    ..add('validate-token-grammar/includes-aliases-in-token-names', (ctx) {
      final grammar = parseTokenGrammar('STRING_DQ = /"[^"]*"/ -> STRING');
      final names = grammar.tokenNames();
      expect(names).toContain('STRING_DQ');
      expect(names).toContain('STRING');
      final effective = grammar.effectiveTokenNames();
      expect(effective.length == 1 && effective.contains('STRING')).toBeTruthy();
      return const Pass();
    })
    ..add('transitions-section/parses-start-mode', (ctx) {
      final grammar = parseTokenGrammar('start_mode: div\nNAME = /[a-z]+/\n');
      expect(grammar.startMode).toBe('div');
      return const Pass();
    })
    ..add('transitions-section/start-mode-defaults-null', (ctx) {
      final grammar = parseTokenGrammar('NAME = /[a-z]+/\n');
      expect(grammar.startMode).toBeNull();
      expect(grammar.transitions).toHaveLength(0);
      return const Pass();
    })
    ..add('transitions-section/missing-start-mode-name', (ctx) {
      final err = _expectThrows<TokenGrammarError>(
        () => parseTokenGrammar('start_mode:\n'),
      );
      expect(err.message).toContain("Missing mode name after 'start_mode:'");
      return const Pass();
    })
    ..add('transitions-section/simple-set-mode-rule', (ctx) {
      final grammar = parseTokenGrammar('''
NAME = /[a-z]+/
group div:
  SLASH = "/"
transitions:
  on NAME -> set-mode div
''');
      expect(grammar.transitions.length).toBe(1);
      const expected = ModeTransition(
        onTokens: ['NAME'],
        actions: [SetMode('div')],
        lineNumber: 5,
      );
      expect(grammar.transitions.first == expected).toBeTruthy();
      return const Pass();
    })
    ..add('transitions-section/alternation-guards-conditions', (ctx) {
      final grammar = parseTokenGrammar('''
NAME = /[a-z]+/
group div:
  SLASH = "/"
keywords:
  return
transitions:
  on (NAME | NUMBER) in default if space_before && !line_start -> push div, disable-skip
  on KEYWORD="return" -> set-mode div
''');
      expect(grammar.transitions.length).toBe(2);
      final first = grammar.transitions[0];
      expect(first.onTokens).toEqual(['NAME', 'NUMBER']);
      expect(first.inMode).toBe('default');
      expect(first.conditions).toEqual([
        TransitionCondition.spaceBefore,
        TransitionCondition.notLineStart,
      ]);
      expect(
        first.actions.length == 2 &&
            first.actions[0] == PushRegion('div') &&
            first.actions[1] == DisableSkip(),
      ).toBeTruthy();
      final second = grammar.transitions[1];
      expect(second.onTokens).toEqual(['KEYWORD']);
      expect(second.onValue).toBe('return');
      expect(
        second.actions.length == 1 && second.actions[0] == SetMode('div'),
      ).toBeTruthy();
      return const Pass();
    })
    ..add('transitions-section/pop-enable-skip-and-refuse', (ctx) {
      final grammar = parseTokenGrammar('''
NAME = /[a-z]+/
BANG = "!"
transitions:
  on NAME -> pop, enable-skip
  on BANG -> refuse
''');
      expect(
        grammar.transitions[0].actions.length == 2 &&
            grammar.transitions[0].actions[0] == PopRegion() &&
            grammar.transitions[0].actions[1] == EnableSkip(),
      ).toBeTruthy();
      expect(
        grammar.transitions[1].actions.length == 1 &&
            grammar.transitions[1].actions[0] == RefuseToken(),
      ).toBeTruthy();
      return const Pass();
    })
    ..add('transitions-section/missing-arrow-error', (ctx) {
      final err = _expectThrows<TokenGrammarError>(
        () => parseTokenGrammar('NAME = /[a-z]+/\ntransitions:\n  on NAME\n'),
      );
      expect(err.message).toContain("missing '->'");
      return const Pass();
    })
    ..add('transitions-section/missing-on-prefix-error', (ctx) {
      final err = _expectThrows<TokenGrammarError>(
        () => parseTokenGrammar(
          'NAME = /[a-z]+/\ntransitions:\n  NAME -> set-mode div\n',
        ),
      );
      expect(err.message).toContain("must start with 'on '");
      return const Pass();
    })
    ..add('transitions-section/empty-actions-error', (ctx) {
      final err = _expectThrows<TokenGrammarError>(
        () => parseTokenGrammar(
          'NAME = /[a-z]+/\ntransitions:\n  on NAME ->\n',
        ),
      );
      expect(err.message).toContain('no actions');
      return const Pass();
    })
    ..add('transitions-section/unknown-action-error', (ctx) {
      final err = _expectThrows<TokenGrammarError>(
        () => parseTokenGrammar(
          'NAME = /[a-z]+/\ntransitions:\n  on NAME -> explode\n',
        ),
      );
      expect(err.message).toContain("Unknown transition action 'explode'");
      return const Pass();
    })
    ..add('transitions-section/refuse-with-other-actions-error', (ctx) {
      final err = _expectThrows<TokenGrammarError>(
        () => parseTokenGrammar(
          'NAME = /[a-z]+/\ntransitions:\n  on NAME -> refuse, pop\n',
        ),
      );
      expect(err.message).toContain(
        "'refuse' must be a transition rule's only action",
      );
      return const Pass();
    })
    ..add('transitions-section/unknown-condition-error', (ctx) {
      final err = _expectThrows<TokenGrammarError>(
        () => parseTokenGrammar(
          'NAME = /[a-z]+/\ntransitions:\n  on NAME if soggy -> pop\n',
        ),
      );
      expect(err.message).toContain("Unknown transition condition 'soggy'");
      return const Pass();
    })
    ..add('transitions-section/if-inside-quotes-does-not-split', (ctx) {
      // `KEYWORD="if"` must not treat the quoted `if` as a condition
      // clause; the rule has no conditions and one value guard.
      final grammar = parseTokenGrammar('''
NAME = /[a-z]+/
keywords:
  if
transitions:
  on KEYWORD="if" -> pop
''');
      expect(grammar.transitions.length).toBe(1);
      final rule = grammar.transitions.first;
      expect(rule.onTokens).toEqual(['KEYWORD']);
      expect(rule.onValue).toBe('if');
      expect(rule.conditions).toHaveLength(0);
      return const Pass();
    })
    ..add('transitions-section/reserved-section-names-not-group-names', (ctx) {
      for (final name in ['transitions', 'modes', 'start_mode']) {
        final err = _expectThrows<TokenGrammarError>(
          () => parseTokenGrammar('group $name:\n  X = "x"\n'),
        );
        expect(err.message).toContain('Reserved group name');
      }
      return const Pass();
    })
    ..add('transitions-validation/undeclared-start-mode', (ctx) {
      final grammar = parseTokenGrammar('start_mode: nope\nNAME = /[a-z]+/\n');
      expect(validateTokenGrammar(grammar)).toContain(
        "start_mode 'nope' is not 'default' or a declared group",
      );
      return const Pass();
    })
    ..add('transitions-validation/too-many-rules-cap', (ctx) {
      final grammar = TokenGrammar(
        definitions: [
          const TokenDefinition(
            name: 'NAME',
            pattern: '[a-z]+',
            isRegex: true,
            lineNumber: 1,
          ),
        ],
        transitions: [
          for (var i = 0; i < maxTransitions + 1; i++)
            ModeTransition(
              onTokens: ['NAME'],
              actions: [SetMode('default')],
              lineNumber: i,
            ),
        ],
      );
      expect(
        validateTokenGrammar(grammar).any(
          (issue) => issue.contains('Too many transition rules'),
        ),
      ).toBeTruthy();
      return const Pass();
    })
    ..add('transitions-validation/indentation-rejects-refuse-and-conditions',
        (ctx) {
      final grammar = parseTokenGrammar('''
mode: indentation
NAME = /[a-z]+/
BANG = "!"
transitions:
  on BANG -> refuse
  on NAME if space_before -> pop
''');
      final issues = validateTokenGrammar(grammar);
      expect(
        issues
            .where((issue) => issue.contains('do not apply transitions'))
            .length,
      ).toBe(2);
      return const Pass();
    })
    ..add('transitions-validation/unknown-trigger', (ctx) {
      final grammar = parseTokenGrammar('''
NAME = /[a-z]+/
transitions:
  on BOGUS -> pop
''');
      expect(validateTokenGrammar(grammar)).toContain(
        "Transition trigger 'BOGUS' (line 3) is not a token this grammar can emit",
      );
      return const Pass();
    })
    ..add('transitions-validation/builtin-and-keyword-triggers-pass', (ctx) {
      final grammar = parseTokenGrammar('''
NAME = /[a-z]+/
BANG = "!"
keywords:
  return
transitions:
  on NEWLINE -> pop
  on KEYWORD="return" -> pop
''');
      expect(validateTokenGrammar(grammar)).toHaveLength(0);
      return const Pass();
    })
    ..add('transitions-validation/empty-trigger-set-error', (ctx) {
      final err = _expectThrows<TokenGrammarError>(
        () => parseTokenGrammar(
          'NAME = /[a-z]+/\ntransitions:\n  on () -> pop\n',
        ),
      );
      expect(err.message).toContain('no trigger tokens');
      return const Pass();
    })
    ..add('transitions-validation/all-empty-actions-error', (ctx) {
      final err = _expectThrows<TokenGrammarError>(
        () => parseTokenGrammar(
          'NAME = /[a-z]+/\ntransitions:\n  on NAME -> ,\n',
        ),
      );
      expect(err.message).toContain('no valid actions');
      return const Pass();
    })
    ..add('transitions-validation/alias-triggers-validate-clean', (ctx) {
      final grammar = parseTokenGrammar('''
STRING_DQ = /"[^"]*"/ -> STRING
transitions:
  on STRING -> pop
''');
      expect(validateTokenGrammar(grammar)).toHaveLength(0);
      return const Pass();
    })
    ..add('transitions-validation/equality-hashing-printing', (ctx) {
      const actions = [
        SetMode('div'),
        PushRegion('tag'),
        PopRegion(),
        EnableSkip(),
        DisableSkip(),
        RefuseToken(),
      ];
      for (var i = 0; i < actions.length; i++) {
        for (var j = 0; j < actions.length; j++) {
          expect(actions[i] == actions[j]).toBe(i == j);
        }
      }
      expect(SetMode('div') == SetMode('re')).toBeFalsy();
      expect(PushRegion('a') == PushRegion('b')).toBeFalsy();
      for (final action in actions) {
        expect(action.hashCode).toBeInstanceOf<int>();
        expect(action.toString().isNotEmpty).toBeTruthy();
      }
      const rule = ModeTransition(
        onTokens: ['NAME'],
        actions: [SetMode('div')],
        lineNumber: 1,
      );
      expect(rule.hashCode).toBeInstanceOf<int>();
      const otherRule = ModeTransition(
        onTokens: ['OTHER'],
        actions: [SetMode('div')],
        lineNumber: 1,
      );
      expect(rule == otherRule).toBeFalsy();
      return const Pass();
    })
    ..add('transitions-validation/undeclared-guard-and-target-modes', (ctx) {
      final grammar = parseTokenGrammar('''
NAME = /[a-z]+/
transitions:
  on NAME in nowhere -> set-mode elsewhere
''');
      final issues = validateTokenGrammar(grammar);
      expect(issues).toContain(
        "Transition guard 'in nowhere' (line 3) names an undeclared mode",
      );
      expect(issues).toContain(
        "Transition action targets undeclared mode 'elsewhere' (line 3)",
      );
      return const Pass();
    })
    ..add('inline-flag-groups/expands-case-insensitive-literals', (ctx) {
      expect(patternOf('(?i:erDiagram)'))
          .toBe('(?:[eE][rR][dD][iI][aA][gG][rR][aA][mM])');
      return const Pass();
    })
    ..add('inline-flag-groups/leaves-escapes-and-structure-alone', (ctx) {
      expect(patternOf(r'(?i:\|\||only[ \t]+one)'))
          .toBe(r'(?:\|\||[oO][nN][lL][yY][ \t]+[oO][nN][eE])');
      return const Pass();
    })
    ..add('inline-flag-groups/expands-letter-ranges-and-singles', (ctx) {
      expect(patternOf('(?i:[a-z]+)')).toBe('(?:[a-zA-Z]+)');
      expect(patternOf('(?i:[^A-Z])')).toBe('(?:[^A-Za-z])');
      expect(patternOf('(?i:[ab])')).toBe('(?:[aAbB])');
      expect(patternOf('(?i:[0-9])')).toBe('(?:[0-9])');
      return const Pass();
    })
    ..add('inline-flag-groups/leading-bracket-and-mixed-ranges', (ctx) {
      // A leading ']' is a literal member, folded like the rest.
      expect(patternOf('(?i:[]ab]+)')).toBe('(?:[]aAbB]+)');
      // Mixed-case ranges already span cases and pass through.
      expect(patternOf('(?i:[A-z])')).toBe('(?:[A-z])');
      return const Pass();
    })
    ..add('inline-flag-groups/nested-groups-no-double-expansion', (ctx) {
      expect(patternOf('(?i:a(b)c)')).toBe('(?:[aA]([bB])[cC])');
      expect(patternOf('(?i:a(?i:b)c)')).toBe('(?:[aA](?:[bB])[cC])');
      return const Pass();
    })
    ..add('inline-flag-groups/text-outside-untouched', (ctx) {
      expect(patternOf(r'x(?i:ab)y\d')).toBe(r'x(?:[aA][bB])y\d');
      return const Pass();
    })
    ..add('inline-flag-groups/other-inline-flags-fail-fast', (ctx) {
      for (final body in ['(?m:ab)', '(?s:x)', '(?i-m:x)']) {
        final err = _expectThrows<TokenGrammarError>(() => patternOf(body));
        expect(err.toString()).toContain('Unsupported inline flag group');
      }
      return const Pass();
    })
    ..add('inline-flag-groups/non-capturing-and-lookahead-pass-through', (ctx) {
      expect(patternOf('(?:ab)(?=c)(?!d)')).toBe('(?:ab)(?=c)(?!d)');
      return const Pass();
    })
    ..add('inline-flag-groups/unterminated-classes-fail-fast', (ctx) {
      final err =
          _expectThrows<TokenGrammarError>(() => patternOf('(?i:[abc)'));
      expect(err.toString()).toContain('Unterminated character class');
      return const Pass();
    })
    ..add('inline-flag-groups/patterns-without-paren-question-pass-through',
        (ctx) {
      const body = r'[a-z]+\d(\w)';
      expect(patternOf(body)).toBe(body);
      return const Pass();
    })
    ..add('inline-flag-groups/backslash-dash-normalizes-to-hex', (ctx) {
      expect(patternOf(r'\-\-')).toBe(r'\x2D\x2D');
      expect(patternOf(r'a\-b')).toBe(r'a\x2Db');
      // An escaped backslash followed by a dash is untouched (the
      // dash is already bare).
      expect(patternOf(r'\\-')).toBe(r'\\-');
      // Inside classes too (where a bare `-` rewrite could form a
      // range, so the hex form is required).
      expect(patternOf(r'[\-a]')).toBe(r'[\x2Da]');
      return const Pass();
    })
    ..add('inline-flag-groups/payload-escapes-inside-i-fail-fast', (ctx) {
      final err =
          _expectThrows<TokenGrammarError>(() => patternOf(r'(?i:\p{L}+)'));
      expect(err.toString()).toContain('needs explicit case handling');
      return const Pass();
    })
    ..add('inline-flag-groups/every-expanded-pattern-compiles', (ctx) {
      for (final body in [
        '(?i:erDiagram)',
        r'(?i:\|\||only[ \t]+one)',
        '(?i:[a-z]+)',
        '(?i:a(b)c)',
      ]) {
        final expanded = patternOf(body);
        expect(expanded.contains('?i:')).toBeFalsy();
        // Must compile (the pre-fix failure was a FormatException).
        RegExp('(?:$expanded)', unicode: true, dotAll: true);
      }
      return const Pass();
    })
    ..add('inline-flag-groups/expanded-matching-case-insensitive', (ctx) {
      final expanded = patternOf('(?i:erDiagram)');
      final regex = RegExp('^(?:$expanded)');
      for (final spelling in ['erDiagram', 'ERDIAGRAM', 'ErDiAgRaM']) {
        expect(regex.hasMatch(spelling)).toBeTruthy();
      }
      expect(regex.hasMatch('erX')).toBeFalsy();
      return const Pass();
    });

  exitCode = await runMain(suite, args);
}
