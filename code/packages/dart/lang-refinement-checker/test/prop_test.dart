/// Property tests for `coding_adventures_lang_refinement_checker`,
/// using the in-lane `pbt` package: check determinism and totality,
/// substitution laws, accessor consistency, and program-audit
/// consistency — all with fixed seeds.
library;

import 'package:coding_adventures_lang_refined_types/lang_refined_types.dart'
    as rlt;
import 'package:coding_adventures_lang_refinement_checker/lang_refinement_checker.dart';
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

Gen<BigInt> _smallInt() => Gen.integer(BigInt.from(-20), BigInt.from(20));

Gen<String> _varName() =>
    Gen.list(1, 2, Gen.integer(BigInt.from(97), BigInt.from(99)))
        .map((cs) => cs.map((c) => String.fromCharCode(c.toInt())).join());

Gen<rlt.Kind> _kind() => Gen.oneOf([
      Gen.constant(const rlt.KindInt()),
      Gen.constant(const rlt.KindBool()),
      Gen.constant(const rlt.KindU8()),
      Gen.constant(const rlt.KindFloat()),
      Gen.constant(const rlt.KindStr()),
      _varName().map(rlt.KindClassId.new),
    ]);

Gen<rlt.Predicate> _pred(int depth) {
  Gen<rlt.Predicate> atom() => Gen.oneOf([
        Gen.tuple3(Gen.tuple2(Gen.boolean(), _smallInt()),
                Gen.tuple2(Gen.boolean(), _smallInt()), Gen.boolean())
            .map((t) => rlt.Range(
                lo: t.$1.$1 ? null : t.$1.$2,
                hi: t.$2.$1 ? null : t.$2.$2,
                inclusiveHi: t.$3)),
        Gen.list(0, 3, _smallInt()).map((vs) => rlt.Membership(values: vs)),
        Gen.tuple2(
                Gen.list(0, 2,
                    Gen.tuple2(_varName().map(rlt.VarId.new), _smallInt())),
                Gen.integer(BigInt.zero, BigInt.from(4)))
            .map((t) => rlt.LinearCmp(
                coefs: [for (final c in t.$1) (c.$1, c.$2)],
                op: rlt.CmpOp.values[t.$2.toInt()],
                rhs: BigInt.zero)),
        Gen.constant(rlt.Opaque(display: 'opaque')),
      ]);
  if (depth <= 0) {
    return atom();
  }
  final sub = _pred(depth - 1);
  return Gen.oneOf([
    atom(),
    Gen.list(0, 3, sub).map(rlt.And.new),
    Gen.list(0, 3, sub).map(rlt.Or.new),
    sub.map(rlt.Not.new),
  ]);
}

Gen<rlt.RefinedType> _refinedType() => Gen.oneOf([
      _kind().map(rlt.RefinedType.unrefined),
      Gen.tuple2(_kind(), _pred(2))
          .map((t) => rlt.RefinedType.refined(t.$1, t.$2)),
    ]);

Gen<Evidence> _evidence() => Gen.oneOf([
      _smallInt().map(Concrete.new),
      Gen.list(0, 3, _pred(2)).map(Predicated.new),
      Gen.constant(const Unconstrained()),
    ]);

Gen<CfgNode> _cfg(int depth) {
  Gen<CfgNode> ret() => Gen.oneOf([
        _smallInt().map((n) => Return(Literal(n))),
        _varName().map((v) => Return(Variable(v))),
      ]);
  if (depth <= 0) {
    return ret();
  }
  return Gen.oneOf([
    ret(),
    Gen.tuple3(
            _varName(), _pred(1), Gen.tuple2(_cfg(depth - 1), _cfg(depth - 1)))
        .map((t) => Branch(
            guard: BranchGuard(varName: t.$1, predicate: t.$2),
            thenNode: t.$3.$1,
            elseNode: t.$3.$2)),
  ]);
}

Gen<FunctionSignature> _sig() => Gen.tuple2(
        Gen.list(0, 2, Gen.tuple2(_varName(), _refinedType())), _refinedType())
    .map((t) => FunctionSignature(
        params: [for (final p in t.$1) (p.$1, p.$2)], returnType: t.$2));

