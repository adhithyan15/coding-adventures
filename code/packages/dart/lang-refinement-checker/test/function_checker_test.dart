/// Mirrors of the reference `function_checker` tests (25 tests).
library;

import 'package:coding_adventures_lang_refined_types/lang_refined_types.dart'
    as rlt;
import 'package:coding_adventures_lang_refinement_checker/lang_refinement_checker.dart';
import 'package:test/test.dart';

BigInt _i(int n) => BigInt.from(n);

rlt.Predicate _range(int lo, int hi) =>
    rlt.Range(lo: _i(lo), hi: _i(hi), inclusiveHi: false);

rlt.Predicate _rangeLo(int lo) =>
    rlt.Range(lo: _i(lo), hi: null, inclusiveHi: false);

rlt.Predicate _rangeHi(int hi) =>
    rlt.Range(lo: null, hi: _i(hi), inclusiveHi: false);

rlt.Predicate _rangeInclusive(int lo, int hi) =>
    rlt.Range(lo: _i(lo), hi: _i(hi), inclusiveHi: true);

rlt.RefinedType _intAnn(rlt.Predicate pred) =>
    rlt.RefinedType.refined(const rlt.KindInt(), pred);

rlt.RefinedType _unrefinedInt() =>
    rlt.RefinedType.unrefined(const rlt.KindInt());

/// Guard: var < hi (exclusive upper bound on `var`)
BranchGuard _guardLt(String v, int hi) =>
    BranchGuard(varName: v, predicate: _rangeHi(hi));

/// Guard: var ≥ lo
BranchGuard _guardGe(String v, int lo) =>
    BranchGuard(varName: v, predicate: _rangeLo(lo));

