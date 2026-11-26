/// Value semantics for every AST node: `==`, `hashCode`, and
/// `toString` on equal pairs, plus one field-difference and one
/// wrong-type inequality each.
library;

import 'package:coding_adventures_twig_parser/twig_parser.dart';
import 'package:test/test.dart';

void main() {
  group('value_semantics', () {
    test('program', () {
      const a =
          Program(forms: [ExprForm(IntLit(value: 1, line: 1, column: 1))]);
      const b =
          Program(forms: [ExprForm(IntLit(value: 1, line: 1, column: 1))]);
      expect(a, b);
      expect(a.hashCode, b.hashCode);
      expect(a.toString(), contains('Program'));
      expect(a == const Program(forms: []), isFalse);
      expect(a == const Program(forms: [], moduleInfo: ModuleInfo(name: 'm')),
          isFalse);
      expect(a == const TypeName('x'), isFalse);
    });

    test('module_info', () {
      const a = ModuleInfo(
          name: 'm',
          typedMode: TypedMode.strict,
          exports: ['e'],
          imports: ['i']);
      const b = ModuleInfo(
          name: 'm',
          typedMode: TypedMode.strict,
          exports: ['e'],
          imports: ['i']);
      expect(a, b);
      expect(a.hashCode, b.hashCode);
      expect(a.toString(), contains('ModuleInfo'));
      expect(a == const ModuleInfo(name: 'n'), isFalse);
      expect(a == const TypeName('x'), isFalse);
    });

    test('expr_form', () {
      const a = ExprForm(IntLit(value: 1, line: 1, column: 1));
      const b = ExprForm(IntLit(value: 1, line: 1, column: 1));
      expect(a, b);
      expect(a.hashCode, b.hashCode);
      expect(a.toString(), contains('ExprForm'));
      expect(a == const ExprForm(NilLit(line: 1, column: 1)), isFalse);
      expect(a == const TypeName('x'), isFalse);
    });

    test('define', () {
      const a = Define(
          name: 'x',
          typeAnnotation: UnrefinedInt(),
          expr: IntLit(value: 1, line: 1, column: 1),
          line: 1,
          column: 1);
      const b = Define(
          name: 'x',
          typeAnnotation: UnrefinedInt(),
          expr: IntLit(value: 1, line: 1, column: 1),
          line: 1,
          column: 1);
      expect(a, b);
      expect(a.hashCode, b.hashCode);
      expect(a.toString(), contains('Define'));
      expect(
          a ==
              const Define(
                  name: 'y',
                  expr: IntLit(value: 1, line: 1, column: 1),
                  line: 1,
                  column: 1),
          isFalse);
      expect(a == const TypeName('x'), isFalse);
    });

    test('type_alias', () {
      const a = TypeAlias(name: 'T', expr: TypeName('int'), line: 1, column: 1);
      const b = TypeAlias(name: 'T', expr: TypeName('int'), line: 1, column: 1);
      expect(a, b);
      expect(a.hashCode, b.hashCode);
      expect(a.toString(), contains('TypeAlias'));
      expect(
          a ==
              const TypeAlias(
                  name: 'U', expr: TypeName('int'), line: 1, column: 1),
          isFalse);
      expect(a == const TypeName('x'), isFalse);
    });

    test('record_field', () {
      const a = RecordField(name: 'f', typeAnnotation: UnrefinedInt());
      const b = RecordField(name: 'f', typeAnnotation: UnrefinedInt());
      expect(a, b);
      expect(a.hashCode, b.hashCode);
      expect(a.toString(), contains('RecordField'));
      expect(a == const RecordField(name: 'g', typeAnnotation: UnrefinedInt()),
          isFalse);
      expect(a == const TypeName('x'), isFalse);
    });

    test('record_def', () {
      const a = RecordDef(
          name: 'R',
          fields: [RecordField(name: 'f', typeAnnotation: UnrefinedInt())],
          line: 1,
          column: 1);
      const b = RecordDef(
          name: 'R',
          fields: [RecordField(name: 'f', typeAnnotation: UnrefinedInt())],
          line: 1,
          column: 1);
      expect(a, b);
      expect(a.hashCode, b.hashCode);
      expect(a.toString(), contains('RecordDef'));
      expect(a == const RecordDef(name: 'R', line: 1, column: 1), isFalse);
      expect(a == const TypeName('x'), isFalse);
    });

    test('union_variant', () {
      const a = UnionVariant(
          name: 'V',
          fields: [RecordField(name: 'f', typeAnnotation: UnrefinedBool())]);
      const b = UnionVariant(
          name: 'V',
          fields: [RecordField(name: 'f', typeAnnotation: UnrefinedBool())]);
      expect(a, b);
      expect(a.hashCode, b.hashCode);
      expect(a.toString(), contains('UnionVariant'));
      expect(a == const UnionVariant(name: 'W'), isFalse);
      expect(a == const TypeName('x'), isFalse);
    });

    test('union_def', () {
      const a = UnionDef(
          name: 'U', variants: [UnionVariant(name: 'V')], line: 1, column: 1);
      const b = UnionDef(
          name: 'U', variants: [UnionVariant(name: 'V')], line: 1, column: 1);
      expect(a, b);
      expect(a.hashCode, b.hashCode);
      expect(a.toString(), contains('UnionDef'));
      expect(a == const UnionDef(name: 'U', line: 2, column: 1), isFalse);
      expect(a == const TypeName('x'), isFalse);
    });

    test('type_name', () {
      expect(const TypeName('a'), const TypeName('a'));
      expect(const TypeName('a').hashCode, const TypeName('a').hashCode);
      expect(const TypeName('a').toString(), contains('TypeName'));
      expect(const TypeName('a') == const TypeName('b'), isFalse);
      expect(const TypeName('a') == const TypeInt(1), isFalse);
    });

    test('type_int', () {
      expect(const TypeInt(1), const TypeInt(1));
      expect(const TypeInt(1).hashCode, const TypeInt(1).hashCode);
      expect(const TypeInt(1).toString(), contains('TypeInt'));
      expect(const TypeInt(1) == const TypeInt(2), isFalse);
      expect(const TypeInt(1) == const TypeName('x'), isFalse);
    });

    test('type_list', () {
      const a = TypeList([TypeName('a'), TypeInt(1)]);
      const b = TypeList([TypeName('a'), TypeInt(1)]);
      expect(a, b);
      expect(a.hashCode, b.hashCode);
      expect(a.toString(), contains('TypeList'));
      expect(a == const TypeList([TypeName('a')]), isFalse);
      expect(a == const TypeName('x'), isFalse);
    });

    test('unrefined_int', () {
      expect(const UnrefinedInt(), const UnrefinedInt());
      expect(const UnrefinedInt().hashCode, const UnrefinedInt().hashCode);
      expect(const UnrefinedInt().toString(), contains('UnrefinedInt'));
      expect(const UnrefinedInt() == const AnyType(), isFalse);
    });

    test('unrefined_bool', () {
      expect(const UnrefinedBool(), const UnrefinedBool());
      expect(const UnrefinedBool().hashCode, const UnrefinedBool().hashCode);
      expect(const UnrefinedBool().toString(), contains('UnrefinedBool'));
      expect(const UnrefinedBool() == const AnyType(), isFalse);
    });

    test('any_type', () {
      expect(const AnyType(), const AnyType());
      expect(const AnyType().hashCode, const AnyType().hashCode);
      expect(const AnyType().toString(), contains('AnyType'));
      expect(const AnyType() == const UnrefinedInt(), isFalse);
    });

    test('range_int', () {
      final a = RangeInt(lo: BigInt.zero, hi: BigInt.from(9));
      final b = RangeInt(lo: BigInt.zero, hi: BigInt.from(9));
      expect(a, b);
      expect(a.hashCode, b.hashCode);
      expect(a.toString(), contains('RangeInt'));
      expect(a == RangeInt(lo: BigInt.zero, hi: BigInt.from(8)), isFalse);
      expect(a == const AnyType(), isFalse);
    });

    test('membership_int', () {
      final a = MembershipInt(values: [BigInt.one, BigInt.two]);
      final b = MembershipInt(values: [BigInt.one, BigInt.two]);
      expect(a, b);
      expect(a.hashCode, b.hashCode);
      expect(a.toString(), contains('MembershipInt'));
      expect(a == MembershipInt(values: [BigInt.one]), isFalse);
      expect(a == const AnyType(), isFalse);
    });

    test('opaque_type', () {
      const a = OpaqueType(TypeName('x'));
      const b = OpaqueType(TypeName('x'));
      expect(a, b);
      expect(a.hashCode, b.hashCode);
      expect(a.toString(), contains('OpaqueType'));
      expect(a == const OpaqueType(TypeName('y')), isFalse);
      expect(a == const AnyType(), isFalse);
    });

    test('int_lit', () {
      const a = IntLit(value: 3, line: 1, column: 2);
      const b = IntLit(value: 3, line: 1, column: 2);
      expect(a, b);
      expect(a.hashCode, b.hashCode);
      expect(a.toString(), contains('IntLit'));
      expect(a == const IntLit(value: 4, line: 1, column: 2), isFalse);
      expect(a == const NilLit(line: 1, column: 1), isFalse);
    });

    test('bool_lit', () {
      const a = BoolLit(value: true, line: 1, column: 1);
      const b = BoolLit(value: true, line: 1, column: 1);
      expect(a, b);
      expect(a.hashCode, b.hashCode);
      expect(a.toString(), contains('BoolLit'));
      expect(a == const BoolLit(value: false, line: 1, column: 1), isFalse);
      expect(a == const NilLit(line: 1, column: 1), isFalse);
    });

    test('nil_lit', () {
      const a = NilLit(line: 1, column: 1);
      const b = NilLit(line: 1, column: 1);
      expect(a, b);
      expect(a.hashCode, b.hashCode);
      expect(a.toString(), contains('NilLit'));
      expect(a == const NilLit(line: 2, column: 1), isFalse);
      expect(a == const TypeName('x'), isFalse);
    });

    test('str_lit', () {
      const a = StrLit(value: 's', line: 1, column: 1);
      const b = StrLit(value: 's', line: 1, column: 1);
      expect(a, b);
      expect(a.hashCode, b.hashCode);
      expect(a.toString(), contains('StrLit'));
      expect(a == const StrLit(value: 't', line: 1, column: 1), isFalse);
      expect(a == const NilLit(line: 1, column: 1), isFalse);
    });

    test('sym_lit', () {
      const a = SymLit(name: 's', line: 1, column: 1);
      const b = SymLit(name: 's', line: 1, column: 1);
      expect(a, b);
      expect(a.hashCode, b.hashCode);
      expect(a.toString(), contains('SymLit'));
      expect(a == const SymLit(name: 't', line: 1, column: 1), isFalse);
      expect(a == const NilLit(line: 1, column: 1), isFalse);
    });

    test('var_ref', () {
      const a = VarRef(name: 'x', line: 1, column: 1);
      const b = VarRef(name: 'x', line: 1, column: 1);
      expect(a, b);
      expect(a.hashCode, b.hashCode);
      expect(a.toString(), contains('VarRef'));
      expect(a == const VarRef(name: 'y', line: 1, column: 1), isFalse);
      expect(a == const NilLit(line: 1, column: 1), isFalse);
    });

    test('lambda', () {
      const a = Lambda(
          params: ['x'],
          paramAnnotations: [UnrefinedInt()],
          returnAnnotation: UnrefinedBool(),
          body: [IntLit(value: 1, line: 1, column: 1)],
          line: 1,
          column: 1);
      const b = Lambda(
          params: ['x'],
          paramAnnotations: [UnrefinedInt()],
          returnAnnotation: UnrefinedBool(),
          body: [IntLit(value: 1, line: 1, column: 1)],
          line: 1,
          column: 1);
      expect(a, b);
      expect(a.hashCode, b.hashCode);
      expect(a.toString(), contains('Lambda'));
      expect(a == const Lambda(params: ['y'], line: 1, column: 1), isFalse);
      expect(a == const NilLit(line: 1, column: 1), isFalse);
    });

    test('if', () {
      const cond = BoolLit(value: true, line: 1, column: 1);
      const one = IntLit(value: 1, line: 1, column: 1);
      const two = IntLit(value: 2, line: 1, column: 1);
      const a =
          If(cond: cond, thenBranch: one, elseBranch: two, line: 1, column: 1);
      const b =
          If(cond: cond, thenBranch: one, elseBranch: two, line: 1, column: 1);
      expect(a, b);
      expect(a.hashCode, b.hashCode);
      expect(a.toString(), contains('If('));
      expect(
          a ==
              const If(
                  cond: cond,
                  thenBranch: two,
                  elseBranch: two,
                  line: 1,
                  column: 1),
          isFalse);
      expect(a == const NilLit(line: 1, column: 1), isFalse);
    });

    test('apply', () {
      const a = Apply(
          fnExpr: VarRef(name: 'f', line: 1, column: 1),
          args: [IntLit(value: 1, line: 1, column: 1)],
          line: 1,
          column: 1);
      const b = Apply(
          fnExpr: VarRef(name: 'f', line: 1, column: 1),
          args: [IntLit(value: 1, line: 1, column: 1)],
          line: 1,
          column: 1);
      expect(a, b);
      expect(a.hashCode, b.hashCode);
      expect(a.toString(), contains('Apply'));
      expect(
          a ==
              const Apply(
                  fnExpr: VarRef(name: 'f', line: 1, column: 1),
                  line: 1,
                  column: 1),
          isFalse);
      expect(a == const NilLit(line: 1, column: 1), isFalse);
    });

    test('let', () {
      const a = Let(
          bindings: [('x', IntLit(value: 1, line: 1, column: 1))],
          body: [VarRef(name: 'x', line: 1, column: 1)],
          line: 1,
          column: 1);
      const b = Let(
          bindings: [('x', IntLit(value: 1, line: 1, column: 1))],
          body: [VarRef(name: 'x', line: 1, column: 1)],
          line: 1,
          column: 1);
      expect(a, b);
      expect(a.hashCode, b.hashCode);
      expect(a.toString(), contains('Let('));
      expect(a == const Let(line: 1, column: 1), isFalse);
      expect(a == const NilLit(line: 1, column: 1), isFalse);
    });

    test('let_star', () {
      const a = LetStar(
          bindings: [('x', IntLit(value: 1, line: 1, column: 1))],
          body: [VarRef(name: 'x', line: 1, column: 1)],
          line: 1,
          column: 1);
      const b = LetStar(
          bindings: [('x', IntLit(value: 1, line: 1, column: 1))],
          body: [VarRef(name: 'x', line: 1, column: 1)],
          line: 1,
          column: 1);
      expect(a, b);
      expect(a.hashCode, b.hashCode);
      expect(a.toString(), contains('LetStar'));
      expect(a == const LetStar(line: 1, column: 1), isFalse);
      expect(a == const NilLit(line: 1, column: 1), isFalse);
    });

    test('begin', () {
      const a = Begin(
          exprs: [IntLit(value: 1, line: 1, column: 1)], line: 1, column: 1);
      const b = Begin(
          exprs: [IntLit(value: 1, line: 1, column: 1)], line: 1, column: 1);
      expect(a, b);
      expect(a.hashCode, b.hashCode);
      expect(a.toString(), contains('Begin'));
      expect(
          a ==
              const Begin(exprs: [
                IntLit(value: 1, line: 1, column: 1),
                IntLit(value: 2, line: 1, column: 1)
              ], line: 1, column: 1),
          isFalse);
      expect(a == const NilLit(line: 1, column: 1), isFalse);
    });

    test('match', () {
      const arm = MatchArm(
          pat: WildcardPat(), body: [IntLit(value: 1, line: 1, column: 1)]);
      const a = Match(
          scrutinee: VarRef(name: 'x', line: 1, column: 1),
          arms: [arm],
          line: 1,
          column: 1);
      const b = Match(
          scrutinee: VarRef(name: 'x', line: 1, column: 1),
          arms: [arm],
          line: 1,
          column: 1);
      expect(a, b);
      expect(a.hashCode, b.hashCode);
      expect(a.toString(), contains('Match'));
      expect(
          a ==
              const Match(
                  scrutinee: VarRef(name: 'y', line: 1, column: 1),
                  line: 1,
                  column: 1),
          isFalse);
      expect(a == const NilLit(line: 1, column: 1), isFalse);
    });

    test('match_arm', () {
      const a = MatchArm(
          pat: BindingPat('x'), body: [IntLit(value: 1, line: 1, column: 1)]);
      const b = MatchArm(
          pat: BindingPat('x'), body: [IntLit(value: 1, line: 1, column: 1)]);
      expect(a, b);
      expect(a.hashCode, b.hashCode);
      expect(a.toString(), contains('MatchArm'));
      expect(a == const MatchArm(pat: WildcardPat()), isFalse);
      expect(a == const TypeName('x'), isFalse);
    });

    test('wildcard_pat', () {
      expect(const WildcardPat(), const WildcardPat());
      expect(const WildcardPat().hashCode, const WildcardPat().hashCode);
      expect(const WildcardPat().toString(), contains('WildcardPat'));
      expect(const WildcardPat() == const BindingPat('x'), isFalse);
    });

    test('binding_pat', () {
      expect(const BindingPat('x'), const BindingPat('x'));
      expect(const BindingPat('x').hashCode, const BindingPat('x').hashCode);
      expect(const BindingPat('x').toString(), contains('BindingPat'));
      expect(const BindingPat('x') == const BindingPat('y'), isFalse);
      expect(const BindingPat('x') == const WildcardPat(), isFalse);
    });

    test('variant_pat', () {
      const a = VariantPat(name: 'V', bindings: ['x', 'y']);
      const b = VariantPat(name: 'V', bindings: ['x', 'y']);
      expect(a, b);
      expect(a.hashCode, b.hashCode);
      expect(a.toString(), contains('VariantPat'));
      expect(a == const VariantPat(name: 'V', bindings: ['x']), isFalse);
      expect(a == const WildcardPat(), isFalse);
    });
  });
}
