/// Mirror of the reference crate's `lib.rs` test module: every
/// `#[test]` below carries the reference's exact test name, in the
/// reference's order, so the set diffs cleanly against
/// `code/packages/rust/javascript-lexer/src/lib.rs`. Plus the
/// portable kernel of `tests/lexical_ranges.rs` (the snapshot
/// assertions have no Dart engine counterpart).
library;

import 'package:coding_adventures_correlation_vector/correlation_vector.dart';
import 'package:coding_adventures_javascript_lexer/javascript_lexer.dart';
import 'package:coding_adventures_javascript_lexer/src/tokenizer.dart'
    show tokenGrammarForVersion;
import 'package:coding_adventures_javascript_tokens/javascript_tokens.dart';
import 'package:coding_adventures_lexer/lexer.dart';
import 'package:test/test.dart';

/// Token values (empty EOF dropped) for an ES2025 lex.
List<String> values(String src) =>
    tokenizeJavascriptTyped(src, EsVersion.es2025)
        .map((t) => t.value)
        .where((v) => v.isNotEmpty)
        .toList();

List<String> tokenValues(List<Token> tokens) =>
    [for (final t in tokens) t.value];

bool precededByNewline(Token t) =>
    ((t.flags ?? 0) & TOKEN_PRECEDED_BY_NEWLINE) != 0;

/// Editions whose `.tokens` carry the F10 regex/division mode table.
/// es1 has no REGEX rule at all, so a `/` there is always division;
/// es3 and es5 still lack the table.
bool moded(EsVersion version) =>
    version != EsVersion.es1 &&
    version != EsVersion.es3 &&
    version != EsVersion.es5;

Token? findTemplateTail(List<Token> tokens) {
  for (final t in tokens) {
    if (t.type == 'TEMPLATE_TAIL') return t;
  }
  return null;
}

// Line separator / paragraph separator, built at runtime: invisible
// characters must never be literals in source.
final String ls = String.fromCharCode(0x2028);
final String ps = String.fromCharCode(0x2029);

