/// Mirror of the reference crate's `lib.rs` test module: every
/// `#[test]` below carries the reference's exact test name, in the
/// reference's order, so the set diffs cleanly against
/// `code/packages/rust/twig-parser/src/lib.rs`.
library;

import 'package:coding_adventures_parser/parser.dart' hide Program;
import 'package:coding_adventures_twig_lexer/twig_lexer.dart' as twig_lexer;
import 'package:coding_adventures_twig_parser/src/parser.dart'
    show maxRuleDepth;
import 'package:coding_adventures_twig_parser/twig_parser.dart';
import 'package:test/test.dart';

/// Parse one expression form, failing the test on anything else.
Expr firstExpr(String src) {
  final p = parseTwig(src);
  expect(p.forms, isNotEmpty, reason: 'at least one form in $src');
  final form = p.forms.first;
  if (form is ExprForm) return form.expr;
  fail('expected an expression form, got $form');
}

/// Parse, expecting failure; return the error.
TwigParseError refused(String src) {
  try {
    parseTwig(src);
  } on TwigParseError catch (e) {
    return e;
  }
  fail('must be refused: $src');
}

void main() {
  // ---- Empty / whitespace ----

  test('empty_program', () {
    final p = parseTwig('');
    expect(p.forms, isEmpty);
  });

  test('whitespace_and_comments_only', () {
    final p = parseTwig('\n\n  ; comment\n');
    expect(p.forms, isEmpty);
  });

  // ---- Atoms ----

  test('integer_literal', () {
    final e = firstExpr('42');
    expect(e, isA<IntLit>());
    expect((e as IntLit).value, 42);
  });

  test('negative_integer_literal', () {
    final e = firstExpr('-7');
    expect(e, isA<IntLit>());
    expect((e as IntLit).value, -7);
  });

  test('integer_overflow_errors', () {
    final err = refused('99999999999999999999');
    expect(err.message, contains('does not fit in i64'));
  });

  test('bool_true_and_false', () {
    final t = firstExpr('#t');
    expect(t, isA<BoolLit>());
    expect((t as BoolLit).value, isTrue);
    final f = firstExpr('#f');
    expect(f, isA<BoolLit>());
    expect((f as BoolLit).value, isFalse);
  });

  test('nil_literal', () {
    expect(firstExpr('nil'), isA<NilLit>());
  });

  test('name_reference', () {
    final e = firstExpr('foo');
    expect(e, isA<VarRef>());
    expect((e as VarRef).name, 'foo');
  });

  test('operator_name_lexes_as_var_ref', () {
    final e = firstExpr('+');
    expect(e, isA<VarRef>());
    expect((e as VarRef).name, '+');
  });

  // ---- Quoted symbols ----

  test('quoted_short_form', () {
    final e = firstExpr("'foo");
    expect(e, isA<SymLit>());
    expect((e as SymLit).name, 'foo');
  });

  test('quoted_long_form', () {
    final e = firstExpr('(quote bar)');
    expect(e, isA<SymLit>());
    expect((e as SymLit).name, 'bar');
  });

  // ---- Apply ----

  test('simple_application', () {
    final e = firstExpr('(+ 1 2)');
    expect(e, isA<Apply>());
    final a = e as Apply;
    expect(a.args.length, 2);
    expect(a.fnExpr, isA<VarRef>());
  });

  test('nested_application', () {
    final e = firstExpr('(+ (* 2 3) 4)');
    expect(e, isA<Apply>());
    final a = e as Apply;
    expect(a.args.length, 2);
    expect(a.args[0], isA<Apply>());
    expect(a.args[1], isA<IntLit>());
  });

  test('higher_order_call', () {
    final e = firstExpr('((make-adder 5) 3)');
    expect(e, isA<Apply>());
    final a = e as Apply;
    expect(a.fnExpr, isA<Apply>());
    expect(a.args.length, 1);
  });

  // ---- if / let / begin / lambda ----

  test('if_form', () {
    final e = firstExpr('(if #t 1 2)');
    expect(e, isA<If>());
    final i = e as If;
    expect(i.cond, isA<BoolLit>());
    expect(i.thenBranch, isA<IntLit>());
    expect(i.elseBranch, isA<IntLit>());
  });

  test('let_with_two_bindings_and_multi_body', () {
    final e = firstExpr('(let ((x 1) (y 2)) (+ x y) (* x y))');
    expect(e, isA<Let>());
    final l = e as Let;
    expect(l.bindings.length, 2);
    expect(l.body.length, 2);
  });

  test('let_with_zero_bindings', () {
    final e = firstExpr('(let () 1)');
    expect(e, isA<Let>());
    final l = e as Let;
    expect(l.bindings, isEmpty);
    expect(l.body.length, 1);
  });

  test('begin_form', () {
    final e = firstExpr('(begin 1 2 3)');
    expect(e, isA<Begin>());
    expect((e as Begin).exprs.length, 3);
  });

  test('lambda_with_no_params', () {
    final e = firstExpr('(lambda () 42)');
    expect(e, isA<Lambda>());
    final l = e as Lambda;
    expect(l.params, isEmpty);
    expect(l.body.length, 1);
  });

  test('lambda_with_params', () {
    final e = firstExpr('(lambda (x y) (+ x y))');
    expect(e, isA<Lambda>());
    final l = e as Lambda;
    expect(l.params, ['x', 'y']);
    expect(l.body.length, 1);
  });

  // ---- define ----

  test('define_value', () {
    final p = parseTwig('(define x 42)');
    final form = p.forms[0];
    expect(form, isA<Define>());
    final d = form as Define;
    expect(d.name, 'x');
    expect(d.expr, isA<IntLit>());
  });

  test('define_function_sugar_lowers_to_lambda', () {
    final p = parseTwig('(define (square x) (* x x))');
    final form = p.forms[0];
    expect(form, isA<Define>());
    final d = form as Define;
    expect(d.name, 'square');
    expect(d.expr, isA<Lambda>());
    final l = d.expr as Lambda;
    expect(l.params, ['x']);
    expect(l.body.length, 1);
  });

  test('define_function_with_multi_expr_body', () {
    final p = parseTwig('(define (f x) (+ x 1) (* x 2))');
    final form = p.forms[0];
    expect(form, isA<Define>());
    final d = form as Define;
    expect(d.expr, isA<Lambda>());
    expect((d.expr as Lambda).body.length, 2);
  });

  test('define_value_rejects_extra_body', () {
    final err = refused('(define x 1 2)');
    expect(err.message, contains('(define name expr)'));
  });

  // ---- Multiple top-level forms ----

  test('multiple_top_level_forms', () {
    final p = parseTwig('(define x 1) (define y 2) (+ x y)');
    expect(p.forms.length, 3);
    expect(p.forms[0], isA<Define>());
    expect(p.forms[1], isA<Define>());
    expect(p.forms[2], isA<ExprForm>());
  });

  // ---- LANG48 / TW05-A: (module …) ----

  test('module_form_no_clauses', () {
    final p = parseTwig('(module mylib)');
    expect(p.forms, isEmpty, reason: 'module form should not appear as a Form');
    final mi = p.moduleInfo;
    expect(mi, isNotNull, reason: 'moduleInfo should be set');
    expect(mi!.name, 'mylib');
    expect(mi.typedMode, isNull);
    expect(mi.exports, isEmpty);
    expect(mi.imports, isEmpty);
  });

  test('module_form_with_typed_strict', () {
    final p = parseTwig('(module compiler/lexer (typed strict))');
    final mi = p.moduleInfo!;
    expect(mi.name, 'compiler/lexer');
    expect(mi.typedMode, TypedMode.strict);
  });

  test('module_form_with_typed_lenient', () {
    final p = parseTwig('(module foo (typed lenient))');
    expect(p.moduleInfo!.typedMode, TypedMode.lenient);
  });

  test('module_form_with_typed_off', () {
    final p = parseTwig('(module foo (typed off))');
    expect(p.moduleInfo!.typedMode, TypedMode.off);
  });

  test('module_form_with_export_import', () {
    final p = parseTwig(
        '(module stdlib/io (export read write) (import stdlib/base))');
    final mi = p.moduleInfo!;
    expect(mi.name, 'stdlib/io');
    expect(mi.exports, ['read', 'write']);
    expect(mi.imports, ['stdlib/base']);
  });

  test('module_form_full_clauses', () {
    const src = '''
          (module compiler/lexer
            (typed strict)
            (export lex)
            (import compiler/token compiler/span))
          (define x 1)
        ''';
    final p = parseTwig(src);
    expect(p.forms.length, 1);
    final mi = p.moduleInfo!;
    expect(mi.name, 'compiler/lexer');
    expect(mi.typedMode, TypedMode.strict);
    expect(mi.exports, ['lex']);
    expect(mi.imports, ['compiler/token', 'compiler/span']);
  });

  test('program_without_module_has_no_module_info', () {
    final p = parseTwig('(define x 42)');
    expect(p.moduleInfo, isNull);
  });

  // ---- (type …) alias ----

  test('type_alias_bare_name', () {
    final p = parseTwig('(type Nat int)');
    expect(p.forms.length, 1);
    final form = p.forms[0];
    expect(form, isA<TypeAlias>());
    final ta = form as TypeAlias;
    expect(ta.name, 'Nat');
    expect(ta.expr, const TypeName('int'));
  });

  test('type_alias_range', () {
    final p = parseTwig('(type Byte (Int 0 256))');
    final form = p.forms[0];
    expect(form, isA<TypeAlias>());
    final ta = form as TypeAlias;
    expect(ta.name, 'Byte');
    // (Int 0 256) → List([Name("Int"), Int(0), Int(256)])
    expect(
        ta.expr, const TypeList([TypeName('Int'), TypeInt(0), TypeInt(256)]));
  });

  test('type_alias_dependent_fn_type', () {
    // (type Index (fn (len) (Int 0 len)))
    final p = parseTwig('(type Index (fn (len) (Int 0 len)))');
    final form = p.forms[0];
    expect(form, isA<TypeAlias>());
    final ta = form as TypeAlias;
    expect(ta.name, 'Index');
    // The outer List has 3 children: fn, (len), (Int 0 len).
    expect(ta.expr, isA<TypeList>());
    final parts = (ta.expr as TypeList).items;
    expect(parts.length, 3);
    expect(parts[0], const TypeName('fn'));
  });

  // ---- (record …) ----

  test('record_def_simple', () {
    final p = parseTwig('(record Span (start : Nat) (end : Nat))');
    expect(p.forms.length, 1);
    final form = p.forms[0];
    expect(form, isA<RecordDef>());
    final r = form as RecordDef;
    expect(r.name, 'Span');
    expect(r.fields.length, 2);
    expect(r.fields[0].name, 'start');
    expect(r.fields[1].name, 'end');
  });

  test('record_def_with_opaque_type', () {
    final p = parseTwig('(record Token (kind : TokenKind) (span : Span))');
    final form = p.forms[0];
    expect(form, isA<RecordDef>());
    final r = form as RecordDef;
    expect(r.fields[0].name, 'kind');
    // TokenKind is not a LANG23 type → Opaque(Name("TokenKind")).
    final ann = r.fields[0].typeAnnotation;
    expect(ann, isA<OpaqueType>());
    expect((ann as OpaqueType).expr, const TypeName('TokenKind'));
  });

  test('record_def_zero_fields', () {
    // A record with no fields is grammatically valid.
    final p = parseTwig('(record Unit)');
    final form = p.forms[0];
    expect(form, isA<RecordDef>());
    final r = form as RecordDef;
    expect(r.name, 'Unit');
    expect(r.fields, isEmpty);
  });

  // ---- (union …) ----

  test('union_def_two_variants', () {
    final p =
        parseTwig('(union Expr (IntLit (value : int)) (NameRef (name : any)))');
    expect(p.forms.length, 1);
    final form = p.forms[0];
    expect(form, isA<UnionDef>());
    final u = form as UnionDef;
    expect(u.name, 'Expr');
    expect(u.variants.length, 2);
    expect(u.variants[0].name, 'IntLit');
    expect(u.variants[0].fields.length, 1);
    expect(u.variants[0].fields[0].name, 'value');
    expect(u.variants[1].name, 'NameRef');
  });

  test('union_def_unit_variant', () {
    // Variants without fields are valid.
    final p = parseTwig('(union Bool (True) (False))');
    final form = p.forms[0];
    expect(form, isA<UnionDef>());
    final u = form as UnionDef;
    expect(u.variants.length, 2);
    expect(u.variants[0].fields, isEmpty);
    expect(u.variants[1].fields, isEmpty);
  });

  // ---- (match …) ----

  test('match_variant_arm', () {
    final e = firstExpr('(match x ((IntLit v s) v))');
    expect(e, isA<Match>());
    final m = e as Match;
    expect(m.scrutinee, isA<VarRef>());
    expect(m.arms.length, 1);
    final pat = m.arms[0].pat;
    expect(pat, isA<VariantPat>());
    expect((pat as VariantPat).name, 'IntLit');
    expect(pat.bindings, ['v', 's']);
    expect(m.arms[0].body.length, 1);
  });

  test('match_wildcard_arm', () {
    final e = firstExpr('(match x (_ 42))');
    expect(e, isA<Match>());
    final m = e as Match;
    expect(m.arms.length, 1);
    expect(m.arms[0].pat, isA<WildcardPat>());
  });

  test('match_binding_arm', () {
    final e = firstExpr('(match x (y y))');
    expect(e, isA<Match>());
    final m = e as Match;
    expect(m.arms.length, 1);
    final pat = m.arms[0].pat;
    expect(pat, isA<BindingPat>());
    expect((pat as BindingPat).name, 'y');
  });

  test('match_multi_arm', () {
    final e =
        firstExpr('(match expr ((IntLit v s) v) ((NameRef n s) n) (_ nil))');
    expect(e, isA<Match>());
    final m = e as Match;
    expect(m.arms.length, 3);
    expect(m.arms[0].pat, isA<VariantPat>());
    expect(m.arms[1].pat, isA<VariantPat>());
    expect(m.arms[2].pat, isA<WildcardPat>());
  });

  test('match_multi_body_arm', () {
    // An arm body can contain multiple expressions; only the last is
    // the value.
    final e = firstExpr('(match x ((A v) (begin 1 2) v))');
    expect(e, isA<Match>());
    final m = e as Match;
    expect(m.arms[0].body.length, 2);
  });

  // ---- type_annotation round-trips ----

  test('type_annotation_bare_int_kind', () {
    // `int` as a LANG23 bare kind → UnrefinedInt.
    final p = parseTwig('(define x : int 42)');
    final form = p.forms[0];
    expect(form, isA<Define>());
    expect((form as Define).typeAnnotation, const UnrefinedInt());
  });

  test('type_annotation_range_int', () {
    final p = parseTwig('(define x : (Int 0 128) 42)');
    final form = p.forms[0];
    expect(form, isA<Define>());
    expect((form as Define).typeAnnotation,
        RangeInt(lo: BigInt.zero, hi: BigInt.from(128)));
  });

  test('type_annotation_opaque_parametric', () {
    // (Index source-len) is not LANG23 → Opaque.
    final p = parseTwig('(define x : (Index source-len) 0)');
    final form = p.forms[0];
    expect(form, isA<Define>());
    expect((form as Define).typeAnnotation, isA<OpaqueType>());
  });

  // ---- Position tracking ----

  test('integer_position_recorded', () {
    final e = firstExpr('\n\n  42');
    expect(e, isA<IntLit>());
    final i = e as IntLit;
    expect(i.line, 3);
    expect(i.column, 3);
  });

  // ---- Errors ----

  test('unmatched_lparen_errors', () {
    expect(() => parseTwig('(+ 1 2'), throwsA(isA<TwigParseError>()));
  });

  test('lone_rparen_errors', () {
    expect(() => parseTwig(')'), throwsA(isA<TwigParseError>()));
  });

  test('lexer_error_propagates_as_parse_error', () {
    // A stray `@` must surface as a structured TwigParseError so
    // untrusted input cannot abort the process.
    final err = refused('@');
    expect(err.message, contains('lexer error'));
  });

  test('non_ascii_unicode_errors_not_panics', () {
    final err = refused('(+ 1 €)');
    expect(err.message, contains('lexer error'));
  });

  // ---- Realistic full program ----

  test('factorial_program_parses', () {
    const src =
        '(define (fact n) (if (= n 0) 1 (* n (fact (- n 1)))))\n(fact 5)';
    final p = parseTwig(src);
    expect(p.forms.length, 2);
    final form = p.forms[0];
    expect(form, isA<Define>());
    final d = form as Define;
    expect(d.name, 'fact');
    expect(d.expr, isA<Lambda>());
  });

  // ---- Stack-overflow guard ----

  test('extreme_nesting_returns_error_not_panic', () {
    // Deep ((((...)))) nesting — would otherwise overflow the
    // parser's internal recursion stack.
    final open = '(' * (maxParenDepth + 50);
    final close = ')' * (maxParenDepth + 50);
    final err = refused('$open+ 1$close');
    expect(err.message, contains('MAX_PAREN_DEPTH'),
        reason: 'expected paren-depth error, got: $err');
  });

  test('nesting_below_cap_works', () {
    // Stay comfortably under the cap to verify it isn't
    // over-aggressive.
    final open = '(' * 20;
    final close = ')' * 20;
    final p = parseTwig('$open+ 1$close');
    expect(p.forms.length, 1);
  });

  // ---- maxRuleDepth guard (mirrors depth_guard_tests) ----
  //
  // These call createTwigParserFromTokens directly (NOT parseTwig /
  // parseToAst): those run checkParenDepth first, which would reject
  // the same deep input for an unrelated reason before maxRuleDepth
  // ever fires. The reference's thread-based overflow tests have no
  // Dart counterpart (single-threaded; the engine's guard is
  // entry-checked so recursion never exceeds 120 frames); the
  // in-process 5000-deep test below proves the guard trips.

  group('depth_guard', () {
    bool parsesBypassingPrescan(String src) {
      final tokens = twig_lexer.tokenizeTwig(src);
      try {
        createTwigParserFromTokens(tokens).parse();
        return true;
      } on GrammarParseError {
        return false;
      }
    }

    String nestedApply(int n) => '${'(' * n}1${')' * n}';

    String nestedAnn(int n) => '(type T ${'(' * n}${')' * n})';

    test('rule_depth_cap_is_120', () {
      // Not a mirror (the reference keeps the constant private);
      // pins the value the boundaries below were measured at.
      expect(maxRuleDepth, 120);
    });

    test('apply_shape_deeply_nested_input_returns_error_not_overflow', () {
      expect(parsesBypassingPrescan(nestedApply(5000)), isFalse,
          reason: 'deeply-nested input must fail with an error, '
              'not parse or crash');
    }, timeout: const Timeout(Duration(minutes: 5)));

    test('apply_shape_nesting_up_to_cap_still_parses', () {
      // Boundary measured on this engine by binary search (matches
      // the reference's 38/39 exactly).
      expect(parsesBypassingPrescan(nestedApply(38)), isTrue,
          reason: '38 levels must stay under the cap');
      expect(parsesBypassingPrescan(nestedApply(39)), isFalse,
          reason: 'one level past the cap must fail');
    }, timeout: const Timeout(Duration(minutes: 5)));

    test('type_annotation_shape_deeply_nested_input_returns_error_not_overflow',
        () {
      expect(parsesBypassingPrescan(nestedAnn(5000)), isFalse,
          reason: 'deeply-nested input must fail with an error, '
              'not parse or crash');
    }, timeout: const Timeout(Duration(minutes: 5)));

    test('type_annotation_shape_nesting_up_to_cap_still_parses', () {
      // Boundary measured on this engine by binary search (matches
      // the reference's 117/118 exactly).
      expect(parsesBypassingPrescan(nestedAnn(117)), isTrue,
          reason: '117 levels must stay under the cap');
      expect(parsesBypassingPrescan(nestedAnn(118)), isFalse,
          reason: 'one level past the cap must fail');
    }, timeout: const Timeout(Duration(minutes: 5)));
  });
}
