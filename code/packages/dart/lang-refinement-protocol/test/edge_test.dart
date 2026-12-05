/// Edge tests: branches and corners the reference mirrors do not reach.
library;

import 'package:coding_adventures_lang_refined_types/lang_refined_types.dart'
    as rlt;
import 'package:coding_adventures_lang_refinement_protocol/lang_refinement_protocol.dart';
import 'package:test/test.dart';

import 'protocol_test.dart' as mock;

rlt.RefinedType _range(int lo, int hi) => rlt.RefinedType.refined(
      const rlt.KindInt(),
      rlt.Range(lo: BigInt.from(lo), hi: BigInt.from(hi), inclusiveHi: false),
    );

void main() {
  const bridge = mock.MockBridge();

  group('call site edges', () {
    test('extra annotations past the arguments are ignored', () {
      final diags = checkCallSiteRefinements(
        bridge,
        'f',
        1,
        1,
        [const mock.IntLit(200)],
        [const mock.IntKind()],
        [_range(0, 128), _range(0, 128)],
        RefinementMode.Strict,
      );
      // Only position 0 is checked (200 violates); position 1 has no
      // argument and is skipped.
      expect(diags, hasLength(1));
      expect(diags[0].message, contains('argument 0'));
    });

    test('missing kinds are passed as null', () {
      // Two annotated Var args, one kind: position 1 gets a null kind,
      // the bridge falls back to Unconstrained, strict flags it.
      final diags = checkCallSiteRefinements(
        bridge,
        'f',
        2,
        7,
        [const mock.Var('a'), const mock.Var('b')],
        [const mock.IntKind()],
        [_range(0, 128), _range(0, 128)],
        RefinementMode.Strict,
      );
      expect(diags, hasLength(2));
      expect(diags[1].message, contains('argument 1'));
      expect(diags[1].message, contains('strict mode'));
      expect(diags[1].line, equals(2));
      expect(diags[1].column, equals(7));
    });

    test('extra arguments past the annotations are ignored', () {
      final diags = checkCallSiteRefinements(
        bridge,
        'f',
        1,
        1,
        [
          const mock.IntLit(42),
          const mock.IntLit(9999),
          const mock.IntLit(9999),
        ],
        [const mock.IntKind()],
        [_range(0, 128)],
        RefinementMode.Strict,
      );
      // Only position 0 is checked (42 is safe); the violating
      // extras are silently ignored.
      expect(diags, isEmpty);
    });

    test('no arguments with annotations is silent', () {
      final diags = checkCallSiteRefinements(
        bridge,
        'f',
        1,
        1,
        <mock.MockExpr>[],
        <mock.MockKind>[],
        [_range(0, 128)],
        RefinementMode.Strict,
      );
      expect(diags, isEmpty);
    });

    test('multiple violations are all reported in order', () {
      final diags = checkCallSiteRefinements(
        bridge,
        'ascii-info',
        3,
        4,
        [const mock.IntLit(200), const mock.IntLit(300)],
        [const mock.IntKind(), const mock.IntKind()],
        [_range(0, 128), _range(0, 128)],
        RefinementMode.Lenient,
      );
      expect(diags, hasLength(2));
      expect(diags[0].message, contains('argument 0'));
      expect(diags[1].message, contains('argument 1'));
    });

    test('unsafe message matches exactly', () {
      final diags = checkCallSiteRefinements(
        bridge,
        'ascii-info',
        10,
        5,
        [const mock.IntLit(200)],
        [const mock.IntKind()],
        [_range(0, 128)],
        RefinementMode.Lenient,
      );
      expect(diags, hasLength(1));
      expect(
          diags[0].message,
          equals('refinement error: argument 0 to `ascii-info` '
              'violates annotation: value 200 violates annotation `i64`'));
    });

    test('strict unknown message matches exactly', () {
      final diags = checkCallSiteRefinements(
        bridge,
        'ascii-info',
        1,
        1,
        [const mock.Var('x')],
        [const mock.IntKind()],
        [_range(0, 128)],
        RefinementMode.Strict,
      );
      expect(diags, hasLength(1));
      expect(
          diags[0].message,
          equals('refinement error: argument 0 to `ascii-info` '
              'cannot be proven to satisfy annotation (strict mode)'));
    });

    test('diagnostic equality and hash codes', () {
      RefinementDiagnostic make([String m = 'x']) =>
          RefinementDiagnostic(message: m, line: 1, column: 2);
      expect(make() == make(), isTrue);
      expect(make() == make('y'), isFalse);
      expect(make() == RefinementDiagnostic(message: 'x', line: 9, column: 2),
          isFalse);
      expect(make() == RefinementDiagnostic(message: 'x', line: 1, column: 9),
          isFalse);
      expect(make() == 'x', isFalse);
      expect(make().hashCode, equals(make().hashCode));
    });
  });

  group('narrowing edges', () {
    test('narrowing over an already refined kind merges', () {
      // x : RefinedInt([0, 1000)) narrowed by `x < 128` merges both
      // predicates with and().
      final existing =
          rlt.Range(lo: BigInt.zero, hi: BigInt.from(1000), inclusiveHi: false);
      final nb = computeIfNarrowing(
        bridge,
        const mock.LtGuard('x', 128),
        (_) => mock.RefinedInt(existing),
      );
      expect(nb.trueBranch, hasLength(1));
      final k = nb.trueBranch[0].$2;
      expect(k, isA<mock.RefinedInt>());
      final p = (k as mock.RefinedInt).predicate;
      expect(p, isA<rlt.And>());
      final parts = (p as rlt.And).parts;
      expect(parts, hasLength(2));
      expect(parts[0], equals(existing));
      expect(parts[1], isA<rlt.Range>());
      expect((parts[1] as rlt.Range).hi, equals(BigInt.from(128)));
    });

    test('bindings construction carries both branches', () {
      final b = NarrowedBindings<mock.MockKind>(
        trueBranch: [('x', const mock.IntKind())],
        falseBranch: [],
      );
      expect(b.trueBranch, hasLength(1));
      expect(b.falseBranch, isEmpty);
    });
  });
}