void main() {
  test('block_comments_ending_in_extra_stars_are_comments', () {
    // `([^*]|\*[^/])*` ate the `*` that starts `*/`.
    for (final src in [
      '/***/ a',
      '/* x **/ a',
      '/****/ a',
      '/* * / */ a',
      '/**\n * doc\n **/ a',
    ]) {
      expect(values(src), ['a'], reason: src);
    }
  });

  test('line_comments_and_hashbangs_end_at_a_carriage_return', () {
    // `\r` ends a line in JavaScript; `[^\n]*` swallowed the code
    // after it.
    expect(values('a // c\rb'), ['a', 'b']);
    // HASHBANG is a token; it ends at the `\r`, and `b` is code.
    expect(values('#!/usr/bin/env node\rb'), ['#!/usr/bin/env node', 'b']);
  });

  test('line_comments_and_hashbangs_end_at_unicode_line_terminators', () {
    // ECMA-262 12.3: SingleLineCommentChars stop at LF, CR, LS, PS.
    // HASHBANG and LINE_COMMENT must not swallow U+2028 or U+2029.
    for (final sep in [ls, ps]) {
      expect(values('// comment${sep}code'), ['code']);
      expect(values('#!/usr/bin/env node${sep}code'),
          ['#!/usr/bin/env node', 'code']);
    }
  });

  test('a_regex_never_spans_a_carriage_return', () {
    // A regex literal can't hold a line terminator, escaped or not.
    for (final src in ['x = /a\rb/', 'x = /a\\\rb/']) {
      var sawRegex = false;
      try {
        sawRegex = tokenizeJavascriptTyped(src, EsVersion.es2025)
            .any((t) => t.type == 'REGEX');
      } on LexerError {
        sawRegex = false;
      }
      expect(sawRegex, isFalse, reason: src);
    }
    // Ordinary regexes still lex.
    expect(values('x = /a\\/b/g'), contains('/a\\/b/g'));
  });

  test('a_dollar_before_the_closing_backtick_ends_the_template', () {
    // `\$[^{]` consumed `$` + backtick, so `` `$` `` ran on to the
    // next backtick, swallowing code.
    expect(values('x = `\$` + y'), ['x', '=', '`\$`', '+', 'y']);
    expect(values('x = `a\$\$` ; y'), ['x', '=', '`a\$\$`', ';', 'y']);
    // `$${` is a literal `$` then a substitution.
    final toks = tokenizeJavascriptTyped('x = `\$\${y}`', EsVersion.es2025);
    final kinds = [for (final t in toks) t.type];
    expect(kinds, contains('TEMPLATE_HEAD'));
    expect(kinds, contains('TEMPLATE_TAIL'));
    // `$` before a substitution's closing tail, and a lone `$x`.
    tokenizeJavascriptTyped('x = `\${a}\$`', EsVersion.es2025);
    expect(values('x = `\$a`'), ['x', '=', '`\$a`']);
  });

  test(
      'mode_table_reads_slashes_after_values_as_division_in_every_moded_edition',
      () {
    for (final version in EsVersion.values) {
      if (!moded(version) && version != EsVersion.es1) continue;
      for (final entry in [
        ('8/2/2;', ['8', '/', '2', '/', '2', ';']),
        ('a/b/c;', ['a', '/', 'b', '/', 'c', ';']),
        ('(1)/2/3;', ['(', '1', ')', '/', '2', '/', '3', ';']),
        ('x[0]/2/1;', ['x', '[', '0', ']', '/', '2', '/', '1', ';']),
        ('8 /= 2;', ['8', '/=', '2', ';']),
      ]) {
        final tokens = tokenizeJavascriptTyped(entry.$1, version);
        expect(tokenValues(tokens).sublist(0, entry.$2.length), entry.$2,
            reason: '$version ${entry.$1}');
        expect(tokens.every((t) => t.type != 'REGEX'), isTrue,
            reason: '$version ${entry.$1}');
      }
    }
  });

  test('mode_table_still_reads_a_regex_in_expression_position', () {
    // The table only turns `/` into division *after a value*; after
    // an operator, opener or `return` it is still a regex literal.
    for (final version in EsVersion.values) {
      if (!moded(version)) continue;
      for (final entry in [
        ('var r=/x/g;', '/x/g'),
        ('f(/a/);', '/a/'),
        ('x = 1, /b/i;', '/b/i'),
        ('8 / 2 + /c/.source;', '/c/'),
      ]) {
        final tokens = tokenizeJavascriptTyped(entry.$1, version);
        expect(
            tokens.any((t) => t.type == 'REGEX' && t.value == entry.$2), isTrue,
            reason: '$version ${entry.$1}: ${tokenValues(tokens)}');
      }
    }
  });

  test('bigint_is_a_value_so_a_following_slash_is_division', () {
    // `10n / 2n / 1n`: BIGINT joined the value list (it was missing
    // from es2025's table, so the first `/` started a regex).
    for (final version in EsVersion.values) {
      final grammar = tokenGrammarForVersion(version.asStr());
      final hasBigint =
          grammar.definitions.any((rule) => rule.alias == 'BIGINT');
      if (!moded(version) || !hasBigint) continue;
      final tokens = tokenizeJavascriptTyped('10n / 2n / 1n;', version);
      expect(tokenValues(tokens), ['10n', '/', '2n', '/', '1n', ';', ''],
          reason: '$version');
    }
  });

  test('mode_table_keeps_trivia_locations_and_errors', () {
    // Comments between operands are skipped without resetting the
    // mode, and positions are the source positions.
    final tokens =
        tokenizeJavascriptTyped('8 /* / */ / 2\n/ 2', EsVersion.es2020);
    expect(tokenValues(tokens), ['8', '/', '2', '/', '2', '']);
    expect((tokens[1].line, tokens[1].column), (1, 11));
    expect((tokens[3].line, tokens[3].column), (2, 1));
    expect(precededByNewline(tokens[3]), isTrue);
    for (final entry in [
      // String values are stored without their quotes.
      ("'a/b/c'; // / ignored /\n42;", ['a/b/c', ';', '42', ';', '']),
      ('"/x/"; /* / ignored / */ 42;', ['/x/', ';', '42', ';', '']),
    ]) {
      final toks = tokenizeJavascriptTyped(entry.$1, EsVersion.es2020);
      expect(tokenValues(toks), entry.$2, reason: entry.$1);
    }
    for (final src in ["'unterminated", '"unterminated', '§']) {
      expect(() => tokenizeJavascriptTyped(src, EsVersion.es2020),
          throwsA(isA<LexerError>()),
          reason: src);
    }
  });

  test('checked_cv_allocation_failure_returns_a_lexer_error', () {
    final cv = CVLog.newCheckedCompact(const GraphLimits(maxNodes: 0));
    expect(
        () => tokenizeJavascriptWithCv('1;', 'input.js', EsVersion.es5, cv),
        throwsA(isA<CvError>()
            .having((e) => e.message, 'message', contains('CV'))
            .having((e) => e.message, 'message', contains('nodes limit'))));
    expect(cv.entries, isEmpty);
  });

  test('line_leading_html_close_comment_is_skipped_in_every_version', () {
    // test262 single-line-html-close-asi.js: `-->[0];` is a comment,
    // so `foo` stays the array and the next line is a new statement.
    for (final version in EsVersion.values) {
      final tokens =
          tokenizeJavascriptTyped('var foo = [23]\n-->[0];\nfoo', version);
      expect(
          tokenValues(tokens), ['var', 'foo', '=', '[', '23', ']', 'foo', ''],
          reason: '$version');
      expect(precededByNewline(tokens[6]), isTrue, reason: '$version');
    }
  });

  test('html_close_comment_may_follow_whitespace_and_comments_on_its_line', () {
    // Every HTMLCloseComment shape test262 uses: after a line
    // terminator, then optional whitespace and same-line `/* */`
    // comments; after a `/* */` that itself contains a line
    // terminator (even when a token precedes it on its first line);
    // and at the very start of the input.
    for (final src in [
      'a\n-->',
      'a\n-->the comment extends to these characters\nb',
      'a\n   -->x\nb',
      'a\n/* x */-->x\nb',
      'a\n/**/ /* y */-->x\nb',
      'a\n/*\n*/-->x\nb',
      'a\n0/*\n*/-->x\nb',
      '--> a comment\nb',
      '   --> a comment\nb',
      '/* a */ /* b */--> a comment\nb',
      'a\r\n-->x\r\nb',
      'a\n-->>= not an operator\nb',
      "a\n--> unterminated ' \" ` /* are all comment text\nb",
    ]) {
      final tokens = tokenizeJavascriptTyped(src, EsVersion.es2025);
      expect(tokens.every((t) => t.value != '--' && t.value != '>'), isTrue,
          reason: '$src -> ${tokenValues(tokens)}');
      final last = tokens[tokens.length - 2];
      if (last.value == 'b') {
        expect(precededByNewline(last), isTrue, reason: src);
      }
    }
  });

  test('html_close_comment_ends_at_every_line_terminator', () {
    // SingleLineCommentChars stop at LF, CR, LS and PS.
    final tokens = tokenizeJavascriptTyped('a\n-->x\rb', EsVersion.es2025);
    expect(tokenValues(tokens), ['a', 'b', '']);
  });

  test('dash_dash_gt_that_does_not_lead_its_line_is_still_code', () {
    // Mid-line, `-->` is `--` then `>`; `-- >` is never a comment.
    expect(tokenValues(tokenizeJavascriptTyped('a-->b', EsVersion.es2025)),
        ['a', '--', '>', 'b', '']);
    expect(tokenValues(tokenizeJavascriptTyped('a\n-- >b', EsVersion.es2025)),
        ['a', '--', '>', 'b', '']);
    // A `-->` at the start of a line inside a template literal or a
    // block comment is part of that token or comment, not a comment
    // of its own.
    final template = tokenizeJavascriptTyped('x = `\n-->`;', EsVersion.es2025);
    expect(template[2].value, '`\n-->`');
    final block = tokenizeJavascriptTyped('a /*\n-->*/ - b', EsVersion.es2025);
    expect(tokenValues(block), ['a', '-', 'b', '']);
  });

  test('html_close_comment_keeps_the_regex_or_division_mode', () {
    // After `a` a `/` is division. The suppressed comment tokens fire
    // no F10 transition (an emitted `>` would switch to regex mode
    // and lex `/b/g` as one REGEX).
    final div = tokenizeJavascriptTyped('a\n-->x\n/b/g', EsVersion.es2025);
    expect(tokenValues(div), ['a', '/', 'b', '/', 'g', '']);
    // After `=` a `/` starts a regex, and still does past the
    // comment.
    final re = tokenizeJavascriptTyped('a =\n-->x\n/b/g', EsVersion.es2025);
    expect(tokenValues(re), ['a', '=', '/b/g', '']);
  });

  test('every_entry_point_skips_html_close_comments', () {
    const src = 'a\n-->x\nb';
    const expected = ['a', 'b', ''];
    expect(tokenValues(tokenizeJavascript(src, 'es2025')), expected);
    expect(
        tokenValues(createJavascriptLexer(src, 'es2025').tokenize()), expected);
    expect(
        tokenValues(
            createJavascriptLexerTyped(src, EsVersion.es2025).tokenize()),
        expected);
    final cv = CVLog(enabled: true);
    final withCv = tokenizeJavascriptWithCv(src, 'in.js', EsVersion.es2025, cv);
    expect(withCv.length, 3);
  });

  test('tokenizes_es5_javascript', () {
    final tokens = tokenizeJavascript('var x = 1;', 'es5');
    expect(tokens[0].type, 'KEYWORD');
    expect(tokens[0].value, 'var');
  });

  test('token_after_newline_has_preceded_by_newline_flag', () {
    // `a = 1` then `b = 2` on the next line. `b` (index 3) is
    // preceded by a line terminator; the tokens up to and including
    // the `1` are not.
    final tokens = tokenizeJavascript('a = 1\nb = 2', 'es2025');
    // [a, =, 1, b, =, 2, EOF]
    expect(tokens[3].value, 'b');
    expect(precededByNewline(tokens[3]), isTrue,
        reason: '`b` after a newline must carry the flag');
    // The `=` and `1` on the first line must NOT carry the flag.
    expect(precededByNewline(tokens[1]), isFalse);
    expect(precededByNewline(tokens[2]), isFalse);
  });

  test('same_line_tokens_have_no_newline_flag', () {
    final tokens = tokenizeJavascript('a = 1 b = 2', 'es2025');
    // Everything is on one line; no token is newline-preceded.
    expect(tokens.every((t) => !precededByNewline(t)), isTrue);
  });

  test('newline_inside_a_template_does_not_set_the_flag', () {
    // The `\n` lives INSIDE the multi-line template (consumed by
    // token matching, not trivia), and `x` follows on the same source
    // line as the template's closing backtick — so `x` is NOT
    // preceded by a newline.
    final tokens = tokenizeJavascript('var t = `a\nb`; x', 'es2025');
    final x = tokens.firstWhere((t) => t.value == 'x');
    expect(precededByNewline(x), isFalse,
        reason: 'a newline inside a template must not flag the '
            'following token');
  });

  test('tokenizes_versioned_ecmascript', () {
    final tokens = tokenizeJavascript('let x = 1;', 'es2015');
    expect(tokens[0].type, 'KEYWORD');
    expect(tokens[0].value, 'let');
  });

  test('default_version_resolves_to_es2025', () {
    final tokens = tokenizeJavascript('let x = 1;', defaultVersion);
    expect(tokens[0].type, 'KEYWORD');
    expect(tokens[0].value, 'let');
  });

  test('all_supported_versions_load', () {
    for (final version in supportedVersions) {
      final tokens = tokenizeJavascript('42;', version);
      expect(tokens[0].type, 'NUMBER', reason: 'version $version');
    }
  });

  test('tokenize_typed_es2015', () {
    final tokens = tokenizeJavascriptTyped('let x = 1;', EsVersion.es2015);
    expect(tokens[0].type, 'KEYWORD');
    expect(tokens[0].value, 'let');
  });

  test('default_es_version_constant_is_es2025', () {
    expect(defaultEsVersion, EsVersion.es2025);
    // And it must agree with the string DEFAULT_VERSION.
    expect(defaultEsVersion.asStr(), defaultVersion);
  });

  test('all_typed_versions_load', () {
    for (final version in EsVersion.values) {
      final tokens = tokenizeJavascriptTyped('42;', version);
      expect(tokens[0].type, 'NUMBER', reason: 'version $version');
    }
  });

  test('create_lexer_typed_returns_grammar_lexer', () {
    // Constructor returns infallibly (no unknown-version path).
    createJavascriptLexerTyped('var x = 1;', EsVersion.es5);
  });

  test('es2025_regex_accepts_all_modern_flags_as_one_token', () {
    // gap-096 (CLOC12.99) regression: the ES2024/ES2025 REGEX token's
    // flag character class once read `[dgimsvy]`, accidentally
    // dropping the ES2015 `u` (unicode) flag when `v` (unicodeSets)
    // was added.
    final tokens =
        tokenizeJavascriptTyped('var r=/x/dgimsuy;', EsVersion.es2025);
    final regex = tokens.firstWhere((t) => t.value.startsWith('/x/'));
    expect(regex.value, '/x/dgimsuy');
    // And crucially there is NO stray identifier `uy` left behind.
    expect(tokens.every((t) => t.value != 'uy' && t.value != 'u'), isTrue);
  });

  test('es2024_regex_accepts_u_flag', () {
    // The same flag set under ES2024 (the other grammar that carried
    // the typo) must likewise lex as one token.
    final tokens =
        tokenizeJavascriptTyped('var r=/x/gimsuy;', EsVersion.es2024);
    final regex = tokens.firstWhere((t) => t.value.startsWith('/x/'));
    expect(regex.value, '/x/gimsuy');
  });

  test('tokenize_with_cv_assigns_an_id_per_token', () {
    final cv = CVLog(enabled: true);
    final tokens = tokenizeJavascriptWithCv(
        'var x = 1;', 'src/test.js', EsVersion.es5, cv);
    expect(tokens, isNotEmpty);
    for (final t in tokens) {
      expect(t.cv, isNotEmpty);
    }
  });

  test('tokenize_with_cv_ids_are_unique', () {
    final cv = CVLog(enabled: true);
    final tokens = tokenizeJavascriptWithCv(
        'var x = 1; var y = 2;', 'u.js', EsVersion.es5, cv);
    final ids = [for (final t in tokens) t.cv];
    expect(ids.toSet().length, ids.length);
  });

  test('tokenize_with_cv_entries_resolvable_in_log', () {
    final cv = CVLog(enabled: true);
    final tokens =
        tokenizeJavascriptWithCv('var x = 1;', 'lookup.js', EsVersion.es5, cv);
    for (final t in tokens) {
      final entry = cv.get(t.cv);
      expect(entry, isNotNull, reason: 'CV id ${t.cv} in log');
      final origin = entry!.origin;
      expect(origin, isNotNull);
      expect(origin!.source, 'lookup.js');
      // location is "line:col" — must contain a colon.
      expect(origin.location, contains(':'));
    }
  });

  test('gap044b_template_member_expr_no_lexer_error', () {
    // `${obj.name}` — DOT triggers set-mode default, then NAME sets
    // div.
    final tokens = tokenizeJavascriptTyped(
      'var s = `prefix \${obj.name} suffix`;',
      EsVersion.es2025,
    );
    expect(findTemplateTail(tokens), isNotNull);
  });

  test('gap044b_template_binary_expr_no_lexer_error', () {
    // `${a + b}` — PLUS triggers set-mode default, then b sets div.
    final tokens = tokenizeJavascriptTyped(
      'var s = `sum \${a + b} end`;',
      EsVersion.es2025,
    );
    expect(findTemplateTail(tokens), isNotNull);
  });

  test('gap044b_template_call_expr_no_lexer_error', () {
    // `${f()}` — LPAREN triggers set-mode default, RPAREN triggers
    // set-mode div.
    final tokens = tokenizeJavascriptTyped(
      'var s = `call \${f()} end`;',
      EsVersion.es2025,
    );
    expect(findTemplateTail(tokens), isNotNull);
  });

  test('gap044b_template_object_expr_no_lexer_error', () {
    // `${{a:1}}` — nested braces inside the substitution.
    final tokens = tokenizeJavascriptTyped(
      'var s = `obj \${{a:1}} end`;',
      EsVersion.es2025,
    );
    expect(findTemplateTail(tokens), isNotNull);
  });

  test('gap044b_template_ternary_expr_no_lexer_error', () {
    // `${x ? y : z}` — COLON triggers set-mode default, z NAME sets
    // div.
    final tokens = tokenizeJavascriptTyped(
      'var s = `tern \${x ? y : z} end`;',
      EsVersion.es2025,
    );
    expect(findTemplateTail(tokens), isNotNull);
  });

  test('gap044b_template_multiple_substitutions_no_lexer_error', () {
    // Two substitutions: each `}${` is TEMPLATE_MIDDLE, closing `}`
    // is TEMPLATE_TAIL.
    final tokens = tokenizeJavascriptTyped(
      'var s = `\${a.x} mid \${b.y} end`;',
      EsVersion.es2025,
    );
    expect(findTemplateTail(tokens), isNotNull);
    final middles = tokens.where((t) => t.type == 'TEMPLATE_MIDDLE').toList();
    expect(middles.length, 1);
  });

  test('gap044b_simple_template_still_works', () {
    // Sanity check: simple `${x}` (only NAME, no operators) must
    // still work.
    final tokens = tokenizeJavascriptTyped(
      'var s = `hello \${x}!`;',
      EsVersion.es2025,
    );
    expect(findTemplateTail(tokens), isNotNull);
  });

  test('tokenize_with_cv_disabled_log_still_returns_tokens', () {
    // Per CLOC03, when the log is disabled, create() still returns
    // IDs (so call sites stay shape-identical) but no entries get
    // stored.
    final cv = CVLog(enabled: false);
    final tokens =
        tokenizeJavascriptWithCv('var x = 1;', 'off.js', EsVersion.es5, cv);
    expect(tokens, isNotEmpty);
    // Log has no entries, but tokens do have (synthetic) IDs.
    for (final t in tokens) {
      expect(t.cv, isNotEmpty);
    }
  });

  test('unknown_version_throws_with_valid_values', () {
    // Not a reference mirror (the reference returns Err(String));
    // pins the Dart throwing contract.
    expect(() => tokenizeJavascript('1;', 'es2099'),
        throwsA(isA<UnknownJavascriptVersion>()));
    try {
      tokenizeJavascript('1;', 'es2099');
      fail('must throw');
    } on UnknownJavascriptVersion catch (e) {
      expect(e.message, contains("Unknown JavaScript/ECMAScript"));
      expect(e.message, contains("'es2099'"));
      expect(e.message, contains('"es2025"'));
      expect('$e', e.message);
    }
  });

  test('versioned_keywords_promote_per_edition', () {
    // Extras (not mirrors): `let` is a plain NAME in es5 but a
    // keyword from es2015 on; `var` is a keyword everywhere.
    expect(tokenizeJavascript('let', 'es5')[0].type, 'NAME');
    expect(tokenizeJavascript('let', 'es2015')[0].type, 'KEYWORD');
    expect(tokenizeJavascript('var', 'es1')[0].type, 'KEYWORD');
  });

  test('generic_empty_version_lexes_subset_grammar', () {
    // Extras: the "" version selects the generic subset grammar.
    final tokens = tokenizeJavascript('x === 1;', '');
    expect(tokenValues(tokens), ['x', '===', '1', ';', '']);
  });

  test('token_with_cv_value_semantics', () {
    // Extras: TokenWithCv equality / hash / string.
    final t = tokenizeJavascriptTyped('a', EsVersion.es2025)[0];
    const id = 'a3f1.1';
    expect(TokenWithCv(token: t, cv: id), TokenWithCv(token: t, cv: id));
    expect(TokenWithCv(token: t, cv: id).hashCode,
        TokenWithCv(token: t, cv: id).hashCode);
    expect(TokenWithCv(token: t, cv: id).toString(), contains('TokenWithCv'));
    expect(TokenWithCv(token: t, cv: id) == TokenWithCv(token: t, cv: 'x'),
        isFalse);
  });

  test('bare_unicode_line_terminators_split_tokens', () {
    // Portable kernel of lexical_ranges'
    // bare_unicode_line_terminators_are_supported (the snapshot half
    // needs engine support Dart lacks).
    for (final sep in [ls, ps]) {
      final tokens = tokenizeJavascriptTyped('a${sep}b', EsVersion.es2025);
      expect(tokens.length, 3);
      expect(tokens[0].value, 'a');
      expect(tokens[1].value, 'b');
    }
  });
}
