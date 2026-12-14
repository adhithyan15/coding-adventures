import 'dart:io';
import 'dart:convert';
import 'dart:typed_data';

import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';
import 'package:coding_adventures_wasm_wast_parser/src/errors.dart';
import 'package:coding_adventures_wasm_wast_parser/src/sexpr.dart';
import 'package:coding_adventures_wasm_wast_parser/src/tokenizer.dart';

List<String> atoms(List<SpannedToken> toks) => [
      for (final t in toks)
        if (t.token is Atom) (t.token as Atom).value,
    ];

Future<void> main(List<String> args) async {
  final suite = Suite()
    ..add('tokenizer/tokenizes_parens_and_atoms', (_) {
      final toks = tokenize('(module (func \$f))');
      expect([for (final t in toks) t.token]).toEqual([
        const LParen(),
        const Atom('module'),
        const LParen(),
        const Atom('func'),
        const Atom('\$f'),
        const RParen(),
        const RParen(),
      ]);

      return const Pass();
    })
    ..add('tokenizer/line_comment_runs_to_newline_only', (_) {
      final toks = tokenize('(a ;; comment (b)\n  c)');
      expect(atoms(toks)).toEqual(['a', 'c']);

      return const Pass();
    })
    ..add('tokenizer/line_comment_terminates_at_a_bare_carriage_return', (_) {
      // Old-Mac-style line endings (`\r` alone, no `\n`) must also end a
      // `;;` comment.
      final toks = tokenize('(a ;; comment (b)\r  c)');
      expect(atoms(toks)).toEqual(['a', 'c']);

      return const Pass();
    })
    ..add('tokenizer/line_comment_terminates_at_crlf', (_) {
      final toks = tokenize('(a ;; comment (b)\r\n  c)');
      expect(atoms(toks)).toEqual(['a', 'c']);

      return const Pass();
    })
    ..add('tokenizer/block_comment_is_nestable', (_) {
      // A comment containing another comment must be consumed as ONE
      // comment, not close at the first `;)`.
      final toks = tokenize('(a (; outer (; inner ;) still-outer ;) b)');
      expect(atoms(toks)).toEqual(['a', 'b']);

      return const Pass();
    })
    ..add('tokenizer/unterminated_block_comment_is_an_error', (_) {
      expect(() => tokenize('(a (; never closes'))
          .toThrow(UnterminatedBlockComment);

      return const Pass();
    })
    ..add('tokenizer/string_decodes_standard_escapes', (_) {
      final toks = tokenize(" \"a\\nb\\tc\\\\d\\\"e\\'f\" ");
      expect(toks.length).toEqual(1);
      final tok = toks[0].token;
      expect(tok is Str).toBeTruthy();
      expect((tok as Str).bytes.toList())
          .toEqual(utf8.encode('a\nb\tc\\d"e\'f').toList());

      return const Pass();
    })
    ..add('tokenizer/string_decodes_raw_hex_byte_escape', (_) {
      // \FF is not valid UTF-8 on its own -- this is exactly the mechanism
      // assert_malformed fixtures use to embed invalid bytes.
      final toks = tokenize(" \"\\ff\\00\\41\" ");
      final tok = toks[0].token;
      expect(tok is Str).toBeTruthy();
      expect((tok as Str).bytes.toList()).toEqual([0xff, 0x00, 0x41]);

      return const Pass();
    })
    ..add('tokenizer/string_decodes_unicode_escape', (_) {
      final toks = tokenize(" \"\\u{48}\\u{49}\" ");
      final tok = toks[0].token;
      expect(tok is Str).toBeTruthy();
      expect((tok as Str).bytes.toList()).toEqual(utf8.encode('HI').toList());

      return const Pass();
    })
    ..add('tokenizer/unterminated_string_is_an_error', (_) {
      expect(() => tokenize(r' "no closing quote '))
          .toThrow(UnterminatedString);

      return const Pass();
    })
    ..add('tokenizer/string_can_contain_parens_and_semicolons', (_) {
      final toks = tokenize(r' "(a;;b)" ');
      final tok = toks[0].token;
      expect(tok is Str).toBeTruthy();
      expect((tok as Str).bytes.toList())
          .toEqual(utf8.encode('(a;;b)').toList());

      return const Pass();
    })
    ..add('tokenizer/numeric_and_identifier_atoms_round_trip', (_) {
      final toks = tokenize('-0x1.8p3 nan:0x1 \$my-id 1_000_000');
      expect(atoms(toks))
          .toEqual(['-0x1.8p3', 'nan:0x1', '\$my-id', '1_000_000']);

      return const Pass();
    })
    ..add('tokenizer/a_raw_unescaped_newline_inside_a_string_is_illegal', (_) {
      try {
        tokenize('"a\nb"');
        throw BootstrapAssertionError('expected IllegalStringCharacter');
      } on IllegalStringCharacter catch (e) {
        expect(e.byte).toEqual(0x0A);
      }

      return const Pass();
    })
    ..add('tokenizer/a_raw_del_byte_inside_a_string_is_illegal', (_) {
      final src = '"a\u{7f}b"';
      try {
        tokenize(src);
        throw BootstrapAssertionError('expected IllegalStringCharacter');
      } on IllegalStringCharacter catch (e) {
        expect(e.byte).toEqual(0x7F);
      }

      return const Pass();
    })
    ..add('tokenizer/a_raw_tab_inside_a_string_is_illegal_but_the_escape_works',
        (_) {
      try {
        tokenize('"a\tb"');
        throw BootstrapAssertionError('expected IllegalStringCharacter');
      } on IllegalStringCharacter catch (e) {
        expect(e.byte).toEqual(0x09);
      }
      final toks = tokenize("\"a\\tb\"");
      final tok = toks[0].token;
      expect(tok is Str).toBeTruthy();
      expect((tok as Str).bytes.toList()).toEqual(utf8.encode('a\tb').toList());

      return const Pass();
    })
    ..add('tokenizer/a_simple_annotation_tokenizes_as_a_normal_list', (_) {
      final toks = tokenize('(@a)');
      expect([for (final t in toks) t.token])
          .toEqual([const LParen(), const Atom('@a'), const RParen()]);

      return const Pass();
    })
    ..add(
        'tokenizer/an_annotation_body_with_punctuation_the_ordinary_tokenizer_would_reject_is_fine',
        (_) {
      // `,`/`;`/`]`/`[`/`{`/`}` are all illegal in an ordinary WAT atom,
      // but perfectly legal inside an annotation's body.
      final toks = tokenize(r'(@a , ; ] [ }} }x{ ({) ,{{};}] ;)');
      expect([for (final t in toks) t.token])
          .toEqual([const LParen(), const Atom('@a'), const RParen()]);

      return const Pass();
    })
    ..add(
        'tokenizer/an_annotation_body_can_contain_a_nested_block_comment_with_a_stray_close_paren',
        (_) {
      // The block comment's own internal `)` must not end the annotation
      // early.
      final toks = tokenize('(@a (;bla;) (; ) ;) )');
      expect([for (final t in toks) t.token])
          .toEqual([const LParen(), const Atom('@a'), const RParen()]);

      return const Pass();
    })
    ..add(
        'tokenizer/an_annotation_body_can_contain_a_line_comment_with_a_stray_close_paren',
        (_) {
      final toks = tokenize('(@a ;; bla)\n)');
      expect([for (final t in toks) t.token])
          .toEqual([const LParen(), const Atom('@a'), const RParen()]);

      return const Pass();
    })
    ..add(
        'tokenizer/an_annotation_with_an_adjacent_quoted_id_tokenizes_id_and_body_separately',
        (_) {
      final toks = tokenize(r'(@"a")');
      expect([for (final t in toks) t.token]).toEqual([
        const LParen(),
        const Atom('@'),
        Str(Uint8List.fromList(utf8.encode('a'))),
        const RParen(),
      ]);

      return const Pass();
    })
    ..add('tokenizer/a_raw_control_byte_inside_an_annotation_body_is_illegal',
        (_) {
      try {
        tokenize('(@a \x00)');
        throw BootstrapAssertionError('expected UnexpectedByte');
      } on UnexpectedByte catch (e) {
        expect(e.byte).toEqual(0x00);
      }

      return const Pass();
    })
    ..add('tokenizer/a_raw_non_ascii_byte_inside_an_annotation_body_is_illegal',
        (_) {
      // Both non-ASCII TEXT ("Heiße Würstchen") and a raw invalid-UTF-8
      // byte are rejected the same way: any byte with the top bit set,
      // outside of a string, is simply not allowed in an annotation body.
      expect(() => tokenize('(@a Heiße)')).toThrow();

      return const Pass();
    })
    ..add('tokenizer/an_unclosed_annotation_is_an_error', (_) {
      expect(() => tokenize('(@a')).toThrow();
      expect(() => tokenize('(@a (y (z))')).toThrow();

      return const Pass();
    })
    ..add(
        'tokenizer/nested_annotation_like_forms_inside_an_annotation_body_are_just_more_body',
        (_) {
      final toks = tokenize('(@a @ @x (@x) (@x y) (@) (@ x))');
      expect([for (final t in toks) t.token])
          .toEqual([const LParen(), const Atom('@a'), const RParen()]);

      return const Pass();
    })
    ..add('sexpr/parses_nested_lists', (_) {
      final exprs = parseSource('(module (func \$f (param i32)))');
      expect(exprs.length).toEqual(1);
      final module = exprs[0].asList()!;
      expect(module[0].asAtom()).toEqual('module');
      final func = module[1].asList()!;
      expect(func[0].asAtom()).toEqual('func');
      expect(func[1].asAtom()).toEqual('\$f');

      return const Pass();
    })
    ..add('sexpr/folded_instruction_is_just_a_list', (_) {
      // (i32.add (i32.const 1) (local.get 0)) is structurally identical
      // to any other nested list -- no special-casing needed here.
      final exprs = parseSource('(i32.add (i32.const 1) (local.get 0))');
      final list = exprs[0].asList()!;
      expect(list[0].asAtom()).toEqual('i32.add');
      expect(list.length).toEqual(3);

      return const Pass();
    })
    ..add('sexpr/unclosed_list_is_an_error', (_) {
      expect(() => parseSource('(module (func')).toThrow();

      return const Pass();
    })
    ..add('sexpr/stray_close_paren_is_an_error', (_) {
      expect(() => parseSource(')')).toThrow();

      return const Pass();
    })
    ..add('sexpr/is_keyword_list_matches_head_atom', (_) {
      final exprs = parseSource('(func \$f)');
      expect(exprs[0].isKeywordList('func')).toBeTruthy();
      expect(exprs[0].isKeywordList('import')).toBeFalsy();

      return const Pass();
    })
    ..add('sexpr/a_top_level_annotation_disappears_entirely', (_) {
      final exprs = parseSource('(@a) (func)');
      expect(exprs.length).toEqual(1);
      expect(exprs[0].isKeywordList('func')).toBeTruthy();

      return const Pass();
    })
    ..add(
        'sexpr/an_annotation_nested_inside_a_list_disappears_leaving_the_rest_intact',
        (_) {
      final exprs = parseSource('(func (@a) (param i32) (@a) (result i32))');
      final func = exprs[0].asList()!;
      // Exactly `func`, `(param i32)`, `(result i32)` -- both annotations
      // gone, nothing else disturbed.
      expect(func.length).toEqual(3);
      expect(func[0].asAtom()).toEqual('func');
      expect(func[1].isKeywordList('param')).toBeTruthy();
      expect(func[2].isKeywordList('result')).toBeTruthy();

      return const Pass();
    })
    ..add('sexpr/annotations_are_stripped_at_every_depth_of_nesting', (_) {
      final exprs = parseSource('(a (b (@x) (c (@y) d)))');
      final a = exprs[0].asList()!;
      final b = a[1].asList()!;
      expect(b.length).toEqual(2); // "b", (c d) -- (@x) gone
      final c = b[1].asList()!;
      expect(c.length).toEqual(2); // "c", "d" -- (@y) gone

      return const Pass();
    })
    ..add('sexpr/an_annotation_whose_own_body_is_never_visited', (_) {
      // Once a list is recognized as an annotation, its contents -- no
      // matter how deeply nested or exotic -- are discarded whole,
      // without recursing into them for further stripping.
      final exprs = parseSource('(@a (b (c (d)))) (func)');
      expect(exprs.length).toEqual(1);
      expect(exprs[0].isKeywordList('func')).toBeTruthy();

      return const Pass();
    })
    ..add('sexpr/a_bare_at_sign_with_no_id_is_empty_annotation_id', (_) {
      expect(() => parseSource('(@)')).toThrow(EmptyAnnotationId);

      return const Pass();
    })
    ..add('sexpr/at_sign_then_whitespace_then_an_id_is_empty_annotation_id',
        (_) {
      // The id must be IMMEDIATELY adjacent to `@` -- a separate atom
      // after whitespace doesn't count as the id.
      expect(() => parseSource('(@ x)')).toThrow(EmptyAnnotationId);

      return const Pass();
    })
    ..add('sexpr/an_adjacent_quoted_id_is_a_valid_annotation', (_) {
      final exprs = parseSource(r'(@"a") (func)');
      expect(exprs.length).toEqual(1);
      expect(exprs[0].isKeywordList('func')).toBeTruthy();

      return const Pass();
    })
    ..add('sexpr/an_adjacent_but_empty_quoted_id_is_empty_annotation_id', (_) {
      expect(() => parseSource(r'(@"")')).toThrow(EmptyAnnotationId);

      return const Pass();
    })
    ..add('sexpr/a_non_adjacent_quoted_id_is_empty_annotation_id', (_) {
      expect(() => parseSource(r'(@ "a")')).toThrow(EmptyAnnotationId);

      return const Pass();
    });

  exitCode = await runMain(suite, args);
}
