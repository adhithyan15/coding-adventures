/// Mirrors of the reference top-level checker tests (22 tests).
library;

import 'package:coding_adventures_lang_refined_types/lang_refined_types.dart'
    as rlt;
import 'package:coding_adventures_lang_refinement_checker/lang_refinement_checker.dart';
import 'package:test/test.dart';

BigInt _i(int n) => BigInt.from(n);

rlt.Predicate _range(int lo, int hi) =>
    rlt.Range(lo: _i(lo), hi: _i(hi), inclusiveHi: false);

rlt.Predicate _rangeInclusive(int lo, int hi) =>
    rlt.Range(lo: _i(lo), hi: _i(hi), inclusiveHi: true);

rlt.Predicate _membership(List<int> values) =>
    rlt.Membership(values: [for (final v in values) _i(v)]);

rlt.RefinedType _intAnnotation(rlt.Predicate pred) =>
    rlt.RefinedType.refined(const rlt.KindInt(), pred);

rlt.RefinedType _u8Annotation(rlt.Predicate pred) =>
    rlt.RefinedType.refined(const rlt.KindU8(), pred);

rlt.RefinedType _unrefinedInt() =>
    rlt.RefinedType.unrefined(const rlt.KindInt());

void main() {
  group('unrefined annotation', () {
    test('unrefined annotation is always safe', () {
      final ck = Checker();
      final ann = _unrefinedInt();

      expect(ck.check(ann, Concrete(_i(42))).isSafe(), isTrue);
      expect(ck.check(ann, const Unconstrained()).isSafe(), isTrue);
      expect(ck.check(ann, Predicated([])).isSafe(), isTrue);
    });
  });

  group('concrete range', () {
    test('concrete in range is safe', () {
      final ck = Checker();
      final ann = _intAnnotation(_range(1, 256));

      expect(ck.check(ann, Concrete(_i(1))).isSafe(), isTrue);
      expect(ck.check(ann, Concrete(_i(128))).isSafe(), isTrue);
      expect(ck.check(ann, Concrete(_i(255))).isSafe(), isTrue);
    });

    test('concrete below lo is unsafe', () {
      final ck = Checker();
      final ann = _intAnnotation(_range(1, 256));

      final out = ck.check(ann, Concrete(_i(0)));
      expect(out.isUnsafe(), isTrue);
      expect(out.counterExample()?.value, equals(_i(0)));
    });

    test('concrete at exclusive hi is unsafe', () {
      final ck = Checker();
      final ann = _intAnnotation(_range(0, 128)); // [0, 128) exclusive

      final out = ck.check(ann, Concrete(_i(128)));
      expect(out.isUnsafe(), isTrue);
    });

    test('concrete at inclusive hi is safe', () {
      final ck = Checker();
      final ann = _intAnnotation(_rangeInclusive(0, 128)); // [0, 128] inclusive

      expect(ck.check(ann, Concrete(_i(128))).isSafe(), isTrue);
    });

    test('concrete above hi is unsafe', () {
      final ck = Checker();
      final ann = _intAnnotation(_range(1, 256));

      final out = ck.check(ann, Concrete(_i(500)));
      expect(out.isUnsafe(), isTrue, reason: '500 should be outside [1, 256)');
      expect(out.counterExample()!.value, equals(_i(500)));
    });
  });

  group('concrete membership', () {
    test('concrete member of set is safe', () {
      final ck = Checker();
      final ann = _intAnnotation(_membership([1, 2, 3, 4]));

      for (final v in [1, 2, 3, 4]) {
        expect(ck.check(ann, Concrete(_i(v))).isSafe(), isTrue, reason: 'v=$v');
      }
    });

    test('concrete not member is unsafe', () {
      final ck = Checker();
      final ann = _intAnnotation(_membership([1, 2, 3]));

      final out = ck.check(ann, Concrete(_i(5)));
      expect(out.isUnsafe(), isTrue);
      expect(out.counterExample()!.value, equals(_i(5)));
    });
  });

  group('concrete connectives', () {
    test('concrete and predicate', () {
      final ck = Checker();
      final pred = rlt.Predicate.and([_range(0, 100), _range(50, 200)]);
      final ann = _intAnnotation(pred);

      // Intersection is [50, 100).
      expect(ck.check(ann, Concrete(_i(50))).isSafe(), isTrue);
      expect(ck.check(ann, Concrete(_i(99))).isSafe(), isTrue);
      expect(ck.check(ann, Concrete(_i(49))).isUnsafe(), isTrue);
      expect(ck.check(ann, Concrete(_i(100))).isUnsafe(), isTrue);
    });

    test('concrete or predicate', () {
      final ck = Checker();
      final pred = rlt.Predicate.or([_range(0, 10), _range(90, 100)]);
      final ann = _intAnnotation(pred);

      expect(ck.check(ann, Concrete(_i(5))).isSafe(), isTrue);
      expect(ck.check(ann, Concrete(_i(95))).isSafe(), isTrue);
      expect(ck.check(ann, Concrete(_i(50))).isUnsafe(), isTrue);
    });

    test('concrete not predicate', () {
      final ck = Checker();
      final pred = rlt.Predicate.not(_membership([0, 1, 2]));
      final ann = _intAnnotation(pred);

      // Not in {0,1,2} → values 3+ are safe; 0,1,2 are unsafe.
      expect(ck.check(ann, Concrete(_i(3))).isSafe(), isTrue);
      expect(ck.check(ann, Concrete(_i(0))).isUnsafe(), isTrue);
      expect(ck.check(ann, Concrete(_i(1))).isUnsafe(), isTrue);
    });
  });

  group('unconstrained evidence', () {
    test('unconstrained is always unknown', () {
      final ck = Checker();
      final ann = _intAnnotation(_range(0, 128));
      expect(ck.check(ann, const Unconstrained()).isUnknown(), isTrue);
    });
  });

  group('predicated evidence', () {
    test('predicated evidence implies annotation is safe', () {
      final ck = Checker();

      // Evidence: x ∈ [0, 50).  Annotation: x ∈ [0, 100).
      // [0, 50) ⊆ [0, 100) → proven safe.
      final evidence = [_range(0, 50)];
      final ann = _intAnnotation(_range(0, 100));

      final out = ck.check(ann, Predicated(evidence));
      expect(out.isSafe(), isTrue, reason: 'expected ProvenSafe, got $out');
    });

    test('predicated evidence with violation is unsafe', () {
      final ck = Checker();

      // Evidence: x ∈ [0, 200).  Annotation: x ∈ [0, 100).
      // Values in [100, 200) are in evidence but violate annotation.
      final evidence = [_range(0, 200)];
      final ann = _intAnnotation(_range(0, 100));

      final out = ck.check(ann, Predicated(evidence));
      expect(out.isUnsafe(), isTrue, reason: 'expected ProvenUnsafe, got $out');
      // Counter-example must be outside annotation range.
      final cx = out.counterExample()!;
      expect(cx.value >= _i(100) && cx.value < _i(200), isTrue,
          reason: 'counter-example ${cx.value} should be in [100, 200)');
    });

    test('predicated evidence guard narrows safely', () {
      final ck = Checker();

      // Simulate: `if (< n 128) (ascii-info n) ...`
      // Evidence (inside then-branch): n ∈ [0, ∞) AND n < 128
      // Annotation: n ∈ [0, 128)
      final evidence = [
        rlt.Range(lo: _i(0), hi: null, inclusiveHi: false), // n ≥ 0
        rlt.Range(lo: null, hi: _i(128), inclusiveHi: false), // n < 128
      ];
      final ann = _intAnnotation(_range(0, 128));

      final out = ck.check(ann, Predicated(evidence));
      expect(out.isSafe(), isTrue,
          reason: 'guard narrowing should yield ProvenSafe; got $out');
    });
  });

  group('unsupported kind', () {
    test('float kind is unknown', () {
      final ck = Checker();
      final ann = rlt.RefinedType.refined(
        const rlt.KindFloat(),
        rlt.Range(lo: _i(0), hi: _i(1), inclusiveHi: true),
      );
      expect(ck.check(ann, Concrete(_i(0))).isUnknown(), isTrue);
    });

    test('str kind is unknown', () {
      final ck = Checker();
      final ann =
          rlt.RefinedType.refined(const rlt.KindStr(), _membership([0, 1]));
      expect(ck.check(ann, Concrete(_i(0))).isUnknown(), isTrue);
    });
  });

  group('u8 bounded kind', () {
    test('u8 annotation with range', () {
      final ck = Checker();
      // U8 ∈ [0, 255]; annotation further restricts to [0, 128)
      final ann = _u8Annotation(_range(0, 128));

      expect(ck.check(ann, Concrete(_i(0))).isSafe(), isTrue);
      expect(ck.check(ann, Concrete(_i(127))).isSafe(), isTrue);
      expect(ck.check(ann, Concrete(_i(128))).isUnsafe(), isTrue);
    });
  });

  group('linear cmp evaluation', () {
    test('linear cmp concrete single var', () {
      final ck = Checker();
      // 2 * x ≤ 10  →  x ≤ 5 (annotation in LinearCmp form)
      final pred = rlt.LinearCmp(
        coefs: [(rlt.VarId('__v'), _i(2))],
        op: rlt.CmpOp.Le,
        rhs: _i(10),
      );
      final ann = _intAnnotation(pred);

      expect(ck.check(ann, Concrete(_i(5))).isSafe(), isTrue); // 2*5=10 ≤ 10 ✓
      expect(
          ck.check(ann, Concrete(_i(6))).isUnsafe(), isTrue); // 2*6=12 > 10 ✗
    });
  });

  group('obligation batch', () {
    test('obligation check all batch', () {
      final obligations = [
        Obligation(
            label: 'ascii-index',
            annotation: _intAnnotation(_range(0, 128)),
            evidence: Concrete(_i(64))),
        Obligation(
            label: 'out-of-range',
            annotation: _intAnnotation(_range(0, 128)),
            evidence: Concrete(_i(200))),
        Obligation(
            label: 'read-int',
            annotation: _intAnnotation(_range(0, 128)),
            evidence: const Unconstrained()),
      ];

      final results = checkAll(obligations);
      expect(results.length, equals(3));
      expect(results[0].$1, equals('ascii-index'));
      expect(results[0].$2.isSafe(), isTrue,
          reason: 'ascii-index(64) should be safe');
      expect(results[1].$2.isUnsafe(), isTrue,
          reason: 'ascii-index(200) should be unsafe');
      expect(results[2].$2.isUnknown(), isTrue,
          reason: 'unconstrained should be unknown');
    });
  });

  group('opaque predicate', () {
    test('opaque predicate is unknown', () {
      final ck = Checker();
      final pred = rlt.Opaque(display: 'custom-invariant');
      final ann = _intAnnotation(pred);

      // Opaque predicate → solver can't help → Unknown regardless of evidence.
      expect(ck.check(ann, Concrete(_i(42))).isUnknown(), isTrue);
      expect(ck.check(ann, const Unconstrained()).isUnknown(), isTrue);
    });
  });

  group('check outcome accessors', () {
    test('check outcome accessors', () {
      const safe = ProvenSafe();
      expect(safe.isSafe(), isTrue);
      expect(safe.isUnsafe(), isFalse);
      expect(safe.isUnknown(), isFalse);
      expect(safe.counterExample(), isNull);

      final cx = CounterExample(value: _i(500), description: 'test');
      final unsafeOut = ProvenUnsafe(cx);
      expect(unsafeOut.isSafe(), isFalse);
      expect(unsafeOut.isUnsafe(), isTrue);
      expect(unsafeOut.isUnknown(), isFalse);
      expect(unsafeOut.counterExample(), equals(cx));

      const unk = Unknown('reason');
      expect(unk.isSafe(), isFalse);
      expect(unk.isUnsafe(), isFalse);
      expect(unk.isUnknown(), isTrue);
      expect(unk.counterExample(), isNull);
    });
  });
}
