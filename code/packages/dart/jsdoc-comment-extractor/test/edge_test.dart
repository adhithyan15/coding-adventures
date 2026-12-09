/// Edge tests: value semantics, whitespace-table corners,
/// multi-byte spans, lone surrogates, opener/closer corners, and
/// the continuation-prefix table.
library;

import 'package:coding_adventures_jsdoc_comment_extractor/jsdoc_comment_extractor.dart';
import 'package:coding_adventures_javascript_tokens/javascript_tokens.dart';
import 'package:test/test.dart';

void main() {
  test('value_semantics', () {
    const a = BlockComment(span: Span(0, 5), inner: '', anchorByte: 0);
    const b = BlockComment(span: Span(0, 5), inner: '', anchorByte: 0);
    expect(a, b);
    expect(a.hashCode, b.hashCode);
    expect(a,
        isNot(const BlockComment(span: Span(0, 6), inner: '', anchorByte: 0)));
    expect(a,
        isNot(const BlockComment(span: Span(0, 5), inner: 'x', anchorByte: 0)));
    expect(a,
        isNot(const BlockComment(span: Span(0, 5), inner: '', anchorByte: 1)));
    expect(a, isNot('a comment'));
  });

  test('whitespace_table_corners', () {
    // NEL (U+0085) IS Rust whitespace (Dart's own trim keeps it):
    // stripped as padding.
    expect(extractBlockComments('/**\u0085@type\u0085*/')[0].inner, '@type');
    // NBSP (U+00A0) is whitespace on both sides: stripped.
    expect(extractBlockComments('/**\u00A0@type\u00A0*/')[0].inner, '@type');
    // ZWNBSP/FEFF (U+FEFF) is NOT Rust whitespace (but Dart's own
    // trim strips it): kept verbatim.
    expect(extractBlockComments('/**\uFEFF@type\uFEFF*/')[0].inner,
        '\uFEFF@type\uFEFF');
    // EN SPACE (U+2000) stripped; IDEOGRAPHIC SPACE (U+3000) stripped.
    expect(extractBlockComments('/**\u2000@type\u2000*/')[0].inner, '@type');
    expect(extractBlockComments('/**\u3000@type\u3000*/')[0].inner, '@type');
    // Stacked BOMs: Dart's decoder strips one leading BOM, so the
    // lane re-attaches the counted difference (found by the
    // differential).
    expect(extractBlockComments('/**\uFEFF\uFEFF@type*/')[0].inner,
        '\uFEFF\uFEFF@type');
  });

  test('continuation_prefix_table', () {
    // Bare `*` with no trailing space.
    expect(extractBlockComments('/**\n*@type\n*/')[0].inner, '@type');
    // `*` followed by two spaces: only one is eaten (interior
    // space survives because the final trim only strips the edges).
    expect(extractBlockComments('/**x\n*  @type\n*/')[0].inner, 'x\n @type');
    expect(extractBlockComments('/**x\n* @type\n*/')[0].inner, 'x\n@type');
    // No asterisk: line untouched (then whole-trimmed).
    expect(extractBlockComments('/**\nplain\n*/')[0].inner, 'plain');
    // Asterisk mid-line is body, not a marker.
    expect(extractBlockComments('/**\na * b\n*/')[0].inner, 'a * b');
    // First-line `*` is body, never a marker.
    expect(extractBlockComments('/***x\n*/')[0].inner, '*x');
  });

  test('multibyte_spans_count_bytes', () {
    // '\u00E9' is 2 bytes in UTF-8; spans are byte offsets.
    const src = '/** h\u00E9llo */';
    final comments = extractBlockComments(src);
    expect(comments.length, 1);
    expect(comments[0].span, const Span(0, 13));
    expect(comments[0].inner, 'h\u00E9llo');
    // Astral character (4 bytes, surrogate pair in UTF-16).
    const astral = '/** \u{1D11E} */';
    final comments2 = extractBlockComments(astral);
    expect(comments2[0].inner, '\u{1D11E}');
    expect(comments2[0].span.end - comments2[0].span.start, 11);
  });

  test('lone_surrogates_rejected', () {
    // Outside the reference's `&str` domain; rejected rather
    // than silently substituted (which would shift offsets).
    expect(
        () => extractBlockComments('/** \uD800 */'), throwsA(isArgumentError));
    expect(
        () => extractBlockComments('/** \uDC00 */'), throwsA(isArgumentError));
    expect(() => extractBlockComments('\uD800'), throwsA(isArgumentError));
    // A trailing high surrogate at end of input.
    expect(() => extractBlockComments('ab\uD800'), throwsA(isArgumentError));
    // Well-formed pairs pass through.
    expect(extractBlockComments('/** \u{1D11E} */').length, 1);
  });

  test('adjacent_comments_both_found', () {
    final comments = extractBlockComments('/** a *//** b */');
    expect(comments.map((c) => c.inner), ['a', 'b']);
  });

  test('opener_inside_comment_body_is_not_nested', () {
    // Scanning resumes past the first `*/`; an inner `/**` is body.
    final comments = extractBlockComments('/** outer /** inner */ tail */');
    expect(comments.length, 1);
    expect(comments[0].inner, 'outer /** inner');
  });

  test('unterminated_after_valid_comment_keeps_prefix', () {
    final comments = extractBlockComments('/** done */ code /** unterminated');
    expect(comments.length, 1);
    expect(comments[0].inner, 'done');
  });

  test('empty_comment_adjacent_to_jsdoc', () {
    // `/**/` skipped (2 bytes), then real JSDoc found.
    final comments = extractBlockComments('/**//** x */');
    expect(comments.length, 1);
    expect(comments[0].inner, 'x');
    expect(comments[0].span.start, 4);
  });

  test('crlf_line_endings', () {
    // Split is on `\n` only; `\r` survives mid-line but the final
    // trim removes edge ones.
    final comments = extractBlockComments('/**\r\n * @type\r\n */');
    expect(comments.length, 1);
    expect(comments[0].inner, '@type');
  });

  test('slash_star_slash_corners', () {
    // `/***/`: byte 3 is `*`, not `/`, so this is a valid empty
    // JSDoc comment (consistent with the `/***/let x;` mirror).
    final comments = extractBlockComments('/***/');
    expect(comments.length, 1);
    expect(comments[0].inner, '');
    expect(comments[0].span.end - comments[0].span.start, 5);
    // Bare opener at end of input (fewer than 4 bytes left).
    expect(extractBlockComments('ab/**'), isEmpty);
    expect(extractBlockComments('/**'), isEmpty);
  });

  test('clean_inner_and_strip_prefix_directly', () {
    expect(cleanInner('  padded  '), 'padded');
    expect(cleanInner('a\n * b\n *\n * c'), 'a\nb\n\nc');
    expect(stripContinuationPrefix(' * @x'), '@x');
    expect(stripContinuationPrefix('   *'), '');
    expect(stripContinuationPrefix('no asterisk'), 'no asterisk');
    expect(stripContinuationPrefix('*nospace'), 'nospace');
  });

  test('rust_trim_matches_rust_whitespace_set', () {
    expect(rustTrim(' \t\n\r\x0B\x0Cx '), 'x');
    expect(rustTrimStart('   x'), 'x');
    expect(rustTrim('x'), 'x');
    expect(rustTrim(''), '');
    expect(rustTrim('   '), '');
    expect(isRustWhitespace(0x20), isTrue);
    expect(isRustWhitespace(0x85), isTrue);
    expect(isRustWhitespace(0xFEFF), isFalse);
    expect(isRustWhitespace(0x41), isFalse);
  });
}
