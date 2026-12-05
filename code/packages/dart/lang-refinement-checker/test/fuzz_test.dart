/// Fuzz campaign for `coding_adventures_lang_refinement_checker`,
/// using the in-lane `fuzz` package: hostile bytes decode into
/// obligations, CFGs, and modules driving the checkers, and the
/// model asserts totality (outcomes, never exceptions),
/// determinism, and accessor consistency. Fixed seed, so the
/// campaign reproduces exactly.
library;

import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_lang_refined_types/lang_refined_types.dart'
    as rlt;
import 'package:coding_adventures_lang_refinement_checker/lang_refinement_checker.dart';
import 'package:test/test.dart';

const _names = ['x', 'y', 'n', 'p', 'zz', '__v', ''];

BigInt _int(int b) {
  switch (b % 5) {
    case 0:
      return BigInt.from(b) - BigInt.from(128);
    case 1:
      return BigInt.from((b % 21) - 10);
    case 2:
      return BigInt.from(b) * BigInt.from(b);
    case 3:
      return -(BigInt.one << 127);
    default:
      return BigInt.one << 62;
  }
}

rlt.Kind _kind(int b) => switch (b % 8) {
      0 => const rlt.KindInt(),
      1 => const rlt.KindBool(),
      2 => const rlt.KindU8(),
      3 => const rlt.KindFloat(),
      4 => const rlt.KindStr(),
      5 => const rlt.KindNil(),
      6 => const rlt.KindAny(),
      _ => rlt.KindClassId('C${b % 3}'),
    };

rlt.Predicate _buildPred(Uint8List input, int k, int depth) {
  rlt.Predicate atom(int b) {
    switch (b % 4) {
      case 0:
        return rlt.Range(
            lo: b & 1 == 0 ? null : _int(b),
            hi: b & 2 == 0 ? null : _int(b + 1),
            inclusiveHi: b & 4 == 0);
      case 1:
        return rlt.Membership(
            values: [for (var i = 0, n = b % 3; i < n; i++) _int(b + i)]);
      case 2:
        return rlt.LinearCmp(coefs: [
          for (var i = 0, n = b % 3; i < n; i++)
            (rlt.VarId(_names[(b + i) % _names.length]), _int(b + i))
        ], op: rlt.CmpOp.values[b % rlt.CmpOp.values.length], rhs: _int(b + 1));
      default:
        return rlt.Opaque(display: 'd${b % 3}');
    }
  }

  final b = input[k % input.length];
  if (depth <= 0) {
    return atom(b);
  }
  switch (b % 5) {
    case 0:
      return atom(input[(k + 1) % input.length]);
    case 1:
      return rlt.And([
        for (var i = 0, n = b % 3; i < n; i++)
          _buildPred(input, k + 1 + i, depth - 1)
      ]);
    case 2:
      return rlt.Or([
        for (var i = 0, n = b % 3; i < n; i++)
          _buildPred(input, k + 1 + i, depth - 1)
      ]);
    case 3:
      return rlt.Not(_buildPred(input, k + 1, depth - 1));
    default:
      return atom((b + 1) & 0xff);
  }
}

rlt.RefinedType _refined(Uint8List input, int k) {
  final b = input[k % input.length];
  final kind = _kind(b);
  if (b & 8 == 0) {
    return rlt.RefinedType.unrefined(kind);
  }
  return rlt.RefinedType.refined(kind, _buildPred(input, k + 1, 2));
}

Evidence _evidence(Uint8List input, int k) {
  final b = input[k % input.length];
  switch (b % 3) {
    case 0:
      return Concrete(_int(b));
    case 1:
      return Predicated([
        for (var i = 0, n = b % 3; i < n; i++) _buildPred(input, k + 1 + i, 2)
      ]);
    default:
      return const Unconstrained();
  }
}

CfgNode _cfg(Uint8List input, int k, int depth) {
  CfgNode ret(int b) {
    if (b & 1 == 0) {
      return Return(Literal(_int(b)));
    }
    return Return(Variable(_names[b % _names.length]));
  }

  final b = input[k % input.length];
  if (depth <= 0 || b % 3 == 0) {
    return ret(b);
  }
  return Branch(
      guard: BranchGuard(
          varName: _names[b % _names.length],
          predicate: _buildPred(input, k + 1, 1)),
      thenNode: _cfg(input, k + 2, depth - 1),
      elseNode: _cfg(input, k + 3, depth - 1));
}