void main() {
  group('properties', () {
    test('check is deterministic and total', () {
      final gen = Gen.tuple2(_refinedType(), _evidence());
      _check(
        'check determinism',
        checkProperty<(rlt.RefinedType, Evidence)>(
          BigInt.from(3401),
          PbtOptions(numTests: 200, seed: BigInt.from(3401)),
          (rng) => gen.sample(rng),
          (t) {
            final (ann, ev) = t;
            CheckOutcome a;
            CheckOutcome b;
            try {
              a = Checker().check(ann, ev);
              b = Checker().check(ann, ev);
            } catch (_) {
              return false; // check never throws
            }
            return a == b;
          },
        ),
      );
    });

    test('unrefined annotations are always safe', () {
      final gen = Gen.tuple2(_kind(), _evidence());
      _check(
        'unrefined safe',
        checkProperty<(rlt.Kind, Evidence)>(
          BigInt.from(3402),
          PbtOptions(numTests: 200, seed: BigInt.from(3402)),
          (rng) => gen.sample(rng),
          (t) {
            final (kind, ev) = t;
            final ann = rlt.RefinedType.unrefined(kind);
            try {
              return Checker().check(ann, ev).isSafe();
            } catch (_) {
              return false;
            }
          },
        ),
      );
    });

    test('substitute is idempotent', () {
      final gen = Gen.tuple3(_pred(3), _varName(), _varName());
      _check(
        'substitute idempotent',
        checkProperty<(rlt.Predicate, String, String)>(
          BigInt.from(3403),
          PbtOptions(numTests: 300, seed: BigInt.from(3403)),
          (rng) => gen.sample(rng),
          (t) {
            final (p, from, to) = t;
            final once = substituteVar(p, from, to);
            return substituteVar(once, from, to) == once;
          },
        ),
      );
    });

    test('function result accessors agree', () {
      final gen = Gen.tuple2(_sig(), _cfg(3));
      _check(
        'accessor consistency',
        checkProperty<(FunctionSignature, CfgNode)>(
          BigInt.from(3404),
          PbtOptions(numTests: 150, seed: BigInt.from(3404)),
          (rng) => gen.sample(rng),
          (t) {
            final (sig, cfg) = t;
            final FunctionCheckResult r;
            try {
              r = FunctionChecker().checkFunction(sig, cfg);
            } catch (_) {
              return false;
            }
            final anyUnsafe = r.returnSites.any((s) => s.outcome.isUnsafe());
            final allSafe = r.returnSites.isNotEmpty &&
                r.returnSites.every((s) => s.outcome.isSafe());
            final unknowns =
                r.returnSites.where((s) => s.outcome.isUnknown()).length;
            return r.hasViolation() == anyUnsafe &&
                r.allProvenSafe() == allSafe &&
                r.runtimeCheckCount() == unknowns &&
                r.isVacuous() == r.returnSites.isEmpty &&
                (r.firstCounterExample() == null) == !anyUnsafe &&
                (r.allProvenSafe() ? !r.hasViolation() : true);
          },
        ),
      );
    });

    test('program audit is consistent', () {
      final gen = Gen.list(
          0,
          3,
          Gen.tuple2(
              _varName(), Gen.list(0, 3, Gen.tuple2(_varName(), _sig()))));
      _check(
        'audit consistency',
        checkProperty<List<(String, List<(String, FunctionSignature)>)>>(
          BigInt.from(3405),
          PbtOptions(numTests: 200, seed: BigInt.from(3405)),
          (rng) => gen.sample(rng),
          (mods) {
            final modules = <ProgramModule>[];
            for (final (name, fns) in mods) {
              final scope = ModuleScope();
              for (final (fn, sig) in fns) {
                scope.register(fn, sig);
              }
              modules.add(ProgramModule(name: name, scope: scope));
            }
            final ProgramCheckResult r;
            try {
              r = ProgramChecker().checkProgram(modules);
            } catch (_) {
              return false;
            }
            return r.violationCount() == r.violations.length &&
                r.isClean() == !r.hasViolations() &&
                r.errorMessage().isEmpty == r.isClean() &&
                r.violatingModules().length <= r.violations.length;
          },
        ),
      );
    });
  });
}
