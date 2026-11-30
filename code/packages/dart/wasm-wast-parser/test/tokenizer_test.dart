/// Mirror of the reference `tokenizer` and `sexpr` test modules.
library;

import 'dart:convert';
import 'dart:typed_data';

import 'package:coding_adventures_wasm_wast_parser/src/errors.dart';
import 'package:coding_adventures_wasm_wast_parser/src/sexpr.dart';
import 'package:coding_adventures_wasm_wast_parser/src/tokenizer.dart';
import 'package:test/test.dart';

List<String> atoms(List<SpannedToken> toks) => [
      for (final t in toks)
        if (t.token is Atom) (t.token as Atom).value,
    ];

void main() {
  group('tokenizer', () {
    test('tokenizes_parens_and_atoms', () {
      final toks = tokenize('(module (func \$f))');
      expect(
        [for (final t in toks) t.token],
        [
          const LParen(),
          const Atom('module'),
          const LParen(),
          const Atom('func'),
          const Atom('\$f'),
          const RParen(),
          const RParen(),
        ],
      );
    });

    test('line_comment_runs_to_newline_only', () {
      final toks = tokenize('(a ;; comment (b)\n  c)');
      expect(atoms(toks), ['a', 'c']);
    });

    test('line_comment_terminates_at_a_bare_carriage_return', () {
      // Old-Mac-style line endings (`\r` alone, no `\n`) must also end a
      // `;;` comment.
      final toks = tokenize('(a ;; comment (b)\r  c)');
      expect(atoms(toks), ['a', 'c']);
    });

    test('line_comment_terminates_at_crlf', () {
      final toks = tokenize('(a ;; comment (b)\r\n  c)');
      expect(atoms(toks), ['a', 'c']);
    });

    test('block_comment_is_nestable', () {
      // A comment containing another comment must be consumed as ONE
      // comment, not close at the first `;)`.
      final toks = tokenize('(a (; outer (; inner ;) still-outer ;) b)');
      expect(atoms(toks), ['a', 'b']);
    });

    test('unterminated_block_comment_is_an_error', () {
      expect(() => tokenize('(a (; never closes'),
          throwsA(isA<UnterminatedBlockComment>()));
    });

    test('string_decodes_standard_escapes', () {
      final toks = tokenize(" \"a\\nb\\tc\\\\d\\\"e\\'f\" ");
      expect(toks.length, 1);
      final tok = toks[0].token;
      expect(tok, isA<Str>());
      expect(
        (tok as Str).bytes,
        utf8.encode('a\nb\tc\\d"e\'f'),
      );
    });

    test('string_decodes_raw_hex_byte_escape', () {
      // \FF is not valid UTF-8 on its own -- this is exactly the mechanism
      // assert_malformed fixtures use to embed invalid bytes.
      final toks = tokenize(" \"\\ff\\00\\41\" ");
      final tok = toks[0].token;
      expect(tok, isA<Str>());
      expect((tok as Str).bytes, [0xff, 0x00, 0x41]);
    });

    test('string_decodes_unicode_escape', () {
      final toks = tokenize(" \"\\u{48}\\u{49}\" ");
      final tok = toks[0].token;
      expect(tok, isA<Str>());
      expect((tok as Str).bytes, utf8.encode('HI'));
    });

    test('unterminated_string_is_an_error', () {
      expect(() => tokenize(r' "no closing quote '),
          throwsA(isA<UnterminatedString>()));
    });

    test('string_can_contain_parens_and_semicolons', () {
      final toks = tokenize(r' "(a;;b)" ');
      final tok = toks[0].token;
      expect(tok, isA<Str>());
      expect((tok as Str).bytes, utf8.encode('(a;;b)'));
    });

    test('numeric_and_identifier_atoms_round_trip', () {
      final toks = tokenize('-0x1.8p3 nan:0x1 \$my-id 1_000_000');
      expect(atoms(toks), ['-0x1.8p3', 'nan:0x1', '\$my-id', '1_000_000']);
    });

    test('a_raw_unescaped_newline_inside_a_string_is_illegal', () {
      try {
        tokenize('"a\nb"');
        fail('expected IllegalStringCharacter');
      } on IllegalStringCharacter catch (e) {
        expect(e.byte, 0x0A);
      }
    });

    test('a_raw_del_byte_inside_a_string_is_illegal', () {
      final src = '"a\u{7f}b"';
      try {
        tokenize(src);
        fail('expected IllegalStringCharacter');
      } on IllegalStringCharacter catch (e) {
        expect(e.byte, 0x7F);
      }
    });

    test('a_raw_tab_inside_a_string_is_illegal_but_the_escape_works', () {
      try {
        tokenize('"a\tb"');
        fail('expected IllegalStringCharacter');
      } on IllegalStringCharacter catch (e) {
        expect(e.byte, 0x09);
      }
      final toks = tokenize("\"a\\tb\"");
      final tok = toks[0].token;
      expect(tok, isA<Str>());
      expect((tok as Str).bytes, utf8.encode('a\tb'));
    });

    test('a_simple_annotation_tokenizes_as_a_normal_list', () {
      final toks = tokenize('(@a)');
      expect(
        [for (final t in toks) t.token],
        [const LParen(), const Atom('@a'), const RParen()],
      );
    });

    test(
        'an_annotation_body_with_punctuation_the_ordinary_tokenizer_would_reject_is_fine',
        () {
      // `,`/`;`/`]`/`[`/`{`/`}` are all illegal in an ordinary WAT atom,
      // but perfectly legal inside an annotation's body.
      final toks = tokenize(r'(@a , ; ] [ }} }x{ ({) ,{{};}] ;)');
      expect(
        [for (final t in toks) t.token],
        [const LParen(), const Atom('@a'), const RParen()],
      );
    });

    test(
        'an_annotation_body_can_contain_a_nested_block_comment_with_a_stray_close_paren',
        () {
      // The block comment's own internal `)` must not end the annotation
      // early.
      final toks = tokenize('(@a (;bla;) (; ) ;) )');
      expect(
        [for (final t in toks) t.token],
        [const LParen(), const Atom('@a'), const RParen()],
      );
    });

    test(
        'an_annotation_body_can_contain_a_line_comment_with_a_stray_close_paren',
        () {
      final toks = tokenize('(@a ;; bla)\n)');
      expect(
        [for (final t in toks) t.token],
        [const LParen(), const Atom('@a'), const RParen()],
      );
    });

    test(
        'an_annotation_with_an_adjacent_quoted_id_tokenizes_id_and_body_separately',
        () {
      final toks = tokenize(r'(@"a")');
      expect(
        [for (final t in toks) t.token],
        [
          const LParen(),
          const Atom('@'),
          Str(Uint8List.fromList(utf8.encode('a'))),
          const RParen(),
        ],
      );
    });

    test('a_raw_control_byte_inside_an_annotation_body_is_illegal', () {
      try {
        tokenize('(@a \x00)');
        fail('expected UnexpectedByte');
      } on UnexpectedByte catch (e) {
        expect(e.byte, 0x00);
      }
    });

    test('a_raw_non_ascii_byte_inside_an_annotation_body_is_illegal', () {
      // Both non-ASCII TEXT ("Heiße Würstchen") and a raw invalid-UTF-8
      // byte are rejected the same way: any byte with the top bit set,
      // outside of a string, is simply not allowed in an annotation body.
      expect(() => tokenize('(@a Heiße)'), throwsA(anything));
    });

    test('an_unclosed_annotation_is_an_error', () {
      expect(() => tokenize('(@a'), throwsA(anything));
      expect(() => tokenize('(@a (y (z))'), throwsA(anything));
    });

    test('nested_annotation_like_forms_inside_an_annotation_body_are_just_more_body',
        () {
      final toks = tokenize('(@a @ @x (@x) (@x y) (@) (@ x))');
      expect(
        [for (final t in toks) t.token],
        [const LParen(), const Atom('@a'), const RParen()],
      );
    });
  });

  group('sexpr', () {
    test('parses_nested_lists', () {
      final exprs = parseSource('(module (func \$f (param i32)))');
      expect(exprs.length, 1);
      final module = exprs[0].asList()!;
      expect(module[0].asAtom(), 'module');
      final func = module[1].asList()!;
      expect(func[0].asAtom(), 'func');
      expect(func[1].asAtom(), '\$f');
    });

    test('folded_instruction_is_just_a_list', () {
      // (i32.add (i32.const 1) (local.get 0)) is structurally identical
      // to any other nested list -- no special-casing needed here.
      final exprs = parseSource('(i32.add (i32.const 1) (local.get 0))');
      final list = exprs[0].asList()!;
      expect(list[0].asAtom(), 'i32.add');
      expect(list.length, 3);
    });

    test('unclosed_list_is_an_error', () {
      expect(() => parseSource('(module (func'), throwsA(anything));
    });

    test('stray_close_paren_is_an_error', () {
      expect(() => parseSource(')'), throwsA(anything));
    });

    test('is_keyword_list_matches_head_atom', () {
      final exprs = parseSource('(func \$f)');
      expect(exprs[0].isKeywordList('func'), isTrue);
      expect(exprs[0].isKeywordList('import'), isFalse);
    });

    test('a_top_level_annotation_disappears_entirely', () {
      final exprs = parseSource('(@a) (func)');
      expect(exprs.length, 1);
      expect(exprs[0].isKeywordList('func'), isTrue);
    });

    test('an_annotation_nested_inside_a_list_disappears_leaving_the_rest_intact',
        () {
      final exprs =
          parseSource('(func (@a) (param i32) (@a) (result i32))');
      final func = exprs[0].asList()!;
      // Exactly `func`, `(param i32)`, `(result i32)` -- both annotations
      // gone, nothing else disturbed.
      expect(func.length, 3);
      expect(func[0].asAtom(), 'func');
      expect(func[1].isKeywordList('param'), isTrue);
      expect(func[2].isKeywordList('result'), isTrue);
    });

    test('annotations_are_stripped_at_every_depth_of_nesting', () {
      final exprs = parseSource('(a (b (@x) (c (@y) d)))');
      final a = exprs[0].asList()!;
      final b = a[1].asList()!;
      expect(b.length, 2); // "b", (c d) -- (@x) gone
      final c = b[1].asList()!;
      expect(c.length, 2); // "c", "d" -- (@y) gone
    });

    test('an_annotation_whose_own_body_is_never_visited', () {
      // Once a list is recognized as an annotation, its contents -- no
      // matter how deeply nested or exotic -- are discarded whole,
      // without recursing into them for further stripping.
      final exprs = parseSource('(@a (b (c (d)))) (func)');
      expect(exprs.length, 1);
      expect(exprs[0].isKeywordList('func'), isTrue);
    });

    test('a_bare_at_sign_with_no_id_is_empty_annotation_id', () {
      expect(() => parseSource('(@)'),
          throwsA(isA<EmptyAnnotationId>()));
    });

    test('at_sign_then_whitespace_then_an_id_is_empty_annotation_id', () {
      // The id must be IMMEDIATELY adjacent to `@` -- a separate atom
      // after whitespace doesn't count as the id.
      expect(() => parseSource('(@ x)'),
          throwsA(isA<EmptyAnnotationId>()));
    });

    test('an_adjacent_quoted_id_is_a_valid_annotation', () {
      final exprs = parseSource(r'(@"a") (func)');
      expect(exprs.length, 1);
      expect(exprs[0].isKeywordList('func'), isTrue);
    });

    test('an_adjacent_but_empty_quoted_id_is_empty_annotation_id', () {
      expect(() => parseSource(r'(@"")'),
          throwsA(isA<EmptyAnnotationId>()));
    });

    test('a_non_adjacent_quoted_id_is_empty_annotation_id', () {
      expect(() => parseSource(r'(@ "a")'),
          throwsA(isA<EmptyAnnotationId>()));
    });
  });
}
