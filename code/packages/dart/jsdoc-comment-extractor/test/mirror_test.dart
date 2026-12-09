/// Mirror tests for `coding_adventures_jsdoc_comment_extractor`:
/// the reference unit tests in
/// `jsdoc-comment-extractor/src/lib.rs`, ported 1:1.
library;

import 'package:coding_adventures_jsdoc_comment_extractor/jsdoc_comment_extractor.dart';
import 'package:coding_adventures_javascript_tokens/javascript_tokens.dart';
import 'package:test/test.dart';

void main() {
  test('empty_source_yields_nothing', () {
    expect(extractBlockComments(''), isEmpty);
  });

  test('source_with_no_comments_yields_nothing', () {
    expect(extractBlockComments('let x = 1; var y = 2;'), isEmpty);
  });

  test('single_line_jsdoc_extracts_cleanly', () {
    const src = 'let x = 1; /** @type {number} */ let y = 2;';
    final comments = extractBlockComments(src);
    expect(comments.length, 1);
    final c = comments[0];
    expect(c.inner, '@type {number}');
    // The span starts at the `/` of `/**` and ends one past the `/` of `*/`.
    final start = src.indexOf('/**');
    final end = src.indexOf('*/') + 2;
    expect(c.span, Span(start, end));
    expect(c.anchorByte, start);
  });

  test('multi_line_jsdoc_strips_continuation_prefix', () {
    const src = '/**\n'
        ' * @param {string} name\n'
        ' * @returns {boolean}\n'
        ' */\n'
        'function f(name) {}\n';
    final comments = extractBlockComments(src);
    expect(comments.length, 1);
    expect(comments[0].inner, '@param {string} name\n@returns {boolean}');
  });

  test('multiple_comments_are_returned_in_order', () {
    const src = '/** @type {number} */ let x = 1;\n'
        '/** @type {string} */ let y = \'two\';\n';
    final comments = extractBlockComments(src);
    expect(comments.length, 2);
    expect(comments[0].inner, '@type {number}');
    expect(comments[1].inner, '@type {string}');
    // Spans are non-overlapping and ordered.
    expect(comments[0].span.end <= comments[1].span.start, isTrue);
  });

  test('empty_jsdoc_comment_extracts_empty_inner', () {
    const src = '/***/let x;';
    final comments = extractBlockComments(src);
    expect(comments.length, 1);
    expect(comments[0].inner, '');
    // span covers /***/ — 5 bytes.
    expect(comments[0].span, const Span(0, 5));
  });

  test('non_jsdoc_block_comment_is_skipped', () {
    // Single-asterisk block comment is NOT JSDoc.
    const src = '/* @type {number} */ let x;';
    expect(extractBlockComments(src), isEmpty);
  });

  test('empty_non_jsdoc_block_comment_is_skipped', () {
    // `/**/ ` is a `/* */ ` empty block comment, not JSDoc.
    const src = '/**/let x;';
    expect(extractBlockComments(src), isEmpty);
  });

  test('triple_star_after_open_is_still_jsdoc', () {
    // `/*** ... */` — many JSDoc tools accept this; we do too.
    const src = '/*** @type {number} */ let x;';
    final comments = extractBlockComments(src);
    expect(comments.length, 1);
    expect(comments[0].inner, '* @type {number}');
    // The third `*` is treated as part of the inner body. That
    // matches what jsdoc.app and TypeScript's checkJs do.
  });

  test('unterminated_comment_stops_scanning_gracefully', () {
    const src = 'let x = 1; /** unterminated\n   * still going';
    // Pipeline-friendly behavior: bail rather than panic. The lexer
    // pipeline would surface this as an error one level up.
    final comments = extractBlockComments(src);
    expect(comments, isEmpty, reason: 'expected no comments, got $comments');
  });

  test('comment_with_tabs_in_continuation_strips_correctly', () {
    const src = '/**\n\t* @type {string}\n\t*/\n';
    final comments = extractBlockComments(src);
    expect(comments.length, 1);
    expect(comments[0].inner, '@type {string}');
  });

  test('block_comment_inside_string_is_a_false_positive_v1', () {
    // DOCUMENTED LIMITATION (CLOC05 §"v1 scope notes"): v1 doesn't
    // pre-strip string literals, so a `/** */` inside a string IS
    // reported. The AST-driven follow-up gets this right.
    const src = 'let s = "/** not really a comment */";';
    final comments = extractBlockComments(src);
    expect(comments.length, 1,
        reason: 'v1 limitation: comments inside strings are still extracted');
    expect(comments[0].inner, 'not really a comment');
  });

  test('anchor_byte_matches_span_start', () {
    final comments = extractBlockComments('  /** @type {boolean} */');
    expect(comments.length, 1);
    expect(comments[0].anchorByte, comments[0].span.start);
  });

  test('empty_blank_lines_inside_comment_preserved', () {
    // Paragraph break between two tags should survive.
    const src = '/**\n'
        ' * First paragraph.\n'
        ' *\n'
        ' * @type {number}\n'
        ' */\n';
    final comments = extractBlockComments(src);
    expect(comments.length, 1);
    final inner = comments[0].inner;
    // The two halves are joined by exactly one blank line.
    expect(inner, contains('First paragraph.'));
    expect(inner, contains('@type {number}'));
    expect(inner, contains('\n\n'),
        reason: 'expected blank line between halves; got $inner');
  });
}
