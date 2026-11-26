/// Mirror of the reference integration tests
/// (`expression_statement_lookahead.rs` fully, plus the four
/// parse-behavior tests of `release_probes.rs`).
///
/// Omitted: `the_staged_rows_are_es2016_through_es2025` and
/// `pair_headers_cite_their_inventory_row` read `releases.csv` and
/// the grammar file headers — repo hygiene over files shared with
/// every lane, already proven by the reference suite on those same
/// files. They exercise no Dart code. The staged edition list
/// (es2016–es2025) is pinned below per that inventory.
library;

import 'package:coding_adventures_javascript_parser/javascript_parser.dart';
import 'package:coding_adventures_javascript_tokens/javascript_tokens.dart';
import 'package:coding_adventures_lexer/lexer.dart';
import 'package:coding_adventures_parser/parser.dart' hide Program;
import 'package:test/test.dart';

bool parses(String src, EsVersion version) {
  try {
    parseJavascriptTyped(src, version);
    return true;
  } catch (_) {
    return false;
  }
}

/// Every token of a tree, in order, as `TYPE:value`.
List<String> leaves(ASTNode node) {
  final out = <String>[];
  void walk(ASTNode n) {
    for (final child in n.children) {
      if (child is ASTNode) {
        walk(child);
      } else if (child is Token) {
        out.add('${child.type}:${child.value}');
      }
    }
  }

  walk(node);
  return out;
}

/// Editions whose inventory row claims a grammar stage (per
/// `releases.csv`, guarded by the reference suite).
final List<EsVersion> stagedEditions = [
  for (var y = 2016; y <= 2025; y++)
    EsVersion.values.firstWhere((v) => v.asStr() == 'es$y')
];

