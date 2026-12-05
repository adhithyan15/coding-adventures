/// Mirrors of the reference `lang-refinement-protocol` tests,
/// including the mock bridge.
library;

import 'package:coding_adventures_lang_refined_types/lang_refined_types.dart'
    as rlt;
import 'package:coding_adventures_lang_refinement_checker/lang_refinement_checker.dart'
    as lrc;
import 'package:coding_adventures_lang_refinement_protocol/lang_refinement_protocol.dart';
import 'package:test/test.dart';

// ─── Mock bridge ─────────────────────────────────────────────────────
// Minimal, self-contained bridge used only in tests.

// Minimal expression type for tests.
sealed class MockExpr {
  const MockExpr();
}

/// An integer literal.
final class IntLit extends MockExpr {
  const IntLit(this.value);
  final int value;
}

/// A variable reference.
final class Var extends MockExpr {
  const Var(this.name);
  final String name;
}

/// A simple `(< var literal)` guard.
final class LtGuard extends MockExpr {
  const LtGuard(this.variable, this.bound);
  final String variable;
  final int bound;
}

/// A `(and guard1 guard2)` conjunction.
final class AndGuard extends MockExpr {
  const AndGuard(this.left, this.right);
  final MockExpr left;
  final MockExpr right;
}

/// Any other expression — no facts, Unconstrained evidence.
final class Other extends MockExpr {
  const Other();
}

// Minimal kind type for tests.
sealed class MockKind {
  const MockKind();
}

final class IntKind extends MockKind {
  const IntKind();

  @override
  bool operator ==(Object other) => other is IntKind;

  @override
  int get hashCode => runtimeType.hashCode;
}

/// Integer with a refinement predicate.
final class RefinedInt extends MockKind {
  const RefinedInt(this.predicate);
  final rlt.Predicate predicate;

  @override
  bool operator ==(Object other) =>
      other is RefinedInt && other.predicate == predicate;

  @override
  int get hashCode => Object.hash(runtimeType, predicate);
}

final class BoolKind extends MockKind {
  const BoolKind();

  @override
  bool operator ==(Object other) => other is BoolKind;

  @override
  int get hashCode => runtimeType.hashCode;
}

/// The mock bridge:
/// - `IntLit(n)` → `Concrete(n)`
/// - `Var(_)` with `RefinedInt(p)` kind → `Predicated([p])`
/// - anything else → `Unconstrained`
/// - `LtGuard { var, bound }` → one fact: `var ∈ (-∞, bound)`
/// - `AndGuard(l, r)` → merged facts from both children
class MockBridge extends RefinementBridge<MockExpr, MockKind> {
  const MockBridge();

  @override
  lrc.Evidence evidenceFor(MockExpr expr, MockKind? inferredKind) {
    if (expr is IntLit) {
      return lrc.Concrete(BigInt.from(expr.value));
    }
    if (expr is Var) {
      if (inferredKind is RefinedInt) {
        return lrc.Predicated([inferredKind.predicate]);
      }
      return const lrc.Unconstrained();
    }
    return const lrc.Unconstrained();
  }

  @override
  List<(String, rlt.Predicate)> narrowingFacts(MockExpr guard) {
    if (guard is LtGuard) {
      // Guard `var < bound` → Range { hi: bound, exclusive }.
      return [
        (
          guard.variable,
          rlt.Range(lo: null, hi: BigInt.from(guard.bound), inclusiveHi: false)
        )
      ];
    }
    if (guard is AndGuard) {
      return [...narrowingFacts(guard.left), ...narrowingFacts(guard.right)];
    }
    return [];
  }

  @override
  MockKind narrowKind(MockKind base, rlt.Predicate pred) {
    if (base is IntKind) {
      return RefinedInt(pred);
    }
    if (base is RefinedInt) {
      return RefinedInt(rlt.Predicate.and([base.predicate, pred]));
    }
    // Bool cannot be narrowed by integer predicates.
    return base;
  }
}