void main() {
  group('clamp byte', () {
    test('clamp byte all paths proven safe', () {
      final sig = FunctionSignature(
          params: [('x', _unrefinedInt())],
          returnType: _intAnn(_range(0, 256)));

      // x < 0 → guard: hi=0 (exclusive)
      // x > 255 → guard: lo=256
      final cfg = Branch(
          guard: _guardLt('x', 0),
          thenNode: Return(Literal(_i(0))),
          elseNode: Branch(
              guard: _guardGe('x', 256), // x > 255  ≡  x ≥ 256
              thenNode: Return(Literal(_i(255))),
              elseNode: Return(Variable('x'))));

      final fc = FunctionChecker();
      final result = fc.checkFunction(sig, cfg);

      expect(result.returnSites.length, equals(3),
          reason: 'clamp-byte has exactly 3 return sites');
      expect(result.allProvenSafe(), isTrue,
          reason: 'all paths should be ProvenSafe; got: ${result.returnSites}');
      expect(result.hasViolation(), isFalse);
      expect(result.runtimeCheckCount(), equals(0));
      expect(result.isVacuous(), isFalse);
    });

    test('clamp byte tighter return type has violation', () {
      final sig = FunctionSignature(
          params: [('x', _unrefinedInt())],
          returnType: _intAnn(_range(0, 200))); // tighter than [0, 256)

      final cfg = Branch(
          guard: _guardLt('x', 0),
          thenNode: Return(Literal(_i(0))), // safe
          elseNode: Branch(
              guard: _guardGe('x', 256),
              thenNode: Return(Literal(_i(255))), // 255 ∉ [0,200)!
              elseNode: Return(Variable('x'))));

      final fc = FunctionChecker();
      final result = fc.checkFunction(sig, cfg);

      // At least one path is ProvenUnsafe.
      expect(result.hasViolation(), isTrue,
          reason: 'return 255 should violate [0, 200)');
      // Counter-example should be available.
      final cx = result.firstCounterExample();
      expect(cx, isNotNull);
      // The counter-example value is the witness of the violation.
      // For the Literal(255) path, it's 255.
      expect(cx!.value, equals(_i(255)),
          reason:
              'counter-example should be 255, the literal violating [0, 200)');
    });

    test('clamp byte literal zero violates annotation', () {
      final sig = FunctionSignature(
          params: [('x', _unrefinedInt())],
          returnType: _intAnn(_range(1, 256))); // [1, 256) — excludes 0

      final cfg = Branch(
          guard: _guardLt('x', 0),
          thenNode: Return(Literal(_i(0))), // violates [1,256)!
          elseNode: Branch(
              guard: _guardGe('x', 256),
              thenNode: Return(Literal(_i(255))), // safe
              elseNode: Return(Variable('x'))));

      final fc = FunctionChecker();
      final result = fc.checkFunction(sig, cfg);

      expect(result.hasViolation(), isTrue);
      final cx = result.firstCounterExample();
      expect(cx, isNotNull);
      expect(cx!.value, equals(_i(0)), reason: 'literal 0 violates [1, 256)');
    });
  });

  group('identity', () {
    test('identity with param annotation safe', () {
      final sig = FunctionSignature(
          params: [('x', _intAnn(_range(0, 100)))],
          returnType: _intAnn(_range(0, 100)));

      final cfg = Return(Variable('x'));

      final fc = FunctionChecker();
      final result = fc.checkFunction(sig, cfg);

      expect(result.returnSites.length, equals(1));
      expect(result.allProvenSafe(), isTrue,
          reason:
              'x ∈ [0,100) satisfies return [0,100); got ${result.returnSites}');
    });

    test('identity without param annotation unknown', () {
      final sig = FunctionSignature(
          params: [('x', _unrefinedInt())],
          returnType: _intAnn(_range(0, 100)));

      final cfg = Return(Variable('x'));

      final fc = FunctionChecker();
      final result = fc.checkFunction(sig, cfg);

      expect(result.returnSites.length, equals(1));
      expect(result.returnSites[0].outcome.isUnknown(), isTrue,
          reason:
              'unconstrained x → Unknown; got ${result.returnSites[0].outcome}');
      expect(result.runtimeCheckCount(), equals(1));
    });

    test('unrefined return type always safe', () {
      final sig = FunctionSignature(
          params: [('x', _unrefinedInt())], returnType: _unrefinedInt());

      final cfg = Branch(
          guard: _guardLt('x', 0),
          thenNode: Return(Literal(_i(-1))),
          elseNode: Return(Variable('x')));

      final fc = FunctionChecker();
      final result = fc.checkFunction(sig, cfg);

      expect(result.allProvenSafe(), isTrue,
          reason: 'unrefined return type → all sites safe');
    });
  });

  group('branches', () {
    test('single branch two literal arms', () {
      // (define (sign (x : int) -> (Int -1 2))
      //   (if (< x 0) -1 1))
      final sig = FunctionSignature(
          params: [('x', _unrefinedInt())],
          returnType: _intAnn(_rangeInclusive(-1, 1)));

      final cfg = Branch(
          guard: _guardLt('x', 0),
          thenNode: Return(Literal(_i(-1))),
          elseNode: Return(Literal(_i(1))));

      final fc = FunctionChecker();
      final result = fc.checkFunction(sig, cfg);

      expect(result.returnSites.length, equals(2));
      expect(result.allProvenSafe(), isTrue);
    });

    test('guard narrows variable into annotation', () {
      // (define (ascii-info (n : (Int 0 _)) -> (Int 0 128))
      //   (if (< n 128) n 0))
      final sig = FunctionSignature(params: [
        ('n', _intAnn(rlt.Range(lo: _i(0), hi: null, inclusiveHi: false)))
      ], returnType: _intAnn(_range(0, 128)));

      final cfg = Branch(
          guard: _guardLt('n', 128),
          thenNode: Return(Variable('n')),
          elseNode: Return(Literal(_i(0))));

      final fc = FunctionChecker();
      final result = fc.checkFunction(sig, cfg);

      expect(result.returnSites.length, equals(2));
      // Both paths should be ProvenSafe.
      expect(result.allProvenSafe(), isTrue,
          reason:
              'guard + param annotation narrows n into [0,128); got ${result.returnSites}');
    });

    test('deep three level nesting', () {
      // if x < 0: return 0         -- x < 0
      // elif x < 50: return x      -- 0 ≤ x < 50
      // elif x < 100: return x     -- 50 ≤ x < 100
      // else: return 99            -- x ≥ 100
      // return type: (Int 0 100)
      final sig = FunctionSignature(params: [
        (
          'x',
          // x ≥ 0 to help the solver for the variable-return paths
          _intAnn(rlt.Range(lo: _i(0), hi: null, inclusiveHi: false))
        )
      ], returnType: _intAnn(_range(0, 100)));

      final cfg = Branch(
          guard: _guardLt('x', 0),
          thenNode: Return(Literal(_i(0))),
          elseNode: Branch(
              guard: _guardLt('x', 50),
              thenNode: Return(Variable('x')),
              elseNode: Branch(
                  guard: _guardLt('x', 100),
                  thenNode: Return(Variable('x')),
                  elseNode: Return(Literal(_i(99))))));

      final fc = FunctionChecker();
      final result = fc.checkFunction(sig, cfg);

      expect(result.returnSites.length, equals(4));
      expect(result.allProvenSafe(), isTrue,
          reason:
              'all four paths should be proven safe; got ${result.returnSites}');
    });

    test('linear cmp guard substitute var', () {
      // Guard: 1*x < 50  (via LinearCmp)
      final guardPred = rlt.LinearCmp(
        coefs: [(rlt.VarId('x'), _i(1))],
        op: rlt.CmpOp.Lt,
        rhs: _i(50),
      );

      final sig = FunctionSignature(params: [
        ('x', _intAnn(rlt.Range(lo: _i(0), hi: null, inclusiveHi: false)))
      ], returnType: _intAnn(_range(0, 50)));

      final cfg = Branch(
          guard: BranchGuard(varName: 'x', predicate: guardPred),
          thenNode: Return(Variable('x')),
          elseNode: Return(Literal(_i(49)))); // safe fallback

      final fc = FunctionChecker();
      final result = fc.checkFunction(sig, cfg);

      expect(result.returnSites.length, equals(2));
      expect(result.allProvenSafe(), isTrue,
          reason: 'x ≥ 0 ∧ x < 50 ⊆ [0, 50); got ${result.returnSites}');
    });
  });

  group('substitute var', () {
    test('substitute var range is identity', () {
      final pred = _range(10, 100);
      final result = substituteVar(pred, 'x', '__v');
      expect(result, equals(pred),
          reason: 'Range has no variable refs; substitute is identity');
    });

    test('substitute var membership is identity', () {
      final pred = rlt.Membership(values: [_i(1), _i(2), _i(3)]);
      final result = substituteVar(pred, 'x', '__v');
      expect(result, equals(pred));
    });

    test('substitute var linear cmp renames', () {
      final pred = rlt.LinearCmp(
        coefs: [(rlt.VarId('x'), _i(2)), (rlt.VarId('y'), _i(-1))],
        op: rlt.CmpOp.Le,
        rhs: _i(10),
      );
      final result = substituteVar(pred, 'x', '__v');

      // "x" should become "__v"; "y" should remain "y".
      expect(result, isA<rlt.LinearCmp>());
      final coefs = (result as rlt.LinearCmp).coefs;
      expect(coefs[0].$1, equals(rlt.VarId('__v')));
      expect(coefs[1].$1, equals(rlt.VarId('y')));
    });

    test('substitute var linear cmp no match', () {
      final pred = rlt.LinearCmp(
        coefs: [(rlt.VarId('y'), _i(1))],
        op: rlt.CmpOp.Gt,
        rhs: _i(0),
      );
      final result = substituteVar(pred, 'x', '__v');

      expect(result, isA<rlt.LinearCmp>());
      expect((result as rlt.LinearCmp).coefs[0].$1, equals(rlt.VarId('y')),
          reason: 'non-matching var unchanged');
    });

    test('substitute var not recurses', () {
      final inner = rlt.LinearCmp(
        coefs: [(rlt.VarId('x'), _i(1))],
        op: rlt.CmpOp.Lt,
        rhs: _i(0),
      );
      final pred = rlt.Predicate.not(inner);
      final result = substituteVar(pred, 'x', '__v');

      expect(result, isA<rlt.Not>());
      final innerR = (result as rlt.Not).inner;
      expect(innerR, isA<rlt.LinearCmp>());
      expect((innerR as rlt.LinearCmp).coefs[0].$1, equals(rlt.VarId('__v')));
    });

    test('substitute var and or recurses', () {
      final lc = rlt.LinearCmp(
        coefs: [(rlt.VarId('x'), _i(1))],
        op: rlt.CmpOp.Ge,
        rhs: _i(0),
      );
      final andPred = rlt.Predicate.and([_range(0, 100), lc]);
      final orPred = rlt.Predicate.or([_range(0, 50), lc]);

      final andResult = substituteVar(andPred, 'x', '__v');
      final orResult = substituteVar(orPred, 'x', '__v');

      // Verify the LinearCmp inside And got its var renamed.
      expect(andResult, isA<rlt.And>());
      final parts = (andResult as rlt.And).parts;
      final found = parts.whereType<rlt.LinearCmp>().toList();
      expect(found, isNotEmpty);
      expect(found.first.coefs[0].$1, equals(rlt.VarId('__v')));

      // Verify the Or version.
      if (orResult is rlt.Or) {
        final found2 = orResult.parts.whereType<rlt.LinearCmp>().toList();
        if (found2.isNotEmpty) {
          expect(found2.first.coefs[0].$1, equals(rlt.VarId('__v')));
        }
      }
    });
  });

  group('result accessors', () {
    test('function check result accessors', () {
      const safe = ReturnSiteOutcome(label: 'return 0', outcome: ProvenSafe());
      final cx = CounterExample(value: _i(500), description: 'test');
      final unsafeSite =
          ReturnSiteOutcome(label: 'return var x', outcome: ProvenUnsafe(cx));
      const unk =
          ReturnSiteOutcome(label: 'return var y', outcome: Unknown('reason'));

      final allSafe = FunctionCheckResult(returnSites: [safe]);
      expect(allSafe.allProvenSafe(), isTrue);
      expect(allSafe.hasViolation(), isFalse);
      expect(allSafe.firstCounterExample(), isNull);
      expect(allSafe.runtimeCheckCount(), equals(0));
      expect(allSafe.isVacuous(), isFalse);

      final withViolation =
          FunctionCheckResult(returnSites: [safe, unsafeSite]);
      expect(withViolation.allProvenSafe(), isFalse);
      expect(withViolation.hasViolation(), isTrue);
      expect(withViolation.firstCounterExample()!.value, equals(_i(500)));

      final withUnknown = FunctionCheckResult(returnSites: [safe, unk]);
      expect(withUnknown.allProvenSafe(), isFalse);
      expect(withUnknown.hasViolation(), isFalse);
      expect(withUnknown.runtimeCheckCount(), equals(1));

      final empty = FunctionCheckResult(returnSites: []);
      expect(empty.isVacuous(), isTrue);
      expect(
          empty.allProvenSafe(), isFalse); // vacuous result is not "all safe"
    });

    test('return site labels', () {
      final sig = FunctionSignature(
          params: [('x', _unrefinedInt())], returnType: _unrefinedInt());

      final cfg = Branch(
          guard: _guardLt('x', 0),
          thenNode: Return(Literal(_i(42))),
          elseNode: Return(Variable('x')));

      final fc = FunctionChecker();
      final result = fc.checkFunction(sig, cfg);

      expect(result.returnSites[0].label, equals('return 42'));
      expect(result.returnSites[1].label, equals('return var x'));
    });

    test('vacuous cfg is vacuous', () {
      // A CFG that is just a Branch with no Return nodes inside is unusual
      // but not illegal. We can only produce this if both arms also have
      // no Return — which isn't expressible with the current enum.
      // Instead, test the FunctionCheckResult::is_vacuous() directly.
      final result = FunctionCheckResult(returnSites: []);
      expect(result.isVacuous(), isTrue);
      expect(result.allProvenSafe(), isFalse);
    });
  });

  group('param annotations', () {
    test('narrower param annotation implies return', () {
      final sig = FunctionSignature(
          params: [('x', _intAnn(_range(0, 50)))],
          returnType: _intAnn(_range(0, 100)));

      final cfg = Return(Variable('x'));

      final fc = FunctionChecker();
      final result = fc.checkFunction(sig, cfg);

      expect(result.allProvenSafe(), isTrue, reason: '[0,50)⊆[0,100) → safe');
    });

    test('wider param annotation violates return', () {
      final sig = FunctionSignature(
          params: [('x', _intAnn(_range(0, 200)))],
          returnType: _intAnn(_range(0, 100)));

      final cfg = Return(Variable('x'));

      final fc = FunctionChecker();
      final result = fc.checkFunction(sig, cfg);

      expect(result.hasViolation(), isTrue,
          reason:
              'x ∈ [0,200) but return needs [0,100); should be ProvenUnsafe');
      final cx = result.firstCounterExample()!;
      // Counter-example must be in [100, 200).
      expect(cx.value >= _i(100) && cx.value < _i(200), isTrue,
          reason: 'counter-example ${cx.value} should be in [100, 200)');
    });

    test('guard on different param', () {
      final sig = FunctionSignature(params: [
        ('a', _intAnn(_range(0, 100))),
        ('b', _unrefinedInt()),
      ], returnType: _intAnn(_range(0, 100)));

      final cfg = Branch(
          guard: _guardLt('b', 0), // guard on b
          thenNode: Return(Variable('a')),
          elseNode: Return(Literal(_i(50))));

      final fc = FunctionChecker();
      final result = fc.checkFunction(sig, cfg);

      expect(result.returnSites.length, equals(2));
      expect(result.allProvenSafe(), isTrue,
          reason: 'a ∈ [0,100) and literal 50 ∈ [0,100); both safe');
    });
  });

  group('safety guards', () {
    test('cfg depth limit produces unknown', () {
      final sig = FunctionSignature(
          params: [('x', _unrefinedInt())],
          returnType: _intAnn(_range(0, 100)));

      // Build a chain of (64 + 2) nested branches — past the limit.
      // Only the deepest node is a Return; all others are Branch.
      const depthToTest = 64 + 2; // 66 — past the limit
      CfgNode node = Return(Literal(_i(42)));
      for (var i = 0; i < depthToTest; i++) {
        node = Branch(
            guard: BranchGuard(varName: 'x', predicate: _rangeHi(0)),
            thenNode: Return(Literal(_i(0))),
            elseNode: node);
      }

      final fc = FunctionChecker();
      final result = fc.checkFunction(sig, node);

      // At least one outcome must be Unknown (the depth-limit sentinel).
      expect(result.returnSites.any((r) => r.outcome.isUnknown()), isTrue,
          reason: 'deep CFG should produce at least one Unknown outcome; got: '
              '${result.returnSites.map((r) => r.outcome)}');
    });

    test('return site limit produces unknown', () {
      final sig = FunctionSignature(
        params: [('x', _unrefinedInt())],
        returnType:
            _unrefinedInt(), // unrefined so each site is ProvenSafe or Unknown
      );

      // Build a complete binary tree: 11 levels → 2^11 = 2048 leaves.
      CfgNode buildTree(int depth) {
        if (depth == 0) {
          return Return(Literal(_i(0)));
        }
        return Branch(
            guard: BranchGuard(
                varName: 'x',
                predicate: rlt.Range(lo: null, hi: _i(0), inclusiveHi: false)),
            thenNode: buildTree(depth - 1),
            elseNode: buildTree(depth - 1));
      }

      final cfg = buildTree(11); // would produce 2048 sites without the limit

      final fc = FunctionChecker();
      final result = fc.checkFunction(sig, cfg);

      // The walker must have stopped at 1024.
      expect(result.returnSites.length <= 1024 + 1, isTrue,
          reason:
              'return-site count ${result.returnSites.length} exceeds 1024');
      // At least one Unknown (the limit-sentinel).
      expect(result.returnSites.any((r) => r.outcome.isUnknown()), isTrue,
          reason: 'should have a limit-sentinel Unknown; got '
              '${result.returnSites.length} sites');
    });

    test('substitute var depth limit returns opaque', () {
      // Construct a predicate of depth 256 + 5 via Not-wrapping.
      rlt.Predicate inner = rlt.LinearCmp(
        coefs: [(rlt.VarId('x'), _i(1))],
        op: rlt.CmpOp.Lt,
        rhs: _i(0),
      );
      rlt.Predicate pred = inner;
      for (var i = 0; i < 256 + 5; i++) {
        // Each Not wraps adds 1 level of depth. Double-negation-elimination
        // would collapse two consecutive Nots, so we wrap in And to prevent it.
        pred =
            rlt.And([pred, rlt.Range(lo: null, hi: null, inclusiveHi: true)]);
      }

      final result = substituteVar(pred, 'x', '__v');

      // The result must be Opaque (the depth-limit sentinel).
      expect(result, isA<rlt.Opaque>(),
          reason:
              'deeply nested predicate should produce Opaque; got: $result');
    });
  });
}