void main() {
  test('a_statement_starting_with_a_brace_is_never_an_object_literal', () {
    for (final version in [EsVersion.es5, EsVersion.es2015, EsVersion.es2025]) {
      // Each of these used to parse as `({…}) / …`.
      for (final src in ['{ a } / 2;', '{} / 2;', '{ a: 1 } / 2;']) {
        expect(parses(src, version), isFalse,
            reason: '$version: $src must not parse');
      }
      // Parenthesised, the object literal is an expression again.
      for (final src in [
        '({a: 1}) / 2;',
        '({}).toString();',
        'x = {a: 1} / 2;'
      ]) {
        expect(parses(src, version), isTrue,
            reason: '$version: $src must parse');
      }
      // Blocks are still blocks, ASI included.
      for (final src in ['{ a }', '{a: 1}', '{a, b}', 'do { x() } while (0)']) {
        expect(parses(src, version), isTrue,
            reason: '$version: $src must parse');
      }
    }
  });

  test('a_function_in_a_block_is_a_declaration_or_refused', () {
    // ES2015+ blocks hold declarations (#17877). ES5's Block holds only
    // statements, so the declaration used to slip through as a function
    // *expression* that binds nothing; now it is refused.
    expect(parses('{ function q() {} }', EsVersion.es2025), isTrue);
    expect(parses('{ function q() {} }', EsVersion.es5), isFalse);
  });

  test('a_block_then_a_regex_fails_closed_until_the_parser_picks_the_goal', () {
    // ES2025's lexer guesses division after `}`, so the regex is lost and the
    // program is refused (F12 phase 3 will re-lex it). Editions without the
    // regex/division modes always lex `/foo/g` as a regex, so they parse it.
    expect(parses('{ a }\n/foo/g.exec(s)', EsVersion.es2025), isFalse);
    expect(parses('{ a }\n/foo/g.exec(s)', EsVersion.es5), isTrue);
  });

  test('function_and_class_at_statement_start_are_declarations', () {
    // Closure refuses both of these; they used to parse as expression
    // statements, and `if (x) function f(){}` compiled to `x&&function f(){}`.
    for (final src in ['if (x) function f(){}', 'l: function f(){} f();']) {
      expect(parses(src, EsVersion.es2025), isFalse,
          reason: '$src must not parse');
    }
    expect(parses('function () {} ();', EsVersion.es5), isFalse);
    expect(parses('if (x) class A {}', EsVersion.es2025), isFalse);
    for (final src in [
      'function f() {} f();',
      'class A {} new A();',
      '(function () {})();',
      '(class {});',
    ]) {
      expect(parses(src, EsVersion.es2025), isTrue, reason: '$src must parse');
    }
  });

  test(
      'let_bracket_and_async_function_start_declarations_from_es2015_and_es2017',
      () {
    // `let [` starts a lexical declaration; as an expression (`let[0]`) it
    // is refused.
    expect(parses('let [0];', EsVersion.es2025), isFalse);
    expect(parses('if (x) async function f() {}', EsVersion.es2025), isFalse);
    for (final src in [
      'var g = async () => 1;',
      'async () => 1;',
      'let [a] = [1];'
    ]) {
      expect(parses(src, EsVersion.es2025), isTrue, reason: '$src must parse');
    }
  });

  test('lexical_declarations_cannot_appear_in_single_statement_contexts', () {
    // ECMA-262 forbids lexical declarations as the direct subordinate statement
    // of if, while, for, with, or labelled statements (#18146).
    for (final version in [
      EsVersion.es2015,
      EsVersion.es2016,
      EsVersion.es2020,
      EsVersion.es2025,
    ]) {
      for (final src in [
        'if (x) let a = 1;',
        'if (x) const a = 1;',
        'while (x) let a = 1;',
        'while (x) const a = 1;',
        'for (;;) let a = 1;',
        'for (;;) const a = 1;',
        'with (x) let a = 1;',
        'label: let a = 1;',
        'label: const a = 1;',
      ]) {
        expect(parses(src, version), isFalse,
            reason: '$version: $src must not parse');
      }

      // A line break after `let` makes it an identifier ended by ASI, not a
      // declaration: ExpressionStatement only refuses `let [` (§14.5;
      // test262 `let-identifier-with-newline`, flagged noStrict).
      for (final src in [
        'if (1) let\nx = 1;',
        'if (1) let\n{}',
        'while (x) let\nx = 1;',
        'label: let\nx = 1;',
      ]) {
        expect(parses(src, version), isTrue,
            reason: '$version: $src must parse');
      }

      // Inside a block, case clause, default clause, or top level, they parse.
      for (final src in [
        'let a = 1;',
        'const a = 1;',
        '{ let a = 1; }',
        '{ const a = 1; }',
        'if (x) { let a = 1; }',
        'switch (x) { case 1: let a = 1; break; default: const b = 2; }',
      ]) {
        expect(parses(src, version), isTrue,
            reason: '$version: $src must parse');
      }
    }
  });

  test('positive_probes_parse_on_every_staged_edition', () {
    const positive = [
      'console.log(1 + 2, 7 - 10, 6 * 7);',
      'console.log(8 / 2 / 2, 1 / 3);',
      'let a = 9;\nconsole.log(a / 3 / 3, a /3, a/ 3);',
      'const y = -(4 - 6) * 2; console.log(y, -y);',
      'console.log()\nconsole.log(0x1F, 0b101, 0o17, 0.5, .5)\n',
      '',
    ];
    for (final version in stagedEditions) {
      for (final source in positive) {
        final tree = parseJavascriptCstBounded(source, version);
        expect(tree.ruleName, 'program', reason: '${version.asStr()} $source');
      }
    }
  });

  test('division_chains_lex_as_division_on_every_staged_edition', () {
    for (final version in stagedEditions) {
      final tree = parseJavascriptCstBounded(
          'let a = 8;\nconsole.log(a / 2 / 2 / 1);', version);
      final tokens = leaves(tree);
      final slashes = tokens.where((t) => t.startsWith('SLASH:')).length;
      expect(slashes, 3, reason: '${version.asStr()}: $tokens');
      expect(tokens.any((t) => t.startsWith('REGEX:')), isFalse,
          reason: '${version.asStr()}: $tokens');
    }
  });

  test('negative_probes_are_refused_on_every_staged_edition', () {
    const negative = [
      'console.log(1 +);',
      'let = 1;',
      'console.log(1',
      'let x = ;',
      'console.log(1 2);',
    ];
    for (final version in stagedEditions) {
      for (final source in negative) {
        expect(
            () => parseJavascriptCstBounded(source, version), throwsA(anything),
            reason: '${version.asStr()} accepted $source');
      }
    }
  });

  test('hostile_probes_are_refused_without_a_panic', () {
    final deepParens = 'console.log(${'(' * 5000}1${')' * 5000});';
    final longChain = 'console.log(1${' / 1' * 5000});';
    final deepUnary = 'console.log(${'-' * 5000}1);';
    const exponent = 'console.log(2 ** 3 ** 4);';
    for (final version in stagedEditions) {
      for (final source in [deepParens, longChain, deepUnary, exponent]) {
        expect(
            () => parseJavascriptCstBounded(source, version), throwsA(anything),
            reason: '${version.asStr()} accepted a hostile probe');
      }
    }
  }, timeout: const Timeout(Duration(minutes: 10)));
}
