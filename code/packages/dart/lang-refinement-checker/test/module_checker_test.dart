/// Mirrors of the reference `module_checker` tests (21 tests).
library;

import 'package:coding_adventures_lang_refined_types/lang_refined_types.dart'
    as rlt;
import 'package:coding_adventures_lang_refinement_checker/lang_refinement_checker.dart';
import 'package:test/test.dart';

BigInt _i(int n) => BigInt.from(n);

rlt.Predicate _range(int lo, int hi) =>
    rlt.Range(lo: _i(lo), hi: _i(hi), inclusiveHi: false);

rlt.RefinedType _intAnnotation(rlt.Predicate pred) =>
    rlt.RefinedType.refined(const rlt.KindInt(), pred);

rlt.RefinedType _unrefined() => rlt.RefinedType.unrefined(const rlt.KindInt());

/// Build a scope with `decode : (Int 0 128) -> unrefined`.
ModuleScope _decodeScope() {
  final scope = ModuleScope();
  scope.register(
      'decode',
      FunctionSignature(
          params: [('codepoint', _intAnnotation(_range(0, 128)))],
          returnType: _unrefined()));
  return scope;
}

void main() {
  group('primary acceptance', () {
    test('latin1 decode call proven safe by guard', () {
      final latin1Sig = FunctionSignature(
          params: [('cp', _intAnnotation(_range(0, 256)))],
          returnType: _unrefined());

      final cfg = ModuleBranch(
          guard: BranchGuard(
              varName: 'cp',
              // (< cp 128) ≡ cp ∈ (-∞, 128)
              predicate: rlt.Range(lo: null, hi: _i(128), inclusiveHi: false)),
          // then: (decode cp) — cp narrowed to [0, 128)
          thenNode: ModuleCall(
              callee: 'decode',
              args: [VariableArg('cp')],
              next: ModuleReturn(Variable('cp'))),
          // else: (latin1-fallback cp) — not in scope → skipped
          elseNode: ModuleCall(
              callee: 'latin1-fallback',
              args: [VariableArg('cp')],
              next: ModuleReturn(Variable('cp'))));

      final checker = ModuleChecker(_decodeScope());
      final result = checker.checkFunction(latin1Sig, cfg);

      // Only decode call site is recorded (latin1-fallback is not in scope).
      expect(result.callSites.length, equals(1),
          reason: 'only decode call site recorded');
      final site = result.callSites[0];
      expect(site.callee, equals('decode'));
      expect(site.paramIndex, equals(0));
      expect(site.outcome.isSafe(), isTrue,
          reason:
              'decode call should be ProvenSafe by the cp < 128 guard; got ${site.outcome}');
      // The call-site check is the point of 23-F.
      expect(result.allCallSitesProvenSafe(), isTrue);
    });

    test('call without guard is proven unsafe', () {
      final callerSig = FunctionSignature(
          params: [('cp', _intAnnotation(_range(0, 256)))],
          returnType: _unrefined());

      // Direct call without narrowing — cp ∈ [0, 256) ⊄ [0, 128)
      final cfg = ModuleCall(
          callee: 'decode',
          args: [VariableArg('cp')],
          next: ModuleReturn(Variable('cp')));

      final checker = ModuleChecker(_decodeScope());
      final result = checker.checkFunction(callerSig, cfg);

      expect(result.callSites.length, equals(1));
      expect(result.callSites[0].outcome.isUnsafe(), isTrue,
          reason:
              "cp ∈ [0,256) can violate decode's [0,128) — expected ProvenUnsafe; got ${result.callSites[0].outcome}");
    });
  });

  group('literal arguments', () {
    test('literal arg in range is safe', () {
      final callerSig = FunctionSignature(params: [], returnType: _unrefined());
      final cfg = ModuleCall(
          callee: 'decode',
          args: [LiteralArg(_i(64))], // 64 ∈ [0, 128) ✓
          next: ModuleReturn(Literal(_i(0))));

      final checker = ModuleChecker(_decodeScope());
      final result = checker.checkFunction(callerSig, cfg);

      expect(result.callSites.length, equals(1));
      expect(result.callSites[0].outcome.isSafe(), isTrue);
    });

    test('literal arg out of range is unsafe', () {
      final callerSig = FunctionSignature(params: [], returnType: _unrefined());
      final cfg = ModuleCall(
          callee: 'decode',
          args: [LiteralArg(_i(200))], // 200 ∉ [0, 128) ✗
          next: ModuleReturn(Literal(_i(0))));

      final checker = ModuleChecker(_decodeScope());
      final result = checker.checkFunction(callerSig, cfg);

      expect(result.callSites.length, equals(1));
      expect(result.callSites[0].outcome.isUnsafe(), isTrue);
      expect(
          result.callSites[0].outcome.counterExample()?.value, equals(_i(200)));
    });
  });

  group('opt out', () {
    test('unregistered callee is skipped', () {
      final callerSig = FunctionSignature(
          params: [('x', _intAnnotation(_range(0, 1000)))],
          returnType: _unrefined());
      final cfg = ModuleCall(
          callee: 'latin1-fallback', // not in scope
          args: [VariableArg('x')],
          next: ModuleReturn(Literal(_i(0))));

      final checker = ModuleChecker(ModuleScope()); // empty scope
      final result = checker.checkFunction(callerSig, cfg);

      expect(result.callSites.isEmpty, isTrue,
          reason: 'unregistered callee should produce no call-site outcomes');
    });
  });

  group('unconstrained variable', () {
    test('unconstrained variable arg is unknown', () {
      final callerSig = FunctionSignature(
          params: [], // "y" has no annotation in the caller sig
          returnType: _unrefined());
      final cfg = ModuleCall(
          callee: 'decode',
          args: [VariableArg('y')], // y has no predicates
          next: ModuleReturn(Literal(_i(0))));

      final checker = ModuleChecker(_decodeScope());
      final result = checker.checkFunction(callerSig, cfg);

      expect(result.callSites.length, equals(1));
      expect(result.callSites[0].outcome.isUnknown(), isTrue);
    });
  });

  group('multiple parameters', () {
    ModuleScope clampScope() {
      final scope = ModuleScope();
      scope.register(
          'clamp',
          FunctionSignature(params: [
            ('lo', _intAnnotation(_range(0, 100))),
            ('hi', _intAnnotation(_range(50, 200))),
          ], returnType: _unrefined()));
      return scope;
    }

    test('multiple params all proven safe', () {
      final callerSig = FunctionSignature(params: [], returnType: _unrefined());
      final cfg = ModuleCall(
          callee: 'clamp',
          // lo=10 ∈ [0,100) ✓, hi=75 ∈ [50,200) ✓
          args: [LiteralArg(_i(10)), LiteralArg(_i(75))],
          next: ModuleReturn(Literal(_i(0))));

      final checker = ModuleChecker(clampScope());
      final result = checker.checkFunction(callerSig, cfg);

      expect(result.callSites.length, equals(2));
      expect(result.callSites[0].outcome.isSafe(), isTrue,
          reason: 'lo=10 ∈ [0,100)');
      expect(result.callSites[1].outcome.isSafe(), isTrue,
          reason: 'hi=75 ∈ [50,200)');
    });

    test('multiple params one unsafe', () {
      final callerSig = FunctionSignature(params: [], returnType: _unrefined());
      final cfg = ModuleCall(
          callee: 'clamp',
          args: [
            LiteralArg(_i(10)), // lo=10 ✓
            LiteralArg(_i(300)), // hi=300 ∉ [50, 200) ✗
          ],
          next: ModuleReturn(Literal(_i(0))));

      final checker = ModuleChecker(clampScope());
      final result = checker.checkFunction(callerSig, cfg);

      expect(result.callSites.length, equals(2));
      expect(result.callSites[0].outcome.isSafe(), isTrue,
          reason: 'lo=10 safe');
      expect(result.callSites[1].outcome.isUnsafe(), isTrue,
          reason: 'hi=300 unsafe');
      expect(result.hasViolation(), isTrue);
    });
  });

  group('returns and calls together', () {
    test('return site checked alongside call site', () {
      final scope = ModuleScope();
      scope.register(
          'helper',
          FunctionSignature(
              params: [('v', _intAnnotation(_range(0, 64)))],
              returnType: _unrefined()));

      // (define (f (n : (Int 0 64)) -> (Int 0 64))
      //   (if (< n 32) (helper n) n))
      final callerSig = FunctionSignature(
          params: [('n', _intAnnotation(_range(0, 64)))],
          returnType: _intAnnotation(_range(0, 64)));
      final cfg = ModuleBranch(
          guard: BranchGuard(
              varName: 'n',
              predicate: rlt.Range(lo: null, hi: _i(32), inclusiveHi: false)),
          // then: (helper n) — n ∈ [0, 32) ⊆ [0, 64) → safe; return n ∈ [0, 32) → safe
          thenNode: ModuleCall(
              callee: 'helper',
              args: [VariableArg('n')],
              next: ModuleReturn(Variable('n'))),
          // else: return n — n ∈ [32, 64) ⊆ [0, 64) → safe
          elseNode: ModuleReturn(Variable('n')));

      final checker = ModuleChecker(scope);
      final result = checker.checkFunction(callerSig, cfg);

      expect(result.callSites.length, equals(1),
          reason: 'one helper call site');
      expect(result.returnSites.length, equals(2),
          reason: 'two return sites (then + else)');
      expect(result.callSites[0].outcome.isSafe(), isTrue,
          reason: 'helper call: n<32 ⊆ [0,64)');
      expect(result.returnSites.every((r) => r.outcome.isSafe()), isTrue,
          reason: 'all returns safe');
      expect(result.allProvenSafe(), isTrue);
    });
  });

  group('result methods', () {
    test('all proven safe requires calls and returns', () {
      final scope = ModuleScope();
      scope.register(
          'helper',
          FunctionSignature(
              params: [('v', _intAnnotation(_range(0, 100)))],
              returnType: _unrefined()));

      // x ∈ [0,50) ⊆ [0,100) → helper call safe; return x ∈ [0,50) ⊆ [0,50) → safe.
      final callerSig = FunctionSignature(
          params: [('x', _intAnnotation(_range(0, 50)))],
          returnType: _intAnnotation(_range(0, 50)));
      final cfg = ModuleCall(
          callee: 'helper',
          args: [VariableArg('x')],
          next: ModuleReturn(Variable('x')));

      final checker = ModuleChecker(scope);
      final result = checker.checkFunction(callerSig, cfg);

      expect(result.callSites.length, equals(1));
      expect(result.returnSites.length, equals(1));
      expect(result.allProvenSafe(), isTrue);
    });

    test('all proven safe false when vacuous', () {
      final empty = FunctionBodyCheckResult(returnSites: [], callSites: []);
      expect(empty.allProvenSafe(), isFalse,
          reason: 'vacuous is not proven safe');
    });

    test('all call sites proven safe ignores return sites', () {
      // Call site is safe (literal 64 ∈ [0, 128)).
      // Return is unconstrained (n has no annotation) → Unknown.
      final callerSig = FunctionSignature(
          params: [('n', _unrefined())], // no annotation on n
          returnType: _intAnnotation(_range(0, 10)));
      final cfg = ModuleCall(
          callee: 'decode',
          args: [LiteralArg(_i(64))], // safe
          next: ModuleReturn(Variable('n'))); // unknown

      final checker = ModuleChecker(_decodeScope());
      final result = checker.checkFunction(callerSig, cfg);

      expect(result.allCallSitesProvenSafe(), isTrue,
          reason: 'call site is safe');
      expect(result.returnSites[0].outcome.isUnknown(), isTrue,
          reason: 'return is unknown');
      // all_proven_safe should be false (return is unknown).
      expect(result.allProvenSafe(), isFalse);
    });

    test('first counter example found', () {
      final scope = ModuleScope();
      scope.register(
          'f',
          FunctionSignature(
              params: [('n', _intAnnotation(_range(0, 50)))],
              returnType: _unrefined()));

      final callerSig = FunctionSignature(params: [], returnType: _unrefined());
      final cfg = ModuleCall(
          callee: 'f',
          args: [LiteralArg(_i(200))], // violates [0, 50)
          next: ModuleReturn(Literal(_i(0))));

      final checker = ModuleChecker(scope);
      final result = checker.checkFunction(callerSig, cfg);

      final cx = result.firstCounterExample();
      expect(cx, isNotNull);
      expect(cx!.value, equals(_i(200)));
    });

    test('runtime check count counts unknowns', () {
      // Unconstrained variable arg → Unknown call site.
      final callerSig = FunctionSignature(params: [], returnType: _unrefined());
      final cfg = ModuleCall(
          callee: 'decode',
          args: [VariableArg('x')], // no predicates → Unknown
          next: ModuleReturn(Literal(_i(0))));

      final checker = ModuleChecker(_decodeScope());
      final result = checker.checkFunction(callerSig, cfg);

      expect(result.runtimeCheckCount(), equals(1),
          reason: 'one Unknown call site');
    });

    test('is vacuous both empty', () {
      final empty = FunctionBodyCheckResult(returnSites: [], callSites: []);
      expect(empty.isVacuous(), isTrue);

      // A result with a single return site is not vacuous.
      final withReturn = FunctionBodyCheckResult(returnSites: [
        ReturnSiteOutcome(label: 'return 0', outcome: ProvenSafe())
      ], callSites: []);
      expect(withReturn.isVacuous(), isFalse);
    });
  });

  group('module scope api', () {
    test('scope register replaces existing', () {
      final scope = ModuleScope();
      scope.register(
          'f', FunctionSignature(params: [], returnType: _unrefined()));
      expect(scope.length, equals(1));
      scope.register(
          'f',
          FunctionSignature(
              params: [('x', _intAnnotation(_range(0, 10)))],
              returnType: _unrefined()));
      expect(scope.length, equals(1),
          reason: 'still one entry after replacement');
      expect(scope.getSignature('f')!.params.length, equals(1),
          reason: 'replaced with new sig');
    });

    test('scope is empty and len', () {
      final scope = ModuleScope();
      expect(scope.isEmpty, isTrue);
      expect(scope.length, equals(0));

      final scope2 = _decodeScope();
      expect(scope2.isEmpty, isFalse);
      expect(scope2.length, equals(1));
      scope2.register(
          'other', FunctionSignature(params: [], returnType: _unrefined()));
      expect(scope2.length, equals(2));
    });

    test('scope get signature absent', () {
      final scope = _decodeScope();
      expect(scope.getSignature('decode'), isNotNull);
      expect(scope.getSignature('nonexistent'), isNull);
    });
  });

  group('call site labels', () {
    test('call site outcome label format', () {
      final callerSig = FunctionSignature(params: [], returnType: _unrefined());
      final cfg = ModuleCall(
          callee: 'decode',
          args: [LiteralArg(_i(42))],
          next: ModuleReturn(Literal(_i(0))));

      final checker = ModuleChecker(_decodeScope());
      final result = checker.checkFunction(callerSig, cfg);

      expect(result.callSites[0].label, equals('call decode[arg 0]'));
      expect(result.callSites[0].callee, equals('decode'));
      expect(result.callSites[0].paramIndex, equals(0));
    });
  });

  group('safety budgets', () {
    test('depth limit does not crash', () {
      // Build a 66-level right-skewed chain: Branch → else → Branch → else → ...
      ModuleCfgNode node = ModuleReturn(Literal(_i(0)));
      for (var i = 0; i < 66; i++) {
        node = ModuleBranch(
            guard: BranchGuard(
                varName: 'x',
                predicate:
                    rlt.Range(lo: null, hi: _i(100), inclusiveHi: false)),
            thenNode: ModuleReturn(Literal(_i(0))),
            elseNode: node);
      }

      final sig = FunctionSignature(
          params: [('x', _unrefined())], returnType: _unrefined());

      final checker = ModuleChecker(ModuleScope());
      // Must not panic and output lists must stay within their limits.
      final result = checker.checkFunction(sig, node);
      expect(result.callSites.length <= 4096, isTrue);
      expect(result.returnSites.length <= 1024, isTrue);
    });

    test('call site count limit bounds collection', () {
      const limit = 4096;

      // Register a function with limit + 10 parameters.
      final params = [
        for (var i = 0; i < limit + 10; i++)
          ('p$i', _intAnnotation(_range(0, 100)))
      ];
      final scope = ModuleScope();
      scope.register(
          'big', FunctionSignature(params: params, returnType: _unrefined()));

      // Call it with limit + 10 literal args (all in range).
      final args = [for (var i = 0; i < limit + 10; i++) LiteralArg(_i(50))];
      final cfg = ModuleCall(
          callee: 'big', args: args, next: ModuleReturn(Literal(_i(0))));

      final sig = FunctionSignature(params: [], returnType: _unrefined());
      final checker = ModuleChecker(scope);
      final result = checker.checkFunction(sig, cfg);

      // The list must not exceed 4096 entries (no sentinel push).
      expect(result.callSites.length <= limit, isTrue,
          reason:
              'call sites bounded to ≤ $limit; got ${result.callSites.length}');
    });
  });
}
