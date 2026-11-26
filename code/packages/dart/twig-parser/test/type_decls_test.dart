/// Mirror of the reference crate's `type_decls.rs` test module
/// (every `#[test]` carries the reference's exact name), plus
/// white-box unit tests for the kind converters over shapes that
/// never surface through `parseTwig`.
library;

import 'package:coding_adventures_twig_parser/src/type_decls.dart'
    show annotationToKind, exprToKind, twigModeToDecl, typeExprToKind;
import 'package:coding_adventures_twig_parser/twig_parser.dart';
import 'package:coding_adventures_type_declarations/type_declarations.dart';
import 'package:test/test.dart';

void main() {
  // ---- Basic: empty program ----

  test('empty_program_empty_decls', () {
    final p = parseTwig('');
    final d = emitTypeDeclarations(p);
    expect(d.language, 'twig');
    expect(d.namedTypes, isEmpty);
    expect(d.globals, isEmpty);
    expect(d.typedMode, isNull);
  });

  // ---- TypedMode from module declaration ----

  test('module_strict_sets_typed_mode', () {
    final p = parseTwig('(module mylib (typed strict))');
    final d = emitTypeDeclarations(p);
    expect(d.typedMode, TypedModeDecl.strict);
  });

  test('module_lenient_sets_typed_mode', () {
    final p = parseTwig('(module mylib (typed lenient))');
    final d = emitTypeDeclarations(p);
    expect(d.typedMode, TypedModeDecl.lenient);
  });

  test('module_off_sets_typed_mode', () {
    final p = parseTwig('(module mylib (typed off))');
    final d = emitTypeDeclarations(p);
    expect(d.typedMode, TypedModeDecl.off);
  });

  test('no_module_typed_mode_is_none', () {
    final p = parseTwig('(define x 1)');
    final d = emitTypeDeclarations(p);
    expect(d.typedMode, isNull);
  });

  // ---- type alias ----

  test('type_alias_int', () {
    final p = parseTwig('(type Nat int)');
    final d = emitTypeDeclarations(p);
    final decl = d.namedTypes['Nat'];
    expect(decl, isA<AliasDecl>());
    expect((decl as AliasDecl).target, const IntKind());
  });

  test('type_alias_bool', () {
    final p = parseTwig('(type Flag bool)');
    final d = emitTypeDeclarations(p);
    final decl = d.namedTypes['Flag'];
    expect(decl, isA<AliasDecl>());
    expect((decl as AliasDecl).target, const BoolKind());
  });

  test('type_alias_range_int_is_int', () {
    final p = parseTwig('(type Byte (Int 0 256))');
    final d = emitTypeDeclarations(p);
    final decl = d.namedTypes['Byte'];
    expect(decl, isA<AliasDecl>());
    expect((decl as AliasDecl).target, const IntKind());
  });

  test('type_alias_opaque_becomes_named', () {
    final p = parseTwig('(type MyToken Token)');
    final d = emitTypeDeclarations(p);
    final decl = d.namedTypes['MyToken'];
    expect(decl, isA<AliasDecl>());
    expect((decl as AliasDecl).target, const NamedKind('Token'));
  });

  // ---- record def ----

  test('record_def_emits_record_type', () {
    final p = parseTwig('(record Point (x : int) (y : int))');
    final d = emitTypeDeclarations(p);
    final decl = d.namedTypes['Point'];
    expect(decl, isA<RecordDecl>());
    final fields = (decl as RecordDecl).fields;
    expect(fields.length, 2);
    expect(fields[0].name, 'x');
    expect(fields[0].kind, const IntKind());
    expect(fields[1].name, 'y');
    expect(fields[1].kind, const IntKind());
  });

  test('record_def_zero_fields', () {
    final p = parseTwig('(record Unit)');
    final d = emitTypeDeclarations(p);
    final decl = d.namedTypes['Unit'];
    expect(decl, isA<RecordDecl>());
    expect((decl as RecordDecl).fields, isEmpty);
  });

  // ---- union def ----

  test('union_def_emits_union_type', () {
    final p =
        parseTwig('(union Expr (IntLit (value : int)) (NameRef (name : any)))');
    final d = emitTypeDeclarations(p);
    final decl = d.namedTypes['Expr'];
    expect(decl, isA<UnionDecl>());
    final variants = (decl as UnionDecl).variants;
    expect(variants.length, 2);
    expect(variants[0].name, 'IntLit');
    expect(variants[0].fields.length, 1);
    expect(variants[0].fields[0].kind, const IntKind());
    expect(variants[1].name, 'NameRef');
    expect(variants[1].fields[0].kind, const AnyKind());
  });

  test('union_variants_accessible_via_decls_helper', () {
    final p = parseTwig('(union Bool (True) (False))');
    final d = emitTypeDeclarations(p);
    expect(d.unionVariants('Bool'), ['True', 'False']);
  });

  // ---- define globals ----

  test('define_int_literal_kind_int', () {
    final p = parseTwig('(define x 42)');
    final d = emitTypeDeclarations(p);
    expect(d.globals['x'], const IntKind());
  });

  test('define_bool_literal_kind_bool', () {
    final p = parseTwig('(define flag #t)');
    final d = emitTypeDeclarations(p);
    expect(d.globals['flag'], const BoolKind());
  });

  test('define_lambda_kind_function', () {
    final p = parseTwig('(define (add x y) (+ x y))');
    final d = emitTypeDeclarations(p);
    expect(d.globals['add'], const FunctionKind(arity: 2));
  });

  test('define_with_int_annotation_overrides_expr', () {
    // Even though the expr would be Any (it's a var ref), the
    // annotation wins.
    final p = parseTwig('(define x : int some-var)');
    final d = emitTypeDeclarations(p);
    expect(d.globals['x'], const IntKind());
  });

  test('define_with_range_annotation_is_int', () {
    final p = parseTwig('(define n : (Int 0 128) 42)');
    final d = emitTypeDeclarations(p);
    expect(d.globals['n'], const IntKind());
  });

  test('define_apply_expr_kind_any', () {
    // (f 1 2) — return type unknown without full inference.
    final p = parseTwig('(define z (f 1 2))');
    final d = emitTypeDeclarations(p);
    expect(d.globals['z'], const AnyKind());
  });

  // ---- full program round-trip ----

  test('full_program_round_trip', () {
    const src = '''
          (module mylib (typed strict))
          (type Nat int)
          (record Point (x : int) (y : int))
          (union Shape (Circle (r : int)) (Rect (w : int) (h : int)))
          (define (distance p1 p2) 0)
          (define origin : Point nil)
        ''';
    final p = parseTwig(src);
    final d = emitTypeDeclarations(p);

    expect(d.typedMode, TypedModeDecl.strict);
    expect(d.namedTypes.containsKey('Nat'), isTrue);
    expect(d.namedTypes.containsKey('Point'), isTrue);
    expect(d.namedTypes.containsKey('Shape'), isTrue);
    expect(d.globals['distance'], const FunctionKind(arity: 2));
    // "origin" has annotation "Point" → Opaque(Name("Point")) →
    // Named("Point").
    expect(d.globals['origin'], const NamedKind('Point'));
  });

  // ---- White-box: twigModeToDecl ----

  group('twig_mode_to_decl', () {
    test('off_lenient_strict', () {
      expect(twigModeToDecl(TypedMode.off), TypedModeDecl.off);
      expect(twigModeToDecl(TypedMode.lenient), TypedModeDecl.lenient);
      expect(twigModeToDecl(TypedMode.strict), TypedModeDecl.strict);
    });
  });

  // ---- White-box: annotationToKind ----

  group('annotation_to_kind', () {
    test('base_kinds', () {
      expect(annotationToKind(const UnrefinedInt()), const IntKind());
      expect(annotationToKind(const UnrefinedBool()), const BoolKind());
      expect(annotationToKind(const AnyType()), const AnyKind());
    });

    test('range_and_membership_are_int', () {
      expect(annotationToKind(RangeInt(lo: BigInt.zero, hi: BigInt.from(10))),
          const IntKind());
      expect(annotationToKind(MembershipInt(values: [BigInt.one, BigInt.two])),
          const IntKind());
    });

    test('opaque_delegates_to_type_expr', () {
      expect(
          annotationToKind(const OpaqueType(TypeName('str'))), const StrKind());
      expect(annotationToKind(const OpaqueType(TypeName('Whatever'))),
          const NamedKind('Whatever'));
    });
  });

  // ---- White-box: typeExprToKind ----

  group('type_expr_to_kind', () {
    test('bare_name_aliases', () {
      expect(typeExprToKind(const TypeName('int')), const IntKind());
      expect(typeExprToKind(const TypeName('Int')), const IntKind());
      expect(typeExprToKind(const TypeName('bool')), const BoolKind());
      expect(typeExprToKind(const TypeName('Bool')), const BoolKind());
      expect(typeExprToKind(const TypeName('str')), const StrKind());
      expect(typeExprToKind(const TypeName('Str')), const StrKind());
      expect(typeExprToKind(const TypeName('string')), const StrKind());
      expect(typeExprToKind(const TypeName('String')), const StrKind());
      expect(typeExprToKind(const TypeName('nil')), const NilKind());
      expect(typeExprToKind(const TypeName('Nil')), const NilKind());
      expect(typeExprToKind(const TypeName('any')), const AnyKind());
      expect(typeExprToKind(const TypeName('Any')), const AnyKind());
      expect(typeExprToKind(const TypeName('_')), const AnyKind());
      expect(typeExprToKind(const TypeName('sym')), const SymbolKind());
      expect(typeExprToKind(const TypeName('Symbol')), const SymbolKind());
      expect(typeExprToKind(const TypeName('symbol')), const SymbolKind());
    });

    test('unknown_bare_name_is_named', () {
      expect(typeExprToKind(const TypeName('Token')), const NamedKind('Token'));
    });

    test('bare_int_is_int', () {
      expect(typeExprToKind(const TypeInt(0)), const IntKind());
    });

    test('fn_list_is_function_of_param_arity', () {
      const te = TypeList([
        TypeName('fn'),
        TypeList([TypeName('a'), TypeName('b')]),
        TypeName('int'),
      ]);
      expect(typeExprToKind(te), const FunctionKind(arity: 2));
    });

    test('fn_without_param_list_is_any', () {
      // (fn x): second element is not a list → falls through.
      const te = TypeList([TypeName('fn'), TypeName('x')]);
      expect(typeExprToKind(te), const AnyKind());
    });

    test('int_range_list_is_int', () {
      const te = TypeList([TypeName('Int'), TypeInt(0), TypeInt(9)]);
      expect(typeExprToKind(te), const IntKind());
    });

    test('int_list_of_wrong_length_is_any', () {
      const te =
          TypeList([TypeName('Int'), TypeInt(0), TypeInt(9), TypeInt(10)]);
      expect(typeExprToKind(te), const AnyKind());
    });

    test('member_int_list_is_int', () {
      const te = TypeList([
        TypeName('Member'),
        TypeName('int'),
        TypeList([TypeInt(1), TypeInt(2)]),
      ]);
      expect(typeExprToKind(te), const IntKind());
      const teCap = TypeList([
        TypeName('Member'),
        TypeName('Int'),
        TypeList([TypeInt(1)]),
      ]);
      expect(typeExprToKind(teCap), const IntKind());
    });

    test('member_non_int_base_is_any', () {
      const te = TypeList([
        TypeName('Member'),
        TypeName('str'),
        TypeList([TypeInt(1)]),
      ]);
      expect(typeExprToKind(te), const AnyKind());
    });

    test('single_name_list_recurses', () {
      const te = TypeList([TypeName('bool')]);
      expect(typeExprToKind(te), const BoolKind());
      const teNamed = TypeList([TypeName('Custom')]);
      expect(typeExprToKind(teNamed), const NamedKind('Custom'));
    });

    test('anything_else_is_any', () {
      expect(typeExprToKind(const TypeList([])), const AnyKind());
      expect(typeExprToKind(const TypeList([TypeInt(1), TypeInt(2)])),
          const AnyKind());
      const nested = TypeList([
        TypeName('List'),
        TypeList([TypeName('int')]),
      ]);
      expect(typeExprToKind(nested), const AnyKind());
    });
  });

  // ---- White-box: exprToKind ----

  group('expr_to_kind', () {
    test('literals', () {
      expect(exprToKind(const IntLit(value: 1, line: 1, column: 1)),
          const IntKind());
      expect(exprToKind(const BoolLit(value: true, line: 1, column: 1)),
          const BoolKind());
      expect(exprToKind(const NilLit(line: 1, column: 1)), const NilKind());
      expect(exprToKind(const SymLit(name: 's', line: 1, column: 1)),
          const SymbolKind());
      expect(exprToKind(const StrLit(value: 's', line: 1, column: 1)),
          const StrKind());
    });

    test('lambda_arity', () {
      expect(
          exprToKind(const Lambda(params: ['a', 'b', 'c'], line: 1, column: 1)),
          const FunctionKind(arity: 3));
      expect(exprToKind(const Lambda(line: 1, column: 1)),
          const FunctionKind(arity: 0));
    });

    test('compounds_fall_back_to_any', () {
      expect(exprToKind(const VarRef(name: 'x', line: 1, column: 1)),
          const AnyKind());
      expect(
          exprToKind(Apply(
              fnExpr: const VarRef(name: 'f', line: 1, column: 1),
              line: 1,
              column: 1)),
          const AnyKind());
      expect(
          exprToKind(If(
              cond: const BoolLit(value: true, line: 1, column: 1),
              thenBranch: const IntLit(value: 1, line: 1, column: 1),
              elseBranch: const IntLit(value: 2, line: 1, column: 1),
              line: 1,
              column: 1)),
          const AnyKind());
      expect(exprToKind(const Let(line: 1, column: 1)), const AnyKind());
      expect(exprToKind(const LetStar(line: 1, column: 1)), const AnyKind());
      expect(exprToKind(const Begin(line: 1, column: 1)), const AnyKind());
      expect(
          exprToKind(Match(
              scrutinee: const VarRef(name: 'x', line: 1, column: 1),
              line: 1,
              column: 1)),
          const AnyKind());
    });
  });
}