/// A [0, 128) range annotation.
rlt.RefinedType _asciiAnnotation() => rlt.RefinedType.refined(
      const rlt.KindInt(),
      rlt.Range(lo: BigInt.zero, hi: BigInt.from(128), inclusiveHi: false),
    );

void main() {
  const bridge = MockBridge();

  group('call site concrete evidence', () {
    test('concrete in range produces no diagnostic', () {
      // Literal 42 satisfies [0, 128).
      final diags = checkCallSiteRefinements(
        bridge,
        'ascii-info',
        10,
        5,
        [const IntLit(42)],
        [const IntKind()],
        [_asciiAnnotation()],
        RefinementMode.Strict,
      );
      expect(diags, isEmpty,
          reason: '42 is in [0,128); expected no diagnostic');
    });

    test('concrete out of range produces a diagnostic', () {
      // Literal 200 violates [0, 128).
      final diags = checkCallSiteRefinements(
        bridge,
        'ascii-info',
        10,
        5,
        [const IntLit(200)],
        [const IntKind()],
        [_asciiAnnotation()],
        RefinementMode.Strict,
      );
      expect(diags, hasLength(1),
          reason: '200 is outside [0,128); expected 1 diagnostic');
      expect(diags[0].message, contains('ascii-info'));
      expect(diags[0].message, contains('violates'));
      expect(diags[0].line, equals(10));
      expect(diags[0].column, equals(5));
    });
  });

  group('call site unconstrained evidence', () {
    test('unconstrained in lenient mode is silent', () {
      final diags = checkCallSiteRefinements(
        bridge,
        'ascii-info',
        1,
        1,
        [const Var('x')],
        [const IntKind()], // Int (unrefined) → Unconstrained
        [_asciiAnnotation()],
        RefinementMode.Lenient,
      );
      expect(diags, isEmpty,
          reason: 'unconstrained in lenient mode should be silent');
    });

    test('unconstrained in strict mode produces a diagnostic', () {
      final diags = checkCallSiteRefinements(
        bridge,
        'ascii-info',
        1,
        1,
        [const Var('x')],
        [const IntKind()], // Int → Unconstrained
        [_asciiAnnotation()],
        RefinementMode.Strict,
      );
      expect(diags, hasLength(1));
      expect(diags[0].message, contains('strict mode'));
    });
  });

  group('call site without annotations', () {
    test('missing annotation is silent', () {
      // paramRefinements[0] = null → no obligation, no diagnostic.
      final diags = checkCallSiteRefinements(
        bridge,
        'f',
        1,
        1,
        [const IntLit(200)],
        [const IntKind()],
        [null],
        RefinementMode.Strict,
      );
      expect(diags, isEmpty);
    });

    test('empty param refinements are silent', () {
      // No registered refinements for any param.
      final diags = checkCallSiteRefinements(
        bridge,
        'g',
        1,
        1,
        [const IntLit(999)],
        [const IntKind()],
        [],
        RefinementMode.Strict,
      );
      expect(diags, isEmpty);
    });
  });

  group('call site predicated evidence', () {
    test('predicated proven safe is silent', () {
      // x ∈ [0, 50) → safe for the [0, 128) annotation.
      final narrowPred =
          rlt.Range(lo: BigInt.zero, hi: BigInt.from(50), inclusiveHi: false);
      final diags = checkCallSiteRefinements(
        bridge,
        'ascii-info',
        5,
        10,
        [const Var('x')],
        [RefinedInt(narrowPred)],
        [_asciiAnnotation()],
        RefinementMode.Strict,
      );
      expect(diags, isEmpty,
          reason: '[0,50) ⊆ [0,128); expected no diagnostic');
    });

    test('predicated proven unsafe produces a diagnostic', () {
      // y ∈ [100, 200) — overlaps OUTSIDE [0, 128).
      final widePred = rlt.Range(
          lo: BigInt.from(100), hi: BigInt.from(200), inclusiveHi: false);
      final diags = checkCallSiteRefinements(
        bridge,
        'ascii-info',
        7,
        3,
        [const Var('y')],
        [RefinedInt(widePred)],
        [_asciiAnnotation()],
        RefinementMode.Lenient,
      );
      expect(diags, hasLength(1), reason: 'y ∈ [100,200) can violate [0,128)');
    });
  });

  group('if narrowing', () {
    test('extracts true and false branches', () {
      // Guard: `x < 128`. Variable x is Int in scope.
      const guard = LtGuard('x', 128);
      MockKind? scope(String variable) =>
          variable == 'x' ? const IntKind() : null;

      final nb = computeIfNarrowing(bridge, guard, scope);

      expect(nb.trueBranch, hasLength(1));
      expect(nb.trueBranch[0].$1, equals('x'));
      // True branch: x narrowed to RefinedInt(x < 128).
      expect(nb.trueBranch[0].$2, isA<RefinedInt>());

      expect(nb.falseBranch, hasLength(1));
      expect(nb.falseBranch[0].$1, equals('x'));
      // False branch: x narrowed to RefinedInt(NOT(x < 128)).
      expect(nb.falseBranch[0].$2, isA<RefinedInt>());
    });

    test('no facts yields empty branches', () {
      // Other expression → no narrowing facts.
      const guard = Other();
      final nb = computeIfNarrowing(bridge, guard, (_) => const IntKind());
      expect(nb.trueBranch, isEmpty);
      expect(nb.falseBranch, isEmpty);
    });

    test('variable not in scope is skipped', () {
      // Guard references `x`, but scope has no `x` → nothing narrowed.
      const guard = LtGuard('x', 128);
      final nb = computeIfNarrowing(bridge, guard, (_) => null);
      expect(nb.trueBranch, isEmpty);
      expect(nb.falseBranch, isEmpty);
    });

    test('false branch carries the negated predicate', () {
      // Narrow `x : Int` with guard `x < 10`.
      const guard = LtGuard('x', 10);
      final nb = computeIfNarrowing(bridge, guard,
          (variable) => variable == 'x' ? const IntKind() : null);

      // True: RefinedInt with Range predicate.
      final tk = nb.trueBranch[0].$2;
      expect(tk, isA<RefinedInt>());
      final tp = (tk as RefinedInt).predicate;
      expect(tp, isA<rlt.Range>());
      final tr = tp as rlt.Range;
      expect(tr.hi, equals(BigInt.from(10)));
      expect(tr.inclusiveHi, isFalse);

      // False: RefinedInt with Not(Range).
      final fk = nb.falseBranch[0].$2;
      expect(fk, isA<RefinedInt>());
      final fp = (fk as RefinedInt).predicate;
      expect(fp, isA<rlt.Not>(),
          reason: 'false branch should carry a Not(…) predicate; got $fp');
    });

    test('and guard produces two facts', () {
      // Guard: (and (x < 128) (x < 64)) → two overlapping facts for x.
      final guard = AndGuard(
        const LtGuard('x', 128),
        const LtGuard('x', 64),
      );
      final nb = computeIfNarrowing(bridge, guard,
          (variable) => variable == 'x' ? const IntKind() : null);
      // Two facts → two entries (same-variable facts are not merged).
      expect(nb.trueBranch, hasLength(2));
      expect(nb.falseBranch, hasLength(2));
    });

    test('narrow kind leaves bool unchanged', () {
      // Non-numeric kinds should pass through unchanged.
      final pred =
          rlt.Range(lo: BigInt.zero, hi: BigInt.one, inclusiveHi: true);
      final narrowed = bridge.narrowKind(const BoolKind(), pred);
      expect(narrowed, equals(const BoolKind()));
    });
  });
}