String _summarizeOutcome(CheckOutcome o) {
  if (o is ProvenSafe) {
    return 'S';
  } else if (o is ProvenUnsafe) {
    final cx = o.counterExample()!;
    return 'U${cx.value}:${cx.description}';
  } else {
    return '?${(o as Unknown).reason}';
  }
}

FuzzOutcome _target(Uint8List input, CoverageBitmap cov) {
  try {
    if (input.length < 4) {
      return const OutcomePass();
    }
    final ann = _refined(input, 0);
    final ev = _evidence(input, 1);
    cov.recordEdge(input[0] % 32);

    // check() is total and deterministic.
    final a = Checker().check(ann, ev);
    final b = Checker().check(ann, ev);
    if (a != b) {
      return const OutcomeCrash('model-divergence', ['check-determinism']);
    }
    cov.recordEdge(40 + _summarizeOutcome(a).length % 8);

    // Function checker over a hostile CFG.
    final sig = FunctionSignature(params: [
      for (var i = 0, n = input[2] % 3; i < n; i++)
        (_names[(input[2] + i) % _names.length], _refined(input, 3 + i))
    ], returnType: _refined(input, 5));
    final cfg = _cfg(input, 6, 3);
    final r1 = FunctionChecker().checkFunction(sig, cfg);
    final r2 = FunctionChecker().checkFunction(sig, cfg);
    if (r1.returnSites.length != r2.returnSites.length) {
      return const OutcomeCrash('model-divergence', ['cfg-determinism']);
    }
    for (var i = 0; i < r1.returnSites.length; i++) {
      if (r1.returnSites[i].label != r2.returnSites[i].label ||
          r1.returnSites[i].outcome != r2.returnSites[i].outcome) {
        return const OutcomeCrash('model-divergence', ['cfg-determinism']);
      }
    }
    cov.recordEdge(50 + r1.returnSites.length % 8);

    // Accessor self-consistency.
    if (r1.hasViolation() != r1.returnSites.any((s) => s.outcome.isUnsafe())) {
      return const OutcomeCrash('model-divergence', ['accessors']);
    }

    // Program audit over hostile modules.
    int at(int k) => input[k % input.length];
    final scope = ModuleScope();
    for (var i = 0, n = at(3) % 3; i < n; i++) {
      scope.register(
          'f$i',
          FunctionSignature(params: [
            for (var j = 0, m = at(40 + i) % 3; j < m; j++)
              ('p$j', _refined(input, 50 + i + j))
          ], returnType: _refined(input, 60 + i)));
    }
    final modules = [ProgramModule(name: 'm', scope: scope)];
    final p1 = ProgramChecker().checkProgram(modules);
    final p2 = ProgramChecker().checkProgram(modules);
    if (p1.violationCount() != p2.violationCount() ||
        p1.isClean() != p2.isClean()) {
      return const OutcomeCrash('model-divergence', ['audit-determinism']);
    }
    if (p1.violationCount() != p1.violations.length ||
        p1.isClean() == p1.hasViolations()) {
      return const OutcomeCrash('model-divergence', ['audit-consistency']);
    }
    return const OutcomePass();
  } catch (e) {
    return OutcomeCrash(e.runtimeType.toString(), ['fuzz-target']);
  }
}

List<Uint8List> get _corpus => [
      Uint8List(0),
      Uint8List.fromList(List<int>.filled(16, 0x00)),
      Uint8List.fromList(List<int>.filled(32, 0xff)),
      Uint8List.fromList(List<int>.generate(48, (i) => (i * 7 + 3) & 0xff)),
    ];

/// Runs the campaign over [_corpus] with [_target].
///
/// The committed test uses the defaults (2,000 iterations, seed
/// 634); longer ad-hoc runs import this file and pass bigger budgets.
FuzzReport runCampaign({int maxIterations = 2000, BigInt? seed}) => fuzzTarget(
      _corpus,
      FuzzOptions(
          maxIterations: maxIterations,
          maxInputLen: 64,
          seed: seed ?? BigInt.from(634)),
      _target,
    );

void main() {
  group('fuzz campaign', () {
    test('bounded run: total, deterministic, consistent', () {
      final report = runCampaign();
      expect(report.crashes, isEmpty,
          reason: report.crashes
              .map((c) =>
                  '${c.signature} ${c.kind} ${c.frames} input=${c.minimalInput}')
              .join('; '));
      expect(report.iterations, greaterThan(100));
      expect(report.totalEdges, greaterThan(5));
    });
  });
}
