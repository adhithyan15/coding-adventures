/// Property tests for `coding_adventures_lang_refinement_protocol`,
/// using the in-lane `pbt` package: determinism/totality, the
/// lenient-subset-of-strict law, unannotated silence, narrowing
/// branch-shape laws, and per-position verdict agreement — all with
/// fixed seeds.
library;

import 'package:coding_adventures_lang_refined_types/lang_refined_types.dart'
    as rlt;
import 'package:coding_adventures_lang_refinement_checker/lang_refinement_checker.dart'
    as lrc;
import 'package:coding_adventures_lang_refinement_protocol/lang_refinement_protocol.dart';
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:test/test.dart';

import 'protocol_test.dart' as mock;

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

Gen<BigInt> _smallInt() => Gen.integer(BigInt.from(-50), BigInt.from(300));

Gen<String> _varName() => Gen.oneOf([
      Gen.constant('x'),
      Gen.constant('y'),
      Gen.constant('n'),
      Gen.constant('ghost'),
    ]);

Gen<mock.MockExpr> _expr() => Gen.oneOf([
      _smallInt().map((v) => mock.IntLit(v.toInt())),
      _varName().map(mock.Var.new),
      Gen.tuple2(_varName(), _smallInt())
          .map((t) => mock.LtGuard(t.$1, t.$2.toInt())),
      Gen.constant(const mock.Other()),
    ]);

Gen<mock.MockExpr> _guard() => Gen.oneOf([
      _expr(),
      Gen.tuple2(_expr(), _expr()).map((t) => mock.AndGuard(t.$1, t.$2)),
    ]);

Gen<rlt.Predicate> _predicate() => Gen.oneOf([
      Gen.tuple3(_smallInt(), _smallInt(), Gen.boolean()).map((t) => rlt.Range(
          lo: t.$1, hi: t.$2 > t.$1 ? t.$2 : t.$1, inclusiveHi: t.$3)),
      Gen.list(0, 4, _smallInt()).map((vs) => rlt.Membership(values: vs)),
    ]);

Gen<mock.MockKind> _kind() => Gen.oneOf([
      Gen.constant(const mock.IntKind()),
      Gen.constant(const mock.BoolKind()),
      _predicate().map(mock.RefinedInt.new),
    ]);

Gen<rlt.RefinedType?> _maybeAnnotation() => Gen.oneOf([
      Gen.constant(null),
      _predicate().map((p) =>
          rlt.RefinedType.refined(const rlt.KindInt(), p) as rlt.RefinedType?),
    ]);

String _render(RefinementDiagnostic d) => '${d.message}|${d.line}|${d.column}';

const _bridge = mock.MockBridge();

