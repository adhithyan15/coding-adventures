/// Mirror of the reference crate's `asi.rs` test module.
library;

import 'package:coding_adventures_javascript_lexer/javascript_lexer.dart';
import 'package:coding_adventures_javascript_tokens/javascript_tokens.dart';
import 'package:coding_adventures_lexer/lexer.dart';
import 'package:coding_adventures_parser/parser.dart' hide Program;
import 'package:test/test.dart';

import 'package:coding_adventures_javascript_parser/src/asi.dart';
import 'package:coding_adventures_javascript_parser/src/_grammar.dart'
    as grammar_data;

List<Token> tokenize(String src) =>
    tokenizeJavascriptTyped(src, EsVersion.es2025);

bool parsesWithAsi(String src) {
  try {
    parseWithAsi(tokenize(src), EsVersion.es2025);
    return true;
  } on GrammarParseError {
    return false;
  }
}

bool parsesWithoutAsi(String src) {
  try {
    GrammarParser(tokenize(src), grammar_data.parserGrammarEs2025).parse();
    return true;
  } on GrammarParseError {
    return false;
  }
}

int forcedSemis(String src) {
  final before = tokenize(src);
  final after = forceRestrictedSemicolons(before).$1;
  return after.length - before.length;
}

void main() {
  test('let_as_a_single_statement_body_is_an_identifier', () {
    for (final src in [
      'if (0) let // ASI\n{}',
      'if (0) let\nx = 1;',
      'if (0) ; else let\nx = 1;',
      'do let\nwhile (0);',
      'while (0) let\n{}',
      'for (;0;) let\n{}',
      'for (var x in null) let\nx = 1;',
      'for (var x of []) let\n{}',
      'with ({}) let\nx = 1;',
      'L: let\n{}',
    ]) {
      expect(parsesWithAsi(src), isTrue, reason: src);
    }
  });

  test('let_bracket_in_a_statement_body_is_still_refused', () {
    expect(parsesWithAsi('if (0) let [a] = [1];'), isFalse);
    expect(parsesWithAsi('if (0) let\n[a] = [1];'), isFalse);
    expect(parsesWithAsi('if (0) let x = 1;'), isFalse);
    expect(parsesWithAsi('let\nx = 1;'), isTrue);
    expect(parsesWithAsi('{ let a = 1; let b = 2; }'), isTrue);
  });

  test('return_before_close_brace_is_recovered', () {
    const src = 'function f(){return 1}';
    expect(parsesWithoutAsi(src), isFalse,
        reason: 'precondition: should fail raw');
    expect(parsesWithAsi(src), isTrue,
        reason: 'ASI should insert a semicolon before the close brace');
  });

  test('call_before_close_brace_is_recovered', () {
    const src = 'function f(){g()}';
    expect(parsesWithoutAsi(src), isFalse);
    expect(parsesWithAsi(src), isTrue);
  });

  test('expression_statement_at_eof_is_recovered', () {
    const src = 'a()';
    expect(parsesWithoutAsi(src), isFalse);
    expect(parsesWithAsi(src), isTrue);
  });

  test('already_valid_input_is_a_noop_passthrough', () {
    const src = 'function f(){return 1;}';
    expect(parsesWithoutAsi(src), isTrue,
        reason: 'precondition: valid as-is');
    expect(parsesWithAsi(src), isTrue);
  });

  test('idempotent_on_recovered_input', () {
    const src = 'function f(){if(x){return 1}else{g()}}';
    expect(parsesWithAsi(src), isTrue);
  });

  test('genuine_syntax_error_is_not_papered_over', () {
    const src = 'function f({)}';
    expect(parsesWithAsi(src), isFalse,
        reason: 'non-ASI syntax error must still fail');
  });

  test('empty_block_is_not_given_a_semicolon', () {
    const src = 'function f(){}';
    expect(parsesWithoutAsi(src), isTrue);
    expect(parsesWithAsi(src), isTrue);
  });

  test('statements_separated_by_a_newline_are_recovered', () {
    const src = 'a = 1\nb = 2';
    expect(parsesWithoutAsi(src), isFalse,
        reason: 'precondition: should fail raw');
    expect(parsesWithAsi(src), isTrue,
        reason: 'ASI Rule 1 should split across the newline');
  });

  test('two_statements_on_one_line_are_not_recovered', () {
    const src = 'a = 1 b = 2';
    expect(parsesWithAsi(src), isFalse,
        reason: 'one-line `a=1 b=2` is a real error, not ASI');
  });

  test('newline_after_assignment_keyword_call', () {
    const src = 'var x = f()\nvar y = g()\nh(x, y)';
    expect(parsesWithoutAsi(src), isFalse);
    expect(parsesWithAsi(src), isTrue);
  });

  test('valid_multiline_program_is_a_noop', () {
    const src = 'var x = 1;\nvar y = 2;\nh(x, y);';
    expect(parsesWithoutAsi(src), isTrue,
        reason: 'precondition: valid as-is');
    expect(parsesWithAsi(src), isTrue);
  });

  test('continuation_on_next_line_is_not_split', () {
    const src = 'var a = 1, b = 2;\nvar c = a\n+ b;';
    expect(parsesWithAsi(src), isTrue);
  });

  test('statement_ending_in_a_string_before_a_newline_is_recovered', () {
    const src = 'var s = "x"\nlog(s)';
    expect(parsesWithoutAsi(src), isFalse,
        reason: 'precondition: should fail raw');
    expect(parsesWithAsi(src), isTrue,
        reason: 'string-ending statement before a newline now recovers');
  });

  test('return_then_newline_argument_is_split', () {
    const src = 'function f(){return\na + b}';
    expect(forcedSemis(src), 1,
        reason: 'exactly one `;` forced after return');
    expect(parsesWithAsi(src), isTrue);
  });

  test('return_with_same_line_argument_is_untouched', () {
    const src = 'function f(){return a + b;}';
    expect(forcedSemis(src), 0,
        reason: 'valid same-line return is untouched');
    expect(parsesWithoutAsi(src), isTrue,
        reason: 'precondition: already valid');
  });

  test('throw_break_continue_after_newline_are_split', () {
    expect(forcedSemis('throw\ne'), 1, reason: 'throw split');
    expect(forcedSemis('for(;;){break\nx}'), 1, reason: 'break split');
    expect(forcedSemis('for(;;){continue\nx}'), 1,
        reason: 'continue split');
    expect(forcedSemis('function*g(){yield\n{x;}}'), 1,
        reason: 'yield split');
    expect(parsesWithAsi('function*g(){yield\n{x;}}'), isTrue);
  });

  test('member_access_named_return_is_not_split', () {
    expect(forcedSemis('a.return\nb'), 0,
        reason: 'property access, not a keyword');
    expect(forcedSemis('a?.return\nb'), 0,
        reason: 'optional-chained property');
  });

  test('property_key_named_return_is_not_split', () {
    expect(forcedSemis('x = {return:\n1}'), 0,
        reason: 'object key, not a keyword');
  });

  test('return_then_close_brace_is_not_double_inserted', () {
    expect(forcedSemis('function f(){return\n}'), 0,
        reason: 'close brace already terminates');
    expect(parsesWithAsi('function f(){return\n}'), isTrue);
  });

  test('restricted_split_is_idempotent', () {
    final once =
        forceRestrictedSemicolons(tokenize('function f(){return\na}')).$1;
    final twice = forceRestrictedSemicolons(once).$1;
    expect(once.length, twice.length,
        reason: 'Phase 3 pre-pass is idempotent');
  });

  test('no_restricted_keyword_is_an_allocation_free_passthrough', () {
    const src = 'var a = 1\nvar b = 2';
    expect(forcedSemis(src), 0);
  });

  test('insertion_points_before_a_newline_led_statement_and_at_eof', () {
    final tokens = tokenize('a()\nb()');
    final values = [for (final t in tokens) t.value];
    final points = asiInsertionPoints(tokens, EsVersion.es2025);
    final b = values.indexOf('b');
    expect(points.first, b);
    expect(points.length, 2, reason: '$points over $values');
  });

  test('insertion_points_are_empty_for_a_fully_terminated_program', () {
    final points =
        asiInsertionPoints(tokenize('a();b();'), EsVersion.es2025);
    expect(points, isEmpty, reason: '$points');
  });

  test('insertion_points_cover_restricted_productions', () {
    final tokens = tokenize('function f(){return\na}');
    final values = [for (final t in tokens) t.value];
    final points = asiInsertionPoints(tokens, EsVersion.es2025);
    final a = values.indexOf('a');
    expect(points.contains(a), isTrue,
        reason: '$points over $values');
  });

  test('restricted_points_need_no_parse', () {
    final tokens =
        tokenize('function f(){return\na} if (1) function g(){}');
    expect(
        () => asiInsertionPoints(tokens, EsVersion.es2025),
        throwsA(isA<GrammarParseError>()));
    final values = [for (final t in tokens) t.value];
    final a = values.indexOf('a');
    expect(restrictedInsertionPoints(tokens), [a]);
    expect(restrictedInsertionPoints(tokenize('a()\nb()')), isEmpty);
  });

  test('insertion_points_match_what_parse_with_asi_inserts', () {
    const src =
        'var x = 1\nvar y = 2\nif (x) { y++ }\nfunction g() { return\nx }';
    final tokens = tokenize(src);
    final points = asiInsertionPoints(tokens, EsVersion.es2025);
    final rebuilt = <Token>[];
    var p = 0;
    // Points arrive ascending; splice a `;` before each (mirrors the
    // reference loop exactly, including dropping trailing points).
    for (var i = 0; i < tokens.length; i++) {
      while (p < points.length && points[p] == i) {
        rebuilt.add(syntheticSemicolon(tokens[i]));
        p++;
      }
      rebuilt.add(tokens[i]);
    }
    GrammarParser(rebuilt, grammar_data.parserGrammarEs2025).parse();
  });

  test('newline_led_increment_after_an_expression_starts_a_new_statement',
      () {
    expect(parsesWithAsi('x = 1\n++y'), isTrue);
    expect(forcedSemis('x = 1\n++y'), 1);
    expect(forcedSemis('a()\n--b'), 1);
    expect(forcedSemis('a[0]\n++b'), 1);
  });

  test('line_leading_html_close_comment_is_not_a_newline_led_decrement',
      () {
    const body =
        'var foo = [23]\n-->[0];\n\nif (foo[0] === 23) {\n  throw new Test262Error();\n}\n';
    for (final src in [body, '"use strict";\n$body']) {
      expect(parsesWithAsi(src), isTrue, reason: src);
    }
    expect(forcedSemis('var foo = [23]\n-->[0];\nfoo'), 0);
    expect(forcedSemis('var foo = [23]\n--foo'), 1);
  });

  test('increment_after_an_operator_or_on_the_same_line_is_untouched',
      () {
    expect(forcedSemis('x =\n++y'), 0);
    expect(forcedSemis('f(\n++y)'), 0);
    expect(forcedSemis('x++'), 0);
    expect(forcedSemis('x ++\ny'), 0);
  });

  test('increment_after_a_statement_header_is_the_body', () {
    for (final src in [
      'if (x)\n++y',
      'while (x)\n--y',
      'for (;;)\n++i',
      'with (o)\n++a',
      'if (a) b(); else if (c)\n++d'
    ]) {
      expect(forcedSemis(src), 0, reason: src);
      expect(parsesWithAsi(src), isTrue, reason: src);
    }
    expect(forcedSemis('f(x)\n++y'), 1);
    expect(forcedSemis('do a(); while (x)\n++y'), 0);
    expect(parsesWithAsi('do a(); while (x)\n++y'), isTrue);
  });

  test('speculation_agrees_with_plain_retry', () {
    final grammar = grammar_data.parserGrammarEs2025;
    for (final src in [
      'a()\nb()\nc = 1\nvar d = 2\nif (d) e()\nfunction f() { return g() }\nf()',
      'class P { m() { a() }\nn() { b() } }\nnew P()',
      'x = 1\n++y\nwhile (x)\n--y\nfor (;;) { break }',
      'var o = { a: 1, b: function () { return 2 } }\no.b()\nthrow o',
      'try { a() } catch (e) { b() } finally { c() }\nlabel: for (;;) { continue label }',
      'do a()\nwhile (b)\nswitch (a) { case 1: b()\ndefault: c() }',
      'let s = `t`\nlet r = /x/g\nconst q = a ? b : c\nx = () => { y() }',
      'async function f(y) { for await (const x of y)\ng(x) }\nx = {}\ny()\nimport z\nfrom "m"',
      'a++\nb--\nf(() => { c() })\ng(d => { e() })\nx = () => {a:1}',
    ]) {
      final forced =
          forceRestrictedSemicolons(tokenize(src));
      final plain =
          retryOnError(forced.$1, forced.$2, grammar);
      final spec =
          speculateLineSemicolons(forced.$1, forced.$2);
      final fast = retryOnError(spec.$1, spec.$2, grammar);
      expect(fast.$1, plain.$1, reason: src);
    }
  });

  test('for_await_header_is_a_header', () {
    for (final src in [
      'async function f(y){for await (const x of y)\ng(x)}',
      'async function f(y){for await (const x of y)\n++n}',
    ]) {
      final forced =
          forceRestrictedSemicolons(tokenize(src));
      expect(forced.$1.length, forced.$2.length);
      expect(forcedSemis(src), 0, reason: src);
      final spec =
          speculateLineSemicolons(forced.$1, forced.$2);
      expect(spec.$1.length, forced.$1.length + 1,
          reason: 'only the body-final `;` before `}}`: $src');
    }
  });

  test('contextual_from_and_as_are_not_statement_starts', () {
    for (final src in [
      'import x\nfrom "m"',
      'import {a\nas b} from "m"'
    ]) {
      final tokens = tokenize(src);
      final original = List.filled(tokens.length, true);
      final spec = speculateLineSemicolons(tokens, original);
      expect(spec.$1.length, tokens.length, reason: src);
    }
  });

  test('object_literal_close_brace_ends_an_expression', () {
    var tokens = tokenize('x = {}\ny()');
    var original = List.filled(tokens.length, true);
    expect(speculateLineSemicolons(tokens, original).$1.length,
        tokens.length + 1);
    tokens = tokenize('if (a) {}\ny()');
    original = List.filled(tokens.length, true);
    expect(speculateLineSemicolons(tokens, original).$1.length,
        tokens.length);
  });

  test('speculation_covers_postfix_updates_and_arrow_bodies', () {
    for (final entry in [('a++\nb()', 1), ('f(() => { a() })\ng()', 2)]) {
      final tokens = tokenize(entry.$1);
      final original = List.filled(tokens.length, true);
      expect(
          speculateLineSemicolons(tokens, original).$1.length,
          tokens.length + entry.$2,
          reason: entry.$1);
    }
    final tokens = tokenize('x = () => {a:1}');
    final original = List.filled(tokens.length, true);
    expect(speculateLineSemicolons(tokens, original).$1.length,
        tokens.length);
  });

  test('issue18125_keyword_property_boundary', () {
    const src = 'function f(){\nx=y.if\nl:;\n}';
    final points =
        asiInsertionPoints(tokenize(src), EsVersion.es2025);
    final tokens = tokenize(src);
    final lIdx = tokens.indexWhere((t) => t.value == 'l');
    expect(points.contains(lIdx), isTrue,
        reason: 'points $points must contain lIdx $lIdx');
  });

  test('speculation_parses_many_labeled_blocks_without_retries', () {
    final grammar = grammar_data.parserGrammarEs2025;
    const blockCount = 400;
    for (final pattern in [
      'l:{a()}\n',
      'l:{break l}\n',
      'l:{let x}\n'
    ]) {
      final src = pattern * blockCount;
      var tokens = tokenize(src);
      normalizeMemberAccessKeywords(tokens);
      final forced = forceRestrictedSemicolons(tokens);
      tokens = forced.$1;
      final speculated =
          speculateLineSemicolons(tokens, forced.$2).$1;
      expect(speculated.length, tokens.length + blockCount,
          reason: pattern);
      GrammarParser(speculated, grammar,
              options:
                  const GrammarParserOptions(maxDepth: maxRuleDepth))
          .parse();
    }
  }, timeout: const Timeout(Duration(minutes: 5)));

  test('labeled_block_asi_insertion', () {
    const src = 'l: {\n  a()\n}\nb()\n';
    expect(parsesWithAsi(src), isTrue);
    final points =
        asiInsertionPoints(tokenize(src), EsVersion.es2025);
    expect(points.length, 2);
  });
}
