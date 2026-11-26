/// Regression tests for the gap-044b port: F10 flat-mode
/// transitions inside a template `${...}` substitution must not lose
/// the template context. Uses a synthetic grammar (no JS
/// dependency); the real grammars exercise the same paths in the
/// javascript-lexer lane.
library;

import 'package:coding_adventures_grammar_tools/grammar_tools.dart';
import 'package:coding_adventures_lexer/lexer.dart';
import 'package:test/test.dart';

TokenDefinition _def(String name, String pattern, bool isRegex) =>
    TokenDefinition(
        name: name, pattern: pattern, isRegex: isRegex, lineNumber: 1);

/// Minimal template grammar: HEAD opens, NAME flips to `div` (the
/// context-losing transition), and only the template groups own the
/// closing patterns.
TokenGrammar _templateGrammar() => TokenGrammar(
      definitions: [
        _def('NAME', r'[a-z]+', true),
        _def('DOT', '.', false),
        _def('LBRACE', '{', false),
        _def('RBRACE', '}', false),
        _def('TEMPLATE_HEAD', r'`\$\{', true),
      ],
      groups: {
        'div': const PatternGroup(name: 'div', definitions: []),
        'template': PatternGroup(name: 'template', definitions: [
          _def('TEMPLATE_TAIL', r'\}`', true),
          _def('TEMPLATE_MIDDLE', r'\}\$\{', true),
        ]),
        'template_div': PatternGroup(name: 'template_div', definitions: [
          _def('TEMPLATE_TAIL', r'\}`', true),
          _def('TEMPLATE_MIDDLE', r'\}\$\{', true),
        ]),
      },
      transitions: [
        const ModeTransition(
          onTokens: ['NAME'],
          actions: [SetMode('div')],
          lineNumber: 1,
        ),
        // Template entry/exit (mirrors the real JS tables; also makes
        // template/template_div flat inheriting modes).
        const ModeTransition(
          onTokens: ['TEMPLATE_HEAD'],
          actions: [SetMode('template')],
          lineNumber: 2,
        ),
        const ModeTransition(
          onTokens: ['TEMPLATE_MIDDLE'],
          actions: [SetMode('template')],
          lineNumber: 3,
        ),
        const ModeTransition(
          onTokens: ['TEMPLATE_TAIL'],
          actions: [SetMode('div')],
          lineNumber: 4,
        ),
        const ModeTransition(
          onTokens: ['DOT'],
          actions: [SetMode('default')],
          lineNumber: 5,
        ),
        // In-mode value rules (mirrors the real JS tables; also makes
        // template_div a flat inheriting mode).
        const ModeTransition(
          onTokens: ['NAME'],
          inMode: 'template',
          actions: [SetMode('template_div')],
          lineNumber: 6,
        ),
        const ModeTransition(
          onTokens: ['NAME'],
          inMode: 'template_div',
          actions: [SetMode('template_div')],
          lineNumber: 7,
        ),
      ],
    );

List<String> _types(List<Token> tokens) => [for (final t in tokens) t.type];

void main() {
  group('template context (gap-044b port)', () {
    test('name inside substitution keeps tail after div transition', () {
      // `${a}`: NAME flips default→div; the `}` must still be TAIL.
      final tokens = GrammarLexer(r'`${a}`', _templateGrammar()).tokenize();
      expect(_types(tokens), ['TEMPLATE_HEAD', 'NAME', 'TEMPLATE_TAIL', 'EOF']);
    });

    test('empty substitution closes from default mode', () {
      // `${}`: no transition fires; the `}` remaps default→template.
      final tokens = GrammarLexer(r'`${}`', _templateGrammar()).tokenize();
      expect(_types(tokens), ['TEMPLATE_HEAD', 'TEMPLATE_TAIL', 'EOF']);
    });

    test('nested braces resolve before the tail', () {
      // `${{a}}`: inner braces move away from the entry depth (plain
      // RBRACE), the final `}` remaps to TAIL.
      final tokens = GrammarLexer(r'`${{a}}`', _templateGrammar()).tokenize();
      expect(_types(tokens), [
        'TEMPLATE_HEAD',
        'LBRACE',
        'NAME',
        'RBRACE',
        'TEMPLATE_TAIL',
        'EOF'
      ]);
    });

    test('middle chains two substitutions', () {
      // `${a}${b}`: first `}` is MIDDLE (re-opens), second is TAIL.
      final tokens = GrammarLexer(r'`${a}${b}`', _templateGrammar()).tokenize();
      expect(_types(tokens), [
        'TEMPLATE_HEAD',
        'NAME',
        'TEMPLATE_MIDDLE',
        'NAME',
        'TEMPLATE_TAIL',
        'EOF'
      ]);
    });

    test('operator resetting to default keeps tail', () {
      // `${a.}`: DOT flips back to default; the `}` must still be
      // TAIL via the default→template remap.
      final tokens = GrammarLexer(r'`${a.}`', _templateGrammar()).tokenize();
      expect(_types(tokens),
          ['TEMPLATE_HEAD', 'NAME', 'DOT', 'TEMPLATE_TAIL', 'EOF']);
    });

    test('member expression remaps div back to template_div', () {
      // `${a.b}`: DOT resets to default so the second NAME takes the
      // unguarded NAME→div rule; the `}` remaps div→template_div.
      final tokens = GrammarLexer(r'`${a.b}`', _templateGrammar()).tokenize();
      expect(_types(tokens),
          ['TEMPLATE_HEAD', 'NAME', 'DOT', 'NAME', 'TEMPLATE_TAIL', 'EOF']);
    });

    test('non-template braces are unaffected', () {
      final tokens = GrammarLexer('{a}', _templateGrammar()).tokenize();
      expect(_types(tokens), ['LBRACE', 'NAME', 'RBRACE', 'EOF']);
    });
  });
}
