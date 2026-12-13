/// Port of the reference `rust/type-declarations` unit suite (all
/// 14 tests; the 3 doctest examples' assertions are all covered by
/// these unit mirrors) plus value-semantics tests.
library;

import 'package:coding_adventures_type_declarations/type_declarations.dart';
import 'package:test/test.dart';

void main() {
  group('iir hint', () {
    test('int', () {
      expect(const IntKind().toIirHint(), equals('i64'));
    });

    test('bool', () {
      expect(const BoolKind().toIirHint(), equals('bool'));
    });

    test('str', () {
      expect(const StrKind().toIirHint(), equals('str'));
    });

    test('closure', () {
      expect(const FunctionKind(arity: 1).toIirHint(), equals('closure'));
      expect(const FunctionKind(arity: 0).toIirHint(), equals('closure'));
    });

    test('any variants', () {
      // All non-concrete kinds map to "any"
      expect(const AnyKind().toIirHint(), equals('any'));
      expect(const NilKind().toIirHint(), equals('any'));
      expect(const SymbolKind().toIirHint(), equals('any'));
      expect(const ListKind().toIirHint(), equals('any'));
      expect(const NamedKind('Foo').toIirHint(), equals('any'));
    });

    test('is concrete hint', () {
      expect(const IntKind().isConcreteHint(), isTrue);
      expect(const BoolKind().isConcreteHint(), isTrue);
      expect(const FunctionKind(arity: 2).isConcreteHint(), isTrue);
      expect(const AnyKind().isConcreteHint(), isFalse);
      expect(const NilKind().isConcreteHint(), isFalse);
    });
  });

  group('annotated node', () {
    test('iir hint', () {
      const node = AnnotatedNode(
          ruleName: 'atom',
          kind: IntKind(),
          startLine: 1,
          startColumn: 1,
          endLine: 1,
          endColumn: 2);
      expect(node.iirHint(), equals('i64'));
    });

    test('child node lookup', () {
      const child = AnnotatedNode(ruleName: 'atom', kind: IntKind());
      const root = AnnotatedNode(
          ruleName: 'expr', kind: IntKind(), children: [NodeChild(child)]);
      expect(root.childNode('atom'), isNotNull);
      expect(root.childNode('compound'), isNull);
    });

    test('node children skips token leaves', () {
      const root = AnnotatedNode(ruleName: 'expr', kind: IntKind(), children: [
        NodeChild(AnnotatedNode(ruleName: 'a', kind: IntKind())),
        TokenChild(text: '(', line: 1, column: 1),
        NodeChild(AnnotatedNode(ruleName: 'b', kind: BoolKind())),
      ]);
      final kids = root.nodeChildren();
      expect(kids.length, equals(2));
      expect(kids[0].ruleName, equals('a'));
      expect(kids[1].ruleName, equals('b'));
    });

    test('position fallback', () {
      const n = AnnotatedNode(ruleName: 'x', kind: AnyKind());
      expect(n.position(), equals((0, 0)));
      const m = AnnotatedNode(
          ruleName: 'x', kind: AnyKind(), startLine: 3, startColumn: 4);
      expect(m.position(), equals((3, 4)));
    });
  });

  group('resolve', () {
    test('alias chain', () {
      final d = TypeDeclarations('twig');
      // Nat → Int
      d.namedTypes['Nat'] = const AliasDecl(target: IntKind());
      expect(d.resolve(const NamedKind('Nat')), equals(const IntKind()));
      // Non-Named kinds pass through unchanged
      expect(d.resolve(const BoolKind()), equals(const BoolKind()));
    });

    test('alias cycle returns any', () {
      final d = TypeDeclarations('twig');
      // A → Named("A") — direct cycle
      d.namedTypes['A'] = const AliasDecl(target: NamedKind('A'));
      // Should not loop forever; depth guard kicks in and returns Any
      expect(d.resolve(const NamedKind('A')), equals(const AnyKind()));
    });

    test('named record stays named', () {
      final d = TypeDeclarations('twig');
      d.namedTypes['Point'] = const RecordDecl(fields: []);
      // Records are not aliases — Named("Point") stays as-is
      expect(d.resolve(const NamedKind('Point')),
          equals(const NamedKind('Point')));
    });

    test('depth limit exact boundary', () {
      // 33 advances max, then Any: a 33-alias chain resolving to Int
      // still returns Any (the guard fires on entry at depth 33
      // without resolving further) — exactly the reference's
      // `resolve_depth` semantics.
      TypeDeclarations chain(int n) {
        final d = TypeDeclarations('twig');
        for (var i = 0; i < n; i++) {
          d.namedTypes['A$i'] = AliasDecl(target: NamedKind('A${i + 1}'));
        }
        d.namedTypes['A$n'] = const AliasDecl(target: IntKind());
        return d;
      }

      // 32 advances then Int: resolves (depths 0..32 advance, the
      // 33rd lookup lands on Int... precisely: chain(2) below pins
      // the passing shape).
      final short = chain(2);
      expect(short.resolve(const NamedKind('A0')), equals(const IntKind()));
      // 100-alias chain: guard fires.
      final deep = chain(100);
      expect(deep.resolve(const NamedKind('A0')), equals(const AnyKind()));
      // Exact boundary: 32 aliases resolve, 33 fire the guard.
      final edge = chain(31);
      expect(edge.resolve(const NamedKind('A0')), equals(const IntKind()));
      final over = chain(32);
      expect(over.resolve(const NamedKind('A0')), equals(const AnyKind()));
    });
  });

  group('union variants', () {
    test('lookup', () {
      final d = TypeDeclarations('twig');
      d.namedTypes['Shape'] = const UnionDecl(variants: [
        VariantDecl(name: 'Circle', fields: []),
        VariantDecl(name: 'Rect', fields: []),
      ]);
      final vs = d.unionVariants('Shape')!;
      expect(vs, equals(['Circle', 'Rect']));
      expect(d.unionVariants('Unknown'), isNull);
    });

    test('non-union name returns none', () {
      final d = TypeDeclarations('twig');
      d.namedTypes['Nat'] = const AliasDecl(target: IntKind());
      expect(d.unionVariants('Nat'), isNull);
    });
  });

  group('baseline', () {
    test('new is empty', () {
      final d = TypeDeclarations('twig');
      expect(d.language, equals('twig'));
      expect(d.namedTypes, isEmpty);
      expect(d.globals, isEmpty);
      expect(d.typedMode, isNull);
    });
  });

  group('value semantics', () {
    test('declarations equality and rendering', () {
      final a = TypeDeclarations('twig')
        ..namedTypes['N'] = const AliasDecl(target: IntKind())
        ..globals['x'] = const IntKind()
        ..typedMode = TypedModeDecl.strict;
      final b = TypeDeclarations('twig')
        ..namedTypes['N'] = const AliasDecl(target: IntKind())
        ..globals['x'] = const IntKind()
        ..typedMode = TypedModeDecl.strict;
      final c = TypeDeclarations('twig');
      expect(a, equals(b));
      expect(a.hashCode, equals(b.hashCode));
      expect(a == c, isFalse);
      expect(a == 'x', isFalse);
      expect(a.toString(), contains('TypeDeclarations'));
      // Map-inequality arms: different lengths and different values.
      final d = TypeDeclarations('twig')..globals['x'] = const BoolKind();
      expect(a == d, isFalse);
      final e = TypeDeclarations('lua');
      expect(a == e, isFalse);
      // Equal maps hash equally regardless of insertion order
      // (regression: the hash combiner must commute).
      final f = TypeDeclarations('twig')
        ..namedTypes['N'] = const AliasDecl(target: IntKind())
        ..globals['x'] = const IntKind()
        ..typedMode = TypedModeDecl.strict;
      final g = TypeDeclarations('twig')
        ..globals['x'] = const IntKind()
        ..namedTypes['M'] = const AliasDecl(target: BoolKind())
        ..namedTypes['N'] = const AliasDecl(target: IntKind())
        ..typedMode = TypedModeDecl.strict;
      f.namedTypes['M'] = const AliasDecl(target: BoolKind());
      expect(f, equals(g));
      expect(f.hashCode, equals(g.hashCode));
    });

    test('decl equality and rendering', () {
      const r1 = RecordDecl(fields: [FieldDecl(name: 'x', kind: IntKind())]);
      const r2 = RecordDecl(fields: [FieldDecl(name: 'x', kind: IntKind())]);
      const r3 = RecordDecl(fields: []);
      expect(r1, equals(r2));
      expect(r1.hashCode, equals(r2.hashCode));
      expect(r1 == r3, isFalse);
      expect(r1 == 'x', isFalse);
      expect(r1.toString(), contains('RecordDecl'));

      const u1 = UnionDecl(variants: [VariantDecl(name: 'A', fields: [])]);
      const u2 = UnionDecl(variants: [VariantDecl(name: 'A', fields: [])]);
      const u3 = UnionDecl(variants: [VariantDecl(name: 'B', fields: [])]);
      expect(u1, equals(u2));
      expect(u1.hashCode, equals(u2.hashCode));
      expect(u1 == u3, isFalse);
      expect(u1 == r1, isFalse);
      expect(u1.toString(), contains('UnionDecl'));

      const a1 = AliasDecl(target: IntKind());
      const a2 = AliasDecl(target: IntKind());
      const a3 = AliasDecl(target: BoolKind());
      expect(a1, equals(a2));
      expect(a1.hashCode, equals(a2.hashCode));
      expect(a1 == a3, isFalse);
      expect(a1 == r1, isFalse);
      expect(a1.toString(), contains('AliasDecl'));

      const f1 = FieldDecl(name: 'x', kind: IntKind());
      const f2 = FieldDecl(name: 'x', kind: IntKind());
      const f3 = FieldDecl(name: 'y', kind: IntKind());
      expect(f1, equals(f2));
      expect(f1.hashCode, equals(f2.hashCode));
      expect(f1 == f3, isFalse);
      expect(f1 == 'x', isFalse);
      expect(f1.toString(), contains('FieldDecl'));

      const v1 = VariantDecl(name: 'A', fields: []);
      const v2 = VariantDecl(name: 'A', fields: []);
      const v3 = VariantDecl(name: 'B', fields: []);
      expect(v1, equals(v2));
      expect(v1.hashCode, equals(v2.hashCode));
      expect(v1 == v3, isFalse);
      expect(v1 == f1, isFalse);
      expect(v1.toString(), contains('VariantDecl'));
    });

    test('kind equality and rendering', () {
      const kinds = [
        IntKind(),
        BoolKind(),
        NilKind(),
        SymbolKind(),
        StrKind(),
        ListKind(),
        NamedKind('A'),
        FunctionKind(arity: 2),
        AnyKind(),
      ];
      // Self-equal, cross-unequal, rendered.
      for (var i = 0; i < kinds.length; i++) {
        expect(kinds[i] == kinds[i], isTrue);
        expect(kinds[i].hashCode, equals(kinds[i].hashCode));
        expect(kinds[i].toString(), isNotEmpty);
        for (var j = 0; j < kinds.length; j++) {
          if (i != j) expect(kinds[i] == kinds[j], isFalse);
        }
      }
      expect(const NamedKind('A') == const NamedKind('B'), isFalse);
      expect(const FunctionKind(arity: 1) == const FunctionKind(arity: 2),
          isFalse);
      expect(const IntKind() == 'x', isFalse);
      expect(TypedModeDecl.values.length, equals(3));
    });

    test('annotated children affect equality', () {
      const a = AnnotatedNode(
          ruleName: 'x',
          kind: IntKind(),
          children: [NodeChild(AnnotatedNode(ruleName: 'y', kind: IntKind()))]);
      const b = AnnotatedNode(
          ruleName: 'x',
          kind: IntKind(),
          children: [NodeChild(AnnotatedNode(ruleName: 'y', kind: IntKind()))]);
      const c = AnnotatedNode(ruleName: 'x', kind: IntKind());
      const d = AnnotatedNode(
          ruleName: 'x',
          kind: IntKind(),
          children: [NodeChild(AnnotatedNode(ruleName: 'z', kind: IntKind()))]);
      expect(a, equals(b));
      expect(a == c, isFalse); // different child counts
      expect(a == d, isFalse); // same shape, different child
    });

    test('annotated equality and rendering', () {
      const n1 = AnnotatedNode(ruleName: 'a', kind: IntKind());
      const n2 = AnnotatedNode(ruleName: 'a', kind: IntKind());
      const n3 = AnnotatedNode(ruleName: 'b', kind: IntKind());
      expect(n1, equals(n2));
      expect(n1.hashCode, equals(n2.hashCode));
      expect(n1 == n3, isFalse);
      expect(n1 == 'x', isFalse);
      expect(n1.toString(), contains('AnnotatedNode'));

      const t1 = TokenChild(text: 'x', line: 1, column: 2);
      const t2 = TokenChild(text: 'x', line: 1, column: 2);
      const t3 = TokenChild(text: 'y', line: 1, column: 2);
      expect(t1, equals(t2));
      expect(t1.hashCode, equals(t2.hashCode));
      expect(t1 == t3, isFalse);
      expect(t1 == n1, isFalse);
      expect(t1.toString(), contains('TokenChild'));

      const c1 = NodeChild(n1);
      const c2 = NodeChild(n2);
      expect(c1, equals(c2));
      expect(c1.hashCode, equals(c2.hashCode));
      expect(c1 == t1, isFalse);
      expect(c1.toString(), contains('NodeChild'));
    });
  });
}
