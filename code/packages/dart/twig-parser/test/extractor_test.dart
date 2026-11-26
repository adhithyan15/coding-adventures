/// White-box tests for the extractor and parser pre-passes: every
/// error arm and tolerance arm over hand-built trees, plus
/// grammar-reachable extras (annotated defines, `let*`, strings,
/// i64 edges) that the reference suite does not pin.
library;

import 'package:coding_adventures_lexer/lexer.dart';
import 'package:coding_adventures_parser/parser.dart' hide Program;
import 'package:coding_adventures_twig_parser/src/extractor.dart';
import 'package:coding_adventures_twig_parser/src/parser.dart'
    show checkParenDepth, tokenizeTwigChecked;
import 'package:coding_adventures_twig_parser/twig_parser.dart';
import 'package:test/test.dart';

Token tok(String type, String value, [int line = 1, int column = 1]) =>
    Token(type: type, value: value, line: line, column: column);

ASTNode node(String rule, List<Object> children, {int? line, int? column}) =>
    ASTNode(
        ruleName: rule,
        children: children,
        startLine: line,
        startColumn: column);

/// An `expr` node wrapping an integer atom.
ASTNode intExpr(int v) => node('expr', [
      node('atom', [tok('INTEGER', '$v')])
    ]);

TwigParseError fails(Object? Function() fn) {
  try {
    fn();
  } on TwigParseError catch (e) {
    return e;
  }
  fail('must throw TwigParseError');
}