void main() {
  group('properties', () {
    test('call site checking is deterministic and total', () {
      final gen = Gen.tuple3(
        Gen.list(0, 3, _expr()),
        Gen.list(0, 3, _kind()),
        Gen.list(0, 3, _maybeAnnotation()),
      );
      _check(
        'call site determinism',
        checkProperty<
            (List<mock.MockExpr>, List<mock.MockKind>, List<rlt.RefinedType?>)>(
          BigInt.from(3801),
          PbtOptions(numTests: 200, seed: BigInt.from(3801)),
          (rng) => gen.sample(rng),
          (t) {
            List<RefinementDiagnostic> a;
            List<RefinementDiagnostic> b;
            try {
              a = checkCallSiteRefinements(
                  _bridge, 'f', 1, 1, t.$1, t.$2, t.$3, RefinementMode.Strict);
              b = checkCallSiteRefinements(
                  _bridge, 'f', 1, 1, t.$1, t.$2, t.$3, RefinementMode.Strict);
            } catch (_) {
              return false; // never throws
            }
            if (a.length != b.length) return false;
            for (var i = 0; i < a.length; i++) {
              if (_render(a[i]) != _render(b[i])) return false;
            }
            return true;
          },
        ),
      );
    });

    test('lenient diagnostics are a subsequence of strict', () {
      final gen = Gen.tuple3(
        Gen.list(0, 3, _expr()),
        Gen.list(0, 3, _kind()),
        Gen.list(0, 3, _maybeAnnotation()),
      );
      _check(
        'lenient subset of strict',
        checkProperty<
            (List<mock.MockExpr>, List<mock.MockKind>, List<rlt.RefinedType?>)>(
          BigInt.from(3802),
          PbtOptions(numTests: 200, seed: BigInt.from(3802)),
          (rng) => gen.sample(rng),
          (t) {
            final lenient = checkCallSiteRefinements(
                _bridge, 'f', 1, 1, t.$1, t.$2, t.$3, RefinementMode.Lenient);
            final strict = checkCallSiteRefinements(
                _bridge, 'f', 1, 1, t.$1, t.$2, t.$3, RefinementMode.Strict);
            if (lenient.length > strict.length) return false;
            var j = 0;
            for (final d in lenient) {
              var found = false;
              while (j < strict.length) {
                if (_render(strict[j]) == _render(d)) {
                  found = true;
                  j++;
                  break;
                }
                j++;
              }
              if (!found) return false;
            }
            return true;
          },
        ),
      );
    });

    test('unannotated calls are always silent', () {
      final gen = Gen.tuple2(
        Gen.list(0, 3, _expr()),
        Gen.list(0, 3, _kind()),
      );
      _check(
        'unannotated silent',
        checkProperty<(List<mock.MockExpr>, List<mock.MockKind>)>(
          BigInt.from(3803),
          PbtOptions(numTests: 200, seed: BigInt.from(3803)),
          (rng) => gen.sample(rng),
          (t) {
            final n = t.$1.length;
            final anns = List<rlt.RefinedType?>.filled(n, null);
            return checkCallSiteRefinements(_bridge, 'f', 1, 1, t.$1, t.$2,
                        anns, RefinementMode.Lenient)
                    .isEmpty &&
                checkCallSiteRefinements(_bridge, 'f', 1, 1, t.$1, t.$2, anns,
                        RefinementMode.Strict)
                    .isEmpty;
          },
        ),
      );
    });

    test('narrowing branches share shape and scope', () {
      // Both branches carry the same variables in the same order
      // (the loop pushes to both together), and every narrowed
      // variable resolves in the scope.
      final gen =
          Gen.tuple2(_guard(), Gen.list(0, 3, Gen.tuple2(_varName(), _kind())));
      _check(
        'narrowing shape',
        checkProperty<(mock.MockExpr, List<(String, mock.MockKind)>)>(
          BigInt.from(3804),
          PbtOptions(numTests: 200, seed: BigInt.from(3804)),
          (rng) => gen.sample(rng),
          (t) {
            final scope = <String, mock.MockKind>{};
            for (final e in t.$2) {
              scope[e.$1] = e.$2;
            }
            final nb = computeIfNarrowing(_bridge, t.$1, (v) => scope[v]);
            if (nb.trueBranch.length != nb.falseBranch.length) {
              return false;
            }
            for (var i = 0; i < nb.trueBranch.length; i++) {
              if (nb.trueBranch[i].$1 != nb.falseBranch[i].$1) {
                return false;
              }
              if (!scope.containsKey(nb.trueBranch[i].$1)) return false;
            }
            // Deterministic rerun.
            final again = computeIfNarrowing(_bridge, t.$1, (v) => scope[v]);
            if (again.trueBranch.length != nb.trueBranch.length) {
              return false;
            }
            return true;
          },
        ),
      );
    });

    test('per-position verdicts agree with direct checks', () {
      // Each argument's diagnostic presence must match a direct
      // Checker().check on the bridge evidence, mapped by mode.
      final gen = Gen.tuple3(_expr(), _kind(), _predicate());
      _check(
        'verdict agreement',
        checkProperty<(mock.MockExpr, mock.MockKind, rlt.Predicate)>(
          BigInt.from(3805),
          PbtOptions(numTests: 200, seed: BigInt.from(3805)),
          (rng) => gen.sample(rng),
          (t) {
            final ann = rlt.RefinedType.refined(const rlt.KindInt(), t.$3);
            final expected =
                lrc.Checker().check(ann, _bridge.evidenceFor(t.$1, t.$2));
            final lenient = checkCallSiteRefinements(_bridge, 'f', 9, 9, [t.$1],
                [t.$2], [ann], RefinementMode.Lenient);
            final strict = checkCallSiteRefinements(_bridge, 'f', 9, 9, [t.$1],
                [t.$2], [ann], RefinementMode.Strict);
            switch (expected) {
              case lrc.ProvenSafe():
                return lenient.isEmpty && strict.isEmpty;
              case lrc.ProvenUnsafe():
                return lenient.length == 1 &&
                    strict.length == 1 &&
                    lenient[0].line == 9 &&
                    strict[0].column == 9;
              case lrc.Unknown():
                return lenient.isEmpty && strict.length == 1;
            }
          },
        ),
      );
    });
  });
}
