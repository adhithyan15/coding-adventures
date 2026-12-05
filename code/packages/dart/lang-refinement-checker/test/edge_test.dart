/// Edge cases the reference suite does not pin: outcome/error
/// values, solver-fallback paths, opaque evidence, guard sentinel
/// texts, arity mismatches, silent module guards, violation values,
/// and message formats.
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

rlt.RefinedType _unrefinedInt() =>
    rlt.RefinedType.unrefined(const rlt.KindInt());

void main() {
  group('outcome values', () {
    test('outcomes compare and hash', () {
      const safe1 = ProvenSafe();
      const safe2 = ProvenSafe();
      expect(safe1, equals(safe2));
      expect(safe1.hashCode, equals(0x5afe));
      final cx1 = CounterExample(value: _i(1), description: 'a');
      final cx2 = CounterExample(value: _i(1), description: 'a');
      final cx3 = CounterExample(value: _i(2), description: 'a');
      expect(cx1, equals(cx2));
      expect(cx1.hashCode, equals(cx2.hashCode));
      expect(cx1, isNot(equals(cx3)));
      expect(CounterExample(value: _i(1), description: 'a'),
          isNot(equals(CounterExample(value: _i(1), description: 'b'))));
      expect(ProvenUnsafe(cx1), equals(ProvenUnsafe(cx2)));
      expect(ProvenUnsafe(cx1).hashCode, equals(ProvenUnsafe(cx2).hashCode));
      expect(ProvenUnsafe(cx1), isNot(equals(ProvenUnsafe(cx3))));
      expect(const Unknown('a'), equals(const Unknown('a')));
      expect(const Unknown('a').hashCode, equals('a'.hashCode));
      expect(const Unknown('a'), isNot(equals(const Unknown('b'))));
      expect(safe1, isNot(equals(ProvenUnsafe(cx1))));
      expect(safe1, isNot(equals(const Unknown('x'))));
      expect(ProvenUnsafe(cx1), isNot(equals(const Unknown('x'))));
    });

    test('counter example descriptions are exact', () {
      final ck = Checker();
      final ann = _intAnnotation(_range(1, 256));
      final out = ck.check(ann, Concrete(_i(500)));
      expect(out.counterExample()!.description,
          equals('value 500 violates annotation `i64`'));
    });

    test('kind not supported message names the kind', () {
      final ck = Checker();
      final ann = rlt.RefinedType.refined(const rlt.KindFloat(), _range(0, 1));
      final out = ck.check(ann, Concrete(_i(0)));
      expect(out, isA<Unknown>());
      expect(
          (out as Unknown).reason,
          equals('kind `f64` is not supported by the solver in v1; '
              'predicate degrades to a runtime check'));
    });
  });

  group('solver fallback paths', () {
    test('multi var linear cmp concrete is unknown', () {
      final ck = Checker();
      // P mentions x and y (not __v): direct eval gives up and the
      // solver sees undeclared variables → Unknown (never a crash
      // or a guessed verdict).
      final pred = rlt.LinearCmp(
        coefs: [(rlt.VarId('x'), _i(1)), (rlt.VarId('y'), _i(1))],
        op: rlt.CmpOp.Le,
        rhs: _i(10),
      );
      final ann = _intAnnotation(pred);
      final out = ck.check(ann, Concrete(_i(0)));
      expect(out.isUnknown(), isTrue);
      expect((out as Unknown).reason, contains('unknown variable'));
    });

    test('accumulator overflow defers to solver', () {
      final ck = Checker();
      // Two terms of 2^126 each: individual muls fit, but the running
      // sum overflows i128 → direct eval gives up → solver refuses
      // the out-of-fragment literal → Unknown.
      final big = BigInt.one << 126;
      final pred = rlt.LinearCmp(
        coefs: [(rlt.VarId('__v'), big), (rlt.VarId('__v'), big)],
        op: rlt.CmpOp.Le,
        rhs: BigInt.zero,
      );
      final ann = _intAnnotation(pred);
      final out = ck.check(ann, Concrete(BigInt.one));
      expect(out.isUnknown(), isTrue);
    });

    test('overflowing linear cmp concrete defers to solver', () {
      final ck = Checker();
      // 2^100 * x ≤ 0 with x = 2^100: checked mul overflows i128
      // → direct eval gives up → solver refuses the out-of-fragment
      // literal → Unknown (never wraps or guesses).
      final big = BigInt.one << 100;
      final pred = rlt.LinearCmp(
        coefs: [(rlt.VarId('__v'), big)],
        op: rlt.CmpOp.Le,
        rhs: BigInt.zero,
      );
      final ann = _intAnnotation(pred);
      final out = ck.check(ann, Concrete(big));
      expect(out.isUnknown(), isTrue);
      expect((out as Unknown).reason, contains('beyond'));
    });

    test('opaque nested in connectives is unknown', () {
      final ck = Checker();
      const opaque = rlt.Opaque(display: 'custom');
      for (final pred in [
        rlt.And([_range(0, 10), opaque]),
        rlt.Or([opaque]),
        rlt.Not(opaque),
      ]) {
        final ann = _intAnnotation(pred);
        final out = ck.check(ann, Concrete(_i(5)));
        expect(out.isUnknown(), isTrue, reason: '$pred');
        expect((out as Unknown).reason, contains('Opaque'));
      }
    });

    test('opaque annotation with predicated evidence is unknown', () {
      final ck = Checker();
      final ann = _intAnnotation(rlt.Opaque(display: 'custom-invariant'));
      final out = ck.check(ann, Predicated([_range(0, 100)]));
      expect(out.isUnknown(), isTrue);
      expect((out as Unknown).reason, contains('Opaque'));
    });

    test('opaque evidence is unknown', () {
      final ck = Checker();
      final ann = _intAnnotation(_range(0, 100));
      final out = ck.check(
          ann, Predicated([_range(0, 200), rlt.Opaque(display: 'custom')]));
      expect(out.isUnknown(), isTrue);
      expect((out as Unknown).reason, contains('Opaque'));
    });

    test('direct eval covers every comparison op', () {
      final ck = Checker();
      // Single-var __v LinearCmp with small values: decided directly.
      // lhs = 2*2 = 4 in every case.
      final cases = [
        (rlt.CmpOp.Lt, 5, true), // 4 < 5
        (rlt.CmpOp.Le, 4, true), // 4 ≤ 4
        (rlt.CmpOp.Eq, 4, true), // 4 = 4
        (rlt.CmpOp.Ge, 4, true), // 4 ≥ 4
        (rlt.CmpOp.Gt, 4, false), // 4 > 4 is false
      ];
      for (final (op, rhs, safe) in cases) {
        final pred = rlt.LinearCmp(
          coefs: [(rlt.VarId('__v'), _i(2))],
          op: op,
          rhs: _i(rhs),
        );
        final ann = _intAnnotation(pred);
        final out = ck.check(ann, Concrete(_i(2))); // lhs = 4
        expect(out.isSafe(), equals(safe), reason: '$op $rhs');
      }
    });

    test('instruction limit surfaces as unknown', () {
      final ck = Checker();
      // 11k assertions trip the VM's 10k instruction budget.
      final evidence = [for (var i = 0; i < 11000; i++) _range(0, 1)];
      final ann = _intAnnotation(_range(0, 100));
      final out = ck.check(ann, Predicated(evidence));
      expect(out.isUnknown(), isTrue);
      expect((out as Unknown).reason, contains('VM error'));
    });

    test('model extraction failure falls back to zero', () {
      final ck = Checker();
      // Pass 1 (exactly 10k instrs) succeeds with SAT; pass 2 (10k+1)
      // trips the budget on GetModel → fallback counter-example 0.
      // Instruction count: set-logic + declare + N evidence asserts
      // + negated annotation + check-sat = N + 4. N = 9996 → 10000.
      final evidence = [for (var i = 0; i < 9996; i++) _range(0, 1)];
      final ann = _intAnnotation(_range(5, 10));
      final out = ck.check(ann, Predicated(evidence));
      expect(out.isUnsafe(), isTrue);
      expect(out.counterExample()!.value, equals(_i(0)));
      expect(out.counterExample()!.description,
          contains('no specific counter-example'));
    });
  });

  group('obligation direct', () {
    test('obligation check calls through', () {
      final ob = Obligation(
          label: 'x',
          annotation: _intAnnotation(_range(0, 10)),
          evidence: Concrete(_i(5)));
      expect(ob.label, equals('x'));
      expect(ob.check(Checker()).isSafe(), isTrue);
    });
  });

  group('guard sentinel texts', () {
    test('function walker sentinel labels and messages', () {
      final sig = FunctionSignature(
          params: [('x', _unrefinedInt())],
          returnType: _intAnnotation(_range(0, 100)));

      CfgNode node = Return(Literal(_i(42)));
      for (var i = 0; i < 66; i++) {
        node = Branch(
            guard: BranchGuard(
                varName: 'x',
                predicate: rlt.Range(lo: null, hi: _i(0), inclusiveHi: false)),
            thenNode: Return(Literal(_i(0))),
            elseNode: node);
      }

      final fc = FunctionChecker();
      final result = fc.checkFunction(sig, node);
      final sentinel =
          result.returnSites.where((r) => r.label == 'cfg-depth-limit');
      expect(sentinel, isNotEmpty);
      expect(
          (sentinel.first.outcome as Unknown).reason,
          equals('CFG nesting depth exceeds 64; '
              'cannot prove return annotation — emitting runtime check'));
    });

    test('module walker pushes no depth sentinel', () {
      // Unlike the function walker, the module walker stops silently.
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
          params: [('x', _unrefinedInt())], returnType: _unrefinedInt());
      final checker = ModuleChecker(ModuleScope());
      final result = checker.checkFunction(sig, node);
      expect(result.returnSites.every((r) => r.label != 'cfg-depth-limit'),
          isTrue);
      expect(result.returnSites.every((r) => r.label != 'return-site-limit'),
          isTrue);
    });

    test('module return sites cap silently', () {
      ModuleCfgNode buildTree(int depth) {
        if (depth == 0) {
          return ModuleReturn(Literal(_i(0)));
        }
        return ModuleBranch(
            guard: BranchGuard(
                varName: 'x',
                predicate: rlt.Range(lo: null, hi: _i(0), inclusiveHi: false)),
            thenNode: buildTree(depth - 1),
            elseNode: buildTree(depth - 1));
      }

      final sig = FunctionSignature(
          params: [('x', _unrefinedInt())], returnType: _unrefinedInt());
      final checker = ModuleChecker(ModuleScope());
      final result = checker.checkFunction(sig, buildTree(11));

      // Capped at exactly 1024 with no sentinel entry.
      expect(result.returnSites.length, equals(1024));
      expect(result.returnSites.every((r) => r.label != 'return-site-limit'),
          isTrue);
    });
  });

  group('substitute depth guards', () {
    test('substitute or depth limit returns opaque', () {
      rlt.Predicate pred = rlt.LinearCmp(
        coefs: [(rlt.VarId('x'), _i(1))],
        op: rlt.CmpOp.Lt,
        rhs: _i(0),
      );
      for (var i = 0; i < 256 + 5; i++) {
        // Empty memberships drop out of Or, cascading to top Opaque.
        pred = rlt.Or([pred, rlt.Membership(values: [])]);
      }

      final result = substituteVar(pred, 'x', '__v');
      expect(result, isA<rlt.Opaque>());
    });

    test('substitute not depth limit mentions opaque', () {
      rlt.Predicate pred = rlt.LinearCmp(
        coefs: [(rlt.VarId('x'), _i(1))],
        op: rlt.CmpOp.Lt,
        rhs: _i(0),
      );
      for (var i = 0; i < 256 + 5; i++) {
        pred = rlt.Not(pred);
      }

      final result = substituteVar(pred, 'x', '__v');
      // Double-negation elimination alternates, so the top node may
      // be a Not — but the depth sentinel is always inside.
      expect(result.toString(), contains('opaque'));
    });
  });

  group('module shapes', () {
    test('excess args are unrefined and safe', () {
      final scope = ModuleScope();
      scope.register(
          'f',
          FunctionSignature(
              params: [('a', _intAnnotation(_range(0, 10)))],
              returnType: _unrefinedInt()));
      final callerSig =
          FunctionSignature(params: [], returnType: _unrefinedInt());
      final cfg = ModuleCall(
          callee: 'f',
          args: [LiteralArg(_i(5)), LiteralArg(_i(9999))],
          next: ModuleReturn(Literal(_i(0))));

      final checker = ModuleChecker(scope);
      final result = checker.checkFunction(callerSig, cfg);

      expect(result.callSites.length, equals(2));
      expect(result.callSites[0].outcome.isSafe(), isTrue);
      // Excess arg: no annotation → ProvenSafe regardless of value.
      expect(result.callSites[1].outcome.isSafe(), isTrue);
      expect(result.callSites[1].paramIndex, equals(1));
    });

    test('fewer args than params checks the given ones', () {
      final scope = ModuleScope();
      scope.register(
          'f',
          FunctionSignature(params: [
            ('a', _intAnnotation(_range(0, 10))),
            ('b', _intAnnotation(_range(0, 10))),
          ], returnType: _unrefinedInt()));
      final callerSig =
          FunctionSignature(params: [], returnType: _unrefinedInt());
      final cfg = ModuleCall(
          callee: 'f',
          args: [LiteralArg(_i(500))],
          next: ModuleReturn(Literal(_i(0))));

      final checker = ModuleChecker(scope);
      final result = checker.checkFunction(callerSig, cfg);

      expect(result.callSites.length, equals(1));
      expect(result.callSites[0].outcome.isUnsafe(), isTrue);
    });

    test('unrefined callee param is safe for any arg', () {
      final scope = ModuleScope();
      scope.register(
          'f',
          FunctionSignature(
              params: [('a', _unrefinedInt())], returnType: _unrefinedInt()));
      final callerSig =
          FunctionSignature(params: [], returnType: _unrefinedInt());
      final cfg = ModuleCall(
          callee: 'f',
          args: [VariableArg('zzz')],
          next: ModuleReturn(Literal(_i(0))));

      final checker = ModuleChecker(scope);
      final result = checker.checkFunction(callerSig, cfg);

      expect(result.callSites[0].outcome.isSafe(), isTrue);
    });

    test('first counter example scans past safe sites', () {
      final scope = ModuleScope();
      scope.register(
          'f',
          FunctionSignature(params: [
            ('n', _intAnnotation(_range(0, 50))),
            ('m', _intAnnotation(_range(0, 50))),
          ], returnType: _unrefinedInt()));
      final callerSig =
          FunctionSignature(params: [], returnType: _unrefinedInt());
      // First arg safe, second unsafe: the scan must skip the first.
      final cfg = ModuleCall(
          callee: 'f',
          args: [LiteralArg(_i(10)), LiteralArg(_i(200))],
          next: ModuleReturn(Literal(_i(0))));

      final checker = ModuleChecker(scope);
      final result = checker.checkFunction(callerSig, cfg);

      expect(result.callSites[0].outcome.isSafe(), isTrue);
      final cx = result.firstCounterExample();
      expect(cx, isNotNull);
      expect(cx!.value, equals(_i(200)));
    });

    test('first counter example prefers return sites', () {
      final scope = ModuleScope();
      scope.register(
          'f',
          FunctionSignature(
              params: [('n', _intAnnotation(_range(0, 50)))],
              returnType: _unrefinedInt()));
      final callerSig = FunctionSignature(
          params: [('x', _intAnnotation(_range(0, 200)))],
          returnType: _intAnnotation(_range(0, 100)));
      // Return site violates (x can be 150); call site violates too.
      // Return sites scan first.
      final cfg = ModuleCall(
          callee: 'f',
          args: [LiteralArg(_i(200))],
          next: ModuleReturn(Variable('x')));

      final checker = ModuleChecker(scope);
      final result = checker.checkFunction(callerSig, cfg);

      final cx = result.firstCounterExample();
      expect(cx, isNotNull);
      // From the return site: in [100, 200), not the call's 200.
      // (Either would prove scanning; the return value range pins order.)
      expect(cx!.value >= _i(100) && cx.value < _i(200), isTrue);
    });

    test('scope register chains', () {
      final scope = ModuleScope()
        ..register(
            'f', FunctionSignature(params: [], returnType: _unrefinedInt()));
      expect(scope.length, equals(1));
      expect(scope.getSignature('f'), isNotNull);
    });

    test('scope iterates registered entries', () {
      final scope = ModuleScope();
      scope.register(
          'b', FunctionSignature(params: [], returnType: _unrefinedInt()));
      scope.register(
          'a', FunctionSignature(params: [], returnType: _unrefinedInt()));
      final names = [for (final (n, _) in scope.iter()) n];
      expect(names.toSet(), equals({'a', 'b'}));
    });
  });

  group('violation values', () {
    test('violation kinds compare and hash', () {
      const a = UnrefinedParam(paramIndex: 0, paramName: 'x');
      const b = UnrefinedParam(paramIndex: 0, paramName: 'x');
      expect(a, equals(b));
      expect(a.hashCode, equals(b.hashCode));
      expect(a,
          isNot(equals(const UnrefinedParam(paramIndex: 1, paramName: 'x'))));
      expect(a,
          isNot(equals(const UnrefinedParam(paramIndex: 0, paramName: 'y'))));
      expect(const UnrefinedReturn(), equals(const UnrefinedReturn()));
      expect(const UnrefinedReturn().hashCode, equals(0xe7));
      expect(a, isNot(equals(const UnrefinedReturn())));
    });

    test('error message exact format', () {
      final scope = ModuleScope();
      scope.register(
          'helper',
          FunctionSignature(
              params: [('x', _unrefinedInt())], returnType: _unrefinedInt()));
      final modules = [ProgramModule(name: 'text/ascii', scope: scope)];
      final result = ProgramChecker().checkProgram(modules);
      expect(
          result.errorMessage(),
          equals('1 refinement annotation violation(s) found:\n'
              "  [text/ascii] helper: parameter 0 'x' has no refinement "
              "annotation (': any')\n"));
    });
  });
}