void main() {
  group('extract_program', () {
    test('non_program_root', () {
      final e = fails(() => extractProgram(node('expr', [])));
      expect(e.message, contains("expected 'program' root"));
    });

    test('unexpected_child', () {
      final e =
          fails(() => extractProgram(node('program', [node('bogus', [])])));
      expect(e.message, contains('unexpected program child'));
    });

    test('last_module_wins', () {
      final p = extractProgram(node('program', [
        node('module_form', [tok('NAME', 'first')]),
        node('module_form', [tok('NAME', 'second')]),
      ]));
      expect(p.moduleInfo!.name, 'second');
      expect(p.forms, isEmpty);
    });

    test('empty_program_ok', () {
      final p = extractProgram(node('program', []));
      expect(p.forms, isEmpty);
      expect(p.moduleInfo, isNull);
    });

    test('bare_tokens_ignored', () {
      // Stray punctuation tokens among the children are dropped.
      final p = extractProgram(node('program', [
        tok('LPAREN', '('),
        node('form', [intExpr(1)]),
        tok('RPAREN', ')'),
      ]));
      expect(p.forms.length, 1);
    });
  });

  group('extract_module_form', () {
    test('missing_name', () {
      final e = fails(() => extractModuleForm(node('module_form', [])));
      expect(e.message, contains('missing module name'));
    });

    test('bad_typed_mode_reports_token_position', () {
      final tree = node('module_form', [
        tok('NAME', 'm', 1, 9),
        node('module_clause', [
          node('typed_clause', [tok('NAME', 'bogus', 3, 7)])
        ]),
      ]);
      final e = fails(() => extractModuleForm(tree));
      expect(e.message, contains('expects strict, lenient, or off'));
      expect((e.line, e.column), (3, 7));
    });

    test('unknown_clause_ignored', () {
      final mi = extractModuleForm(node('module_form', [
        tok('NAME', 'm'),
        node('module_clause', [node('future_clause', [])]),
      ]));
      expect(mi.name, 'm');
      expect(mi.typedMode, isNull);
    });

    test('typed_clause_without_name_keeps_null', () {
      final mi = extractModuleForm(node('module_form', [
        tok('NAME', 'm'),
        node('module_clause', [node('typed_clause', [])]),
      ]));
      expect(mi.typedMode, isNull);
    });

    test('non_clause_children_skipped', () {
      final mi = extractModuleForm(node('module_form', [
        tok('NAME', 'm'),
        node('stray_rule', []),
      ]));
      expect(mi.name, 'm');
    });

    test('multiple_typed_clauses_last_wins', () {
      final mi = extractModuleForm(node('module_form', [
        tok('NAME', 'm'),
        node('module_clause', [
          node('typed_clause', [tok('NAME', 'strict')])
        ]),
        node('module_clause', [
          node('typed_clause', [tok('NAME', 'off')])
        ]),
      ]));
      expect(mi.typedMode, TypedMode.off);
    });
  });

  group('extract_form', () {
    test('empty_form', () {
      final e = fails(() => extractForm(node('form', []), 0));
      expect(e.message, 'empty form node');
    });

    test('unexpected_child', () {
      final e = fails(() => extractForm(node('form', [node('bogus', [])]), 0));
      expect(e.message, contains('unexpected form child'));
    });

    test('depth_trip', () {
      final e = fails(
          () => extractForm(node('form', [node('expr', [])]), maxAstDepth + 1));
      expect(e.message, contains('MAX_AST_DEPTH'));
    });

    test('each_variant_dispatches', () {
      expect(
          extractForm(
              node('form', [
                node('define', [
                  node('name_or_signature', [tok('NAME', 'x')]),
                  intExpr(1),
                ])
              ]),
              0),
          isA<Define>());
      expect(
          extractForm(
              node('form', [
                node('type_alias', [
                  tok('NAME', 'T'),
                  node('type_annotation', [tok('NAME', 'int')]),
                ])
              ]),
              0),
          isA<TypeAlias>());
      expect(
          extractForm(
              node('form', [
                node('record_def', [tok('NAME', 'R')])
              ]),
              0),
          isA<RecordDef>());
      expect(
          extractForm(
              node('form', [
                node('union_def', [tok('NAME', 'U')])
              ]),
              0),
          isA<UnionDef>());
      expect(extractForm(node('form', [intExpr(1)]), 0), isA<ExprForm>());
    });
  });

  group('extract_type_expr', () {
    test('bare_name', () {
      expect(extractTypeExpr(node('type_annotation', [tok('NAME', 'Nat')]), 0),
          const TypeName('Nat'));
    });

    test('bare_int', () {
      expect(
          extractTypeExpr(node('type_annotation', [tok('INTEGER', '-7')]), 0),
          const TypeInt(-7));
    });

    test('int_overflow', () {
      final e = fails(() => extractTypeExpr(
          node('type_annotation', [tok('INTEGER', '99999999999999999999')]),
          0));
      expect(e.message, contains('does not fit in i64'));
    });

    test('plus_sign_accepted_like_rust', () {
      expect(
          extractTypeExpr(node('type_annotation', [tok('INTEGER', '+5')]), 0),
          const TypeInt(5));
    });

    test('hex_and_whitespace_rejected_like_rust', () {
      for (final bad in ['0x10', ' 5', '5 ', '1_000', '', '--5']) {
        final e = fails(() =>
            extractTypeExpr(node('type_annotation', [tok('INTEGER', bad)]), 0));
        expect(e.message, contains('does not fit in i64'),
            reason: 'input $bad');
      }
    });

    test('no_token_error', () {
      final e = fails(() => extractTypeExpr(node('type_annotation', []), 0));
      expect(e.message, contains('expected NAME or INTEGER'));
    });

    test('paren_list', () {
      final te = extractTypeExpr(
          node('type_annotation', [
            tok('LPAREN', '('),
            node('type_annotation', [tok('NAME', 'Int')]),
            node('type_annotation', [tok('INTEGER', '0')]),
            node('type_annotation', [tok('INTEGER', '9')]),
            tok('RPAREN', ')'),
          ]),
          0);
      expect(te, const TypeList([TypeName('Int'), TypeInt(0), TypeInt(9)]));
    });

    test('empty_parens_is_empty_list', () {
      final te = extractTypeExpr(
          node('type_annotation', [
            tok('LPAREN', '('),
            tok('RPAREN', ')'),
          ]),
          0);
      expect(te, const TypeList([]));
    });

    test('inline_bare_tokens_tolerated', () {
      // The grammar may inline a terminal: bare NAME/INTEGER tokens
      // inside parens are lifted; other tokens skipped.
      final te = extractTypeExpr(
          node('type_annotation', [
            tok('LPAREN', '('),
            tok('NAME', 'Int'),
            tok('INTEGER', '3'),
            tok('COLON', ':'),
            tok('RPAREN', ')'),
          ]),
          0);
      expect(te, const TypeList([TypeName('Int'), TypeInt(3)]));
    });

    test('inline_int_overflow', () {
      final e = fails(() => extractTypeExpr(
          node('type_annotation', [
            tok('LPAREN', '('),
            tok('INTEGER', '99999999999999999999'),
            tok('RPAREN', ')'),
          ]),
          0));
      expect(e.message, contains('does not fit in i64'));
    });

    test('unknown_subnodes_skipped', () {
      final te = extractTypeExpr(
          node('type_annotation', [
            tok('LPAREN', '('),
            node('future_rule', [tok('NAME', 'x')]),
            node('type_annotation', [tok('NAME', 'int')]),
            tok('RPAREN', ')'),
          ]),
          0);
      expect(te, const TypeList([TypeName('int')]));
    });

    test('depth_trip', () {
      final e = fails(() => extractTypeExpr(
          node('type_annotation', [tok('NAME', 'x')]), maxAstDepth + 1));
      expect(e.message, contains('MAX_AST_DEPTH'));
    });
  });

  group('extract_type_annotation', () {
    test('error_wrap_prefix', () {
      final e = fails(() => extractTypeAnnotation(
          node('type_annotation', [tok('INTEGER', '99999999999999999999')])));
      expect(e.message, startsWith('type annotation error: '));
      expect(e.message, contains('does not fit in i64'));
    });

    test('member_non_int_values_fall_to_opaque', () {
      final ann = extractTypeAnnotation(node('type_annotation', [
        tok('LPAREN', '('),
        node('type_annotation', [tok('NAME', 'Member')]),
        node('type_annotation', [tok('NAME', 'int')]),
        node('type_annotation', [
          tok('LPAREN', '('),
          node('type_annotation', [tok('INTEGER', '1')]),
          node('type_annotation', [tok('NAME', 'x')]),
          tok('RPAREN', ')'),
        ]),
        tok('RPAREN', ')'),
      ]));
      expect(ann, isA<OpaqueType>());
    });

    test('member_capital_int_base_falls_to_opaque', () {
      // Membership requires lowercase "int" exactly.
      final ann = extractTypeAnnotation(node('type_annotation', [
        tok('LPAREN', '('),
        node('type_annotation', [tok('NAME', 'Member')]),
        node('type_annotation', [tok('NAME', 'Int')]),
        node('type_annotation', [
          tok('LPAREN', '('),
          node('type_annotation', [tok('INTEGER', '1')]),
          tok('RPAREN', ')'),
        ]),
        tok('RPAREN', ')'),
      ]));
      expect(ann, isA<OpaqueType>());
    });

    test('bare_int_is_opaque', () {
      final ann =
          extractTypeAnnotation(node('type_annotation', [tok('INTEGER', '5')]));
      expect(ann, isA<OpaqueType>());
      expect((ann as OpaqueType).expr, const TypeInt(5));
    });

    test('too_many_member_values_refused', () {
      final values = [
        for (var i = 0; i < maxMembershipIntValues + 1; i++)
          node('type_annotation', [tok('INTEGER', '$i')])
      ];
      final e = fails(() => extractTypeAnnotation(node('type_annotation', [
            tok('LPAREN', '('),
            node('type_annotation', [tok('NAME', 'Member')]),
            node('type_annotation', [tok('NAME', 'int')]),
            node('type_annotation', [
              tok('LPAREN', '('),
              ...values,
              tok('RPAREN', ')'),
            ]),
            tok('RPAREN', ')'),
          ])));
      expect(e.message, contains('maximum is'));
    });

    test('member_at_limit_ok', () {
      final values = [
        for (var i = 0; i < maxMembershipIntValues; i++)
          node('type_annotation', [tok('INTEGER', '$i')])
      ];
      final ann = extractTypeAnnotation(node('type_annotation', [
        tok('LPAREN', '('),
        node('type_annotation', [tok('NAME', 'Member')]),
        node('type_annotation', [tok('NAME', 'int')]),
        node('type_annotation', [
          tok('LPAREN', '('),
          ...values,
          tok('RPAREN', ')'),
        ]),
        tok('RPAREN', ')'),
      ]));
      expect(ann, isA<MembershipInt>());
      expect((ann as MembershipInt).values.length, maxMembershipIntValues);
    });

    test('range_with_name_bound_is_opaque', () {
      // (Int 0 _) — the wildcard bound is a TW05-A form for the
      // checker, not a range.
      final ann = extractTypeAnnotation(node('type_annotation', [
        tok('LPAREN', '('),
        node('type_annotation', [tok('NAME', 'Int')]),
        node('type_annotation', [tok('INTEGER', '0')]),
        node('type_annotation', [tok('NAME', '_')]),
        tok('RPAREN', ')'),
      ]));
      expect(ann, isA<OpaqueType>());
    });
  });

  group('extract_declarations', () {
    test('type_alias_missing_name', () {
      final e = fails(() => extractTypeAlias(
          node('type_alias', [
            node('type_annotation', [tok('NAME', 'int')])
          ]),
          0));
      expect(e.message, contains('missing alias name'));
    });

    test('type_alias_missing_expr', () {
      final e = fails(
          () => extractTypeAlias(node('type_alias', [tok('NAME', 'T')]), 0));
      expect(e.message, contains('missing type expression'));
    });

    test('record_def_missing_name', () {
      final e = fails(() => extractRecordDef(node('record_def', []), 0));
      expect(e.message, contains('missing type name'));
    });

    test('record_field_missing_name', () {
      final e = fails(() => extractRecordField(node('record_field', [
            node('type_annotation', [tok('NAME', 'int')])
          ])));
      expect(e.message, contains('missing field name'));
    });

    test('record_field_missing_annotation', () {
      final e = fails(
          () => extractRecordField(node('record_field', [tok('NAME', 'x')])));
      expect(e.message, contains('missing type annotation'));
      expect(e.message, contains('"x"'));
    });

    test('union_def_missing_name', () {
      final e = fails(() => extractUnionDef(node('union_def', []), 0));
      expect(e.message, contains('missing type name'));
    });

    test('union_variant_missing_name', () {
      final e = fails(() => extractUnionVariant(node('union_variant', [])));
      expect(e.message, contains('missing variant name'));
    });

    test('union_variant_collects_fields', () {
      final v = extractUnionVariant(node('union_variant', [
        tok('NAME', 'Circle'),
        node('record_field', [
          tok('NAME', 'r'),
          node('type_annotation', [tok('NAME', 'int')]),
        ]),
        node('stray', []),
      ]));
      expect(v.name, 'Circle');
      expect(v.fields.length, 1);
      expect(v.fields[0].name, 'r');
    });
  });

  group('extract_define', () {
    test('missing_signature', () {
      final e = fails(() => extractDefine(node('define', []), 0));
      expect(e.message, contains('missing signature'));
    });

    test('wrong_sig_node', () {
      final e =
          fails(() => extractDefine(node('define', [node('expr', [])]), 0));
      expect(e.message, contains("expected 'name_or_signature'"));
    });

    test('empty_body', () {
      final e = fails(() => extractDefine(
          node('define', [
            node('name_or_signature', [tok('NAME', 'x')])
          ]),
          0));
      expect(e.message, contains('must have a body expression'));
    });

    test('value_define_missing_name', () {
      final e = fails(() => extractDefine(
          node('define', [
            node('name_or_signature', []),
            intExpr(1),
          ]),
          0));
      expect(e.message, contains('missing a name'));
    });

    test('value_define_with_annotation', () {
      final d = extractDefine(
          node(
              'define',
              [
                node('name_or_signature', [
                  tok('NAME', 'x'),
                  tok('COLON', ':'),
                  node('type_annotation', [tok('NAME', 'bool')]),
                ]),
                intExpr(1),
              ],
              line: 4,
              column: 5),
          0);
      expect(d.name, 'x');
      expect(d.typeAnnotation, const UnrefinedBool());
      expect(d.expr, isA<IntLit>());
      expect((d.line, d.column), (4, 5));
    });

    test('arrow_without_annotation', () {
      final e = fails(() => extractDefine(
          node('define', [
            node('name_or_signature', [
              tok('LPAREN', '('),
              tok('NAME', 'f'),
              tok('ARROW', '->', 2, 8),
            ]),
            intExpr(1),
          ]),
          0));
      expect(e.message, contains('must be followed by a type annotation'));
      expect((e.line, e.column), (2, 8));
    });

    test('arrow_followed_by_non_annotation', () {
      final e = fails(() => extractDefine(
          node('define', [
            node('name_or_signature', [
              tok('LPAREN', '('),
              tok('NAME', 'f'),
              tok('ARROW', '->'),
              node('stray', []),
            ]),
            intExpr(1),
          ]),
          0));
      expect(e.message, contains('must be followed by a type annotation'));
    });

    test('missing_function_name', () {
      final e = fails(() => extractDefine(
          node('define', [
            node('name_or_signature', [
              tok('LPAREN', '('),
              tok('RPAREN', ')'),
            ]),
            intExpr(1),
          ]),
          0));
      expect(e.message, contains('missing function name in signature'));
    });

    test('fn_signature_skips_leaked_define_keyword', () {
      // A stray KEYWORD("define") among the signature children is
      // skipped like any other punctuation.
      final d = extractDefine(
          node('define', [
            node('name_or_signature', [
              tok('LPAREN', '('),
              tok('KEYWORD', 'define'),
              tok('NAME', 'f'),
              tok('RPAREN', ')'),
            ]),
            intExpr(1),
          ]),
          0);
      expect(d.name, 'f');
      expect(d.expr, isA<Lambda>());
    });

    test('fn_signature_skips_standalone_annotation', () {
      // A type_annotation without a preceding ARROW is skipped.
      final d = extractDefine(
          node('define', [
            node('name_or_signature', [
              tok('LPAREN', '('),
              tok('NAME', 'f'),
              node('type_annotation', [tok('NAME', 'int')]),
              tok('RPAREN', ')'),
            ]),
            intExpr(1),
          ]),
          0);
      final lam = d.expr as Lambda;
      expect(lam.returnAnnotation, isNull);
      expect(lam.params, isEmpty);
    });

    test('lambda_position_is_fn_name_token', () {
      final d = extractDefine(
          node(
              'define',
              [
                node('name_or_signature', [
                  tok('LPAREN', '(', 1, 1),
                  tok('NAME', 'f', 7, 9),
                  tok('NAME', 'x', 7, 11),
                  tok('RPAREN', ')'),
                ]),
                intExpr(1),
              ],
              line: 1,
              column: 1),
          0);
      expect((d.line, d.column), (1, 1));
      final lam = d.expr as Lambda;
      expect((lam.line, lam.column), (7, 9));
      expect(lam.params, ['x']);
      expect(lam.paramAnnotations, [isNull]);
    });

    test('bare_name_param_is_unannotated', () {
      final sig = extractFnSignature(node('name_or_signature', [
        tok('LPAREN', '('),
        tok('NAME', 'f'),
        tok('NAME', 'a'),
        tok('NAME', 'b'),
        tok('RPAREN', ')'),
      ]));
      expect(sig.fnName, 'f');
      expect(sig.params, ['a', 'b']);
      expect(sig.paramAnnotations, [isNull, isNull]);
      expect(sig.returnAnnotation, isNull);
    });

    test('return_annotation_extracted', () {
      final sig = extractFnSignature(node('name_or_signature', [
        tok('LPAREN', '('),
        tok('NAME', 'f'),
        tok('ARROW', '->'),
        node('type_annotation', [tok('NAME', 'int')]),
        tok('RPAREN', ')'),
      ]));
      expect(sig.returnAnnotation, const UnrefinedInt());
    });

    test('non_token_non_node_children_skipped', () {
      // Children are List<Object>: a hand-built tree can hold values
      // that are neither Token nor ASTNode; they are skipped.
      final sig = extractFnSignature(node('name_or_signature', [
        tok('LPAREN', '('),
        tok('NAME', 'f'),
        'stray string child',
        42,
        tok('RPAREN', ')'),
      ]));
      expect(sig.fnName, 'f');
      expect(sig.params, isEmpty);
    });
  });

  group('extract_typed_param', () {
    test('missing_name', () {
      final e = fails(() => extractTypedParam(node('typed_param', [])));
      expect(e.message, contains('missing parameter name'));
    });

    test('bare_name', () {
      final (name, ann) =
          extractTypedParam(node('typed_param', [tok('NAME', 'x')]));
      expect(name, 'x');
      expect(ann, isNull);
    });

    test('annotated', () {
      final (name, ann) = extractTypedParam(node('typed_param', [
        tok('LPAREN', '('),
        tok('NAME', 'x'),
        tok('COLON', ':'),
        node('type_annotation', [tok('NAME', 'int')]),
        tok('RPAREN', ')'),
      ]));
      expect(name, 'x');
      expect(ann, const UnrefinedInt());
    });
  });

  group('extract_match', () {
    test('missing_scrutinee', () {
      final e = fails(() => extractMatch(
          node('match_form', [
            node('match_arm', [
              node('match_pat', [tok('NAME', '_')]),
              intExpr(1),
            ])
          ]),
          0));
      expect(e.message, contains('missing scrutinee'));
    });

    test('no_arms', () {
      final e = fails(() => extractMatch(node('match_form', [intExpr(1)]), 0));
      expect(e.message, contains('at least one arm'));
    });

    test('arm_missing_pattern', () {
      final e =
          fails(() => extractMatchArm(node('match_arm', [intExpr(1)]), 0));
      expect(e.message, contains('missing pattern'));
    });

    test('arm_missing_body', () {
      final e = fails(() => extractMatchArm(
          node('match_arm', [
            node('match_pat', [tok('NAME', '_')])
          ]),
          0));
      expect(e.message, contains('missing body expression'));
    });

    test('pat_missing_name', () {
      final e = fails(() => extractMatchPat(node('match_pat', [])));
      expect(e.message, contains('expected NAME'));
    });

    test('variant_pat_missing_name', () {
      final e = fails(() => extractMatchPat(node('match_pat', [
            tok('LPAREN', '('),
            tok('RPAREN', ')'),
          ])));
      expect(e.message, contains('missing constructor name'));
    });
  });

  group('extract_expr_atom', () {
    test('wrong_rule', () {
      final e = fails(() => extractExpr(node('atom', []), 0));
      expect(e.message, contains("expected 'expr'"));
    });

    test('empty_expr', () {
      final e = fails(() => extractExpr(node('expr', []), 0));
      expect(e.message, 'empty expr node');
    });

    test('unexpected_child', () {
      final e = fails(() => extractExpr(node('expr', [node('bogus', [])]), 0));
      expect(e.message, contains('unexpected expr child'));
    });

    test('empty_atom', () {
      final e = fails(() => extractAtom(node('atom', [])));
      expect(e.message, 'empty atom');
    });

    test('atom_skips_nested_nodes', () {
      // The first TOKEN child wins, even past a nested node.
      final e = extractAtom(node('atom', [
        node('stray', []),
        tok('BOOL_TRUE', '#t', 2, 2),
      ]));
      expect(e, isA<BoolLit>());
    });

    test('int_overflow', () {
      final e = fails(() => extractAtom(
          node('atom', [tok('INTEGER', '99999999999999999999', 5, 6)])));
      expect(e.message, contains('does not fit in i64'));
      expect((e.line, e.column), (5, 6));
    });

    test('keyword_non_nil', () {
      final e =
          fails(() => extractAtom(node('atom', [tok('KEYWORD', 'define')])));
      expect(e.message, contains('unexpected atom token'));
      expect(e.message, contains('type="KEYWORD"'));
    });

    test('unknown_token_type', () {
      final e = fails(() => extractAtom(node('atom', [tok('LPAREN', '(')])));
      expect(e.message, contains('unexpected atom token'));
      expect(e.message, contains('type="LPAREN"'));
    });

    test('positions_come_from_token', () {
      final e = extractAtom(
          node('atom', [tok('NAME', 'x', 9, 3)], line: 1, column: 1));
      final v = e as VarRef;
      expect((v.line, v.column), (9, 3));
    });

    test('quoted_missing_name', () {
      final e = fails(() => extractQuoted(node('quoted', [])));
      expect(e.message, contains("expected NAME after '"));
    });

    test('quoted_uses_node_position', () {
      // Unlike atoms, quote forms carry the NODE position, not the
      // NAME token's.
      final e = extractQuoted(node(
          'quoted', [tok('QUOTE', "'", 1, 1), tok('NAME', 's', 1, 2)],
          line: 4, column: 8));
      final s = e as SymLit;
      expect((s.line, s.column), (4, 8));
    });

    test('quote_form_missing_name', () {
      final e = fails(() => extractQuoteForm(node('quote_form', [])));
      expect(e.message, contains('needs a name'));
    });

    test('quote_form_uses_node_position', () {
      final s = extractQuoteForm(
          node('quote_form', [tok('NAME', 's', 1, 2)], line: 6, column: 6));
      expect((s.line, s.column), (6, 6));
    });
  });

  group('extract_compound_forms', () {
    test('empty_compound', () {
      final e = fails(() => extractCompound(node('compound', []), 0));
      expect(e.message, 'empty compound node');
    });

    test('unexpected_child', () {
      final e = fails(
          () => extractCompound(node('compound', [node('bogus', [])]), 0));
      expect(e.message, contains('unexpected compound child'));
    });

    test('if_wrong_count', () {
      for (final n in [0, 1, 2, 4]) {
        final e = fails(() => extractIf(
            node('if_form', [for (var i = 0; i < n; i++) intExpr(i)]), 0));
        expect(e.message, contains('exactly 3 expressions'),
            reason: '$n exprs');
      }
    });

    test('let_no_body', () {
      final e = fails(() => extractLet(
          node('let_form', [
            node('binding', [tok('NAME', 'x'), intExpr(1)])
          ]),
          0));
      expect(e.message, contains('at least one body expression'));
    });

    test('let_star_no_body', () {
      final e = fails(() => extractLetStar(node('let_star_form', []), 0));
      expect(e.message, contains('(let* (...) ...)'));
    });

    test('let_ignores_stray_children', () {
      final l =
          extractLet(node('let_form', [node('stray', []), intExpr(1)]), 0);
      expect(l.body.length, 1);
      expect(l.bindings, isEmpty);
    });

    test('binding_missing_name', () {
      final e = fails(() => extractBinding(node('binding', [intExpr(1)]), 1));
      expect(e.message, contains('expected (name expr)'));
    });

    test('binding_missing_expr', () {
      final e =
          fails(() => extractBinding(node('binding', [tok('NAME', 'x')]), 1));
      expect(e.message, contains('missing expression'));
    });

    test('begin_empty', () {
      final e = fails(() => extractBegin(node('begin_form', []), 0));
      expect(e.message, contains('at least one expression'));
    });

    test('lambda_no_body', () {
      final e = fails(
          () => extractLambda(node('lambda_form', [tok('NAME', 'x')]), 0));
      expect(e.message, contains('at least one body expression'));
    });

    test('lambda_ignores_names_after_first_expr', () {
      final l = extractLambda(
          node('lambda_form', [
            tok('NAME', 'a'),
            intExpr(1),
            tok('NAME', 'not_a_param'),
          ]),
          0);
      expect(l.params, ['a']);
      expect(l.paramAnnotations, [isNull]);
      expect(l.returnAnnotation, isNull);
      expect(l.body.length, 1);
    });

    test('apply_empty', () {
      final e = fails(() => extractApply(node('apply', []), 0));
      expect(e.message, contains("empty application '()'"));
    });

    test('deep_tree_trips_ast_depth', () {
      // A hand-built apply nest past MAX_AST_DEPTH: the extractor's
      // own guard (independent of the parser's) must fire.
      ASTNode nest(int n) {
        ASTNode inner = intExpr(1);
        for (var i = 0; i < n; i++) {
          inner = node('expr', [
            node('compound', [
              node('apply', [inner])
            ])
          ]);
        }
        return inner;
      }

      final tree = node('program', [
        node('form', [nest(maxAstDepth)])
      ]);
      final e = fails(() => extractProgram(tree));
      expect(e.message, contains('MAX_AST_DEPTH'));
    });
  });

  group('parser_prepasses', () {
    test('tokenize_maps_lexer_error', () {
      final e = fails(() => tokenizeTwigChecked('@'));
      expect(e.message, startsWith('lexer error: '));
      expect(e.line, 1);
      expect(e.column, 1);
    });

    test('check_paren_depth_trips_with_token_position', () {
      final tokens = [
        for (var i = 0; i < maxParenDepth + 1; i++)
          tok('LPAREN', '(', 3, i + 1),
      ];
      final e = fails(() => checkParenDepth(tokens));
      expect(e.message, contains('MAX_PAREN_DEPTH'));
      expect((e.line, e.column), (3, maxParenDepth + 1));
    });

    test('check_paren_depth_rparen_floors_at_zero', () {
      // Leading unbalanced RPARENs floor at zero instead of going
      // negative (they are a syntax error later, not now).
      checkParenDepth([
        tok('RPAREN', ')'),
        tok('RPAREN', ')'),
        for (var i = 0; i < maxParenDepth; i++) tok('LPAREN', '('),
      ]);
    });

    test('create_parser_skips_paren_scan', () {
      // 70-deep type-annotation nesting: over the 64 paren cap but
      // under the 120 rule cap. parseToAst refuses (paren scan);
      // createTwigParser parses (no paren scan).
      final src = '(type T ${'(' * 70}${')' * 70})';
      expect(() => parseToAst(src), throwsA(isA<TwigParseError>()));
      final tree = createTwigParser(src).parse();
      expect(tree.ruleName, 'program');
    });

    test('try_parse_twin', () {
      expect(tryParseTwig('(define x 1)'), isA<Program>());
      expect(tryParseTwig('(+ 1'), isNull);
      expect(tryParseTwig('@'), isNull);
    });

    test('twig_grammar_has_31_rules', () {
      expect(twigGrammar().rules.length, 31);
    });

    test('parse_to_ast_maps_engine_error_positions', () {
      // A grammar-level failure (missing RPAREN) maps to a positioned
      // TwigParseError, not a raw engine error.
      final e = fails(() => parseToAst('(define x 1'));
      expect(e.line, greaterThanOrEqualTo(1));
      expect(e.column, greaterThanOrEqualTo(1));
      expect(e.message, isNotEmpty);
    });
  });

  group('extras_via_parse', () {
    test('let_star_form', () {
      final p = parseTwig('(let* ((a 1) (b (+ a 1))) b)');
      final form = p.forms[0] as ExprForm;
      final e = form.expr;
      expect(e, isA<LetStar>());
      final l = e as LetStar;
      expect(l.bindings.length, 2);
      expect(l.bindings[0].$1, 'a');
      expect(l.body.length, 1);
    });

    test('define_with_typed_params_and_return', () {
      final p = parseTwig('(define (f (x : int) y -> bool) (g x y))');
      final d = p.forms[0] as Define;
      expect(d.name, 'f');
      expect(d.typeAnnotation, isNull);
      final lam = d.expr as Lambda;
      expect(lam.params, ['x', 'y']);
      expect(lam.paramAnnotations[0], const UnrefinedInt());
      expect(lam.paramAnnotations[1], isNull);
      expect(lam.returnAnnotation, const UnrefinedBool());
    });

    test('string_escapes_arrive_decoded', () {
      final p = parseTwig(r'"a\nb\tc\"d\\e"');
      final form = p.forms[0] as ExprForm;
      final s = form.expr as StrLit;
      expect(s.value, 'a\nb\tc"d\\e');
    });

    test('empty_string', () {
      final p = parseTwig('""');
      final form = p.forms[0] as ExprForm;
      expect((form.expr as StrLit).value, '');
    });

    test('i64_boundaries', () {
      Program one(String src) => parseTwig(src);
      IntLit lit(String src) =>
          ((one(src).forms[0] as ExprForm).expr as IntLit);
      expect(lit('9223372036854775807').value, 9223372036854775807);
      expect(lit('-9223372036854775808').value, -9223372036854775808);
      expect(() => one('9223372036854775808'), throwsA(isA<TwigParseError>()));
      expect(() => one('-9223372036854775809'), throwsA(isA<TwigParseError>()));
    });

    test('membership_annotation_round_trip', () {
      final p = parseTwig('(define x : (Member int (1 2 3)) 1)');
      final d = p.forms[0] as Define;
      final ann = d.typeAnnotation;
      expect(ann, isA<MembershipInt>());
      expect((ann as MembershipInt).values,
          [BigInt.one, BigInt.two, BigInt.from(3)]);
    });

    test('bad_typed_mode_via_parse', () {
      final e = fails(() => parseTwig('(module m (typed bogus))'));
      expect(e.message, contains('expects strict, lenient, or off'));
    });

    test('error_equality_and_string', () {
      const a = TwigParseError(message: 'm', line: 1, column: 2);
      const b = TwigParseError(message: 'm', line: 1, column: 2);
      expect(a, b);
      expect(a.hashCode, b.hashCode);
      expect('$a', 'TwigParseError at 1:2: m');
    });

    test('ast_equality_spot_check', () {
      // ==/hashCode/toString exist on every node; spot-check the
      // shapes most likely to be compared in tests.
      expect(const TypeName('a') == const TypeName('a'), isTrue);
      expect(const TypeName('a') == const TypeName('b'), isFalse);
      expect(const TypeName('a'), isNot(const TypeInt(1) as Object));
      expect(
          Program(
              forms: const [ExprForm(IntLit(value: 1, line: 1, column: 1))]),
          Program(
              forms: const [ExprForm(IntLit(value: 1, line: 1, column: 1))]));
      expect('${const WildcardPat()}', 'WildcardPat()');
      expect('${const BindingPat('x')}', 'BindingPat(x)');
    });
  });
}
