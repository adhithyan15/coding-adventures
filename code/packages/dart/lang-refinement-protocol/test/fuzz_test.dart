/// Fuzz campaign for `coding_adventures_lang_refinement_protocol`,
/// using the in-lane `fuzz` package: hostile bytes decode into
/// call sites and guards driving the protocol, and the model
/// asserts totality (diagnostics, never exceptions), determinism,
/// the lenient-subset-of-strict law, branch-shape laws, and
/// diagnostic-shape invariants. Fixed seed, so the campaign
/// reproduces exactly.
library;

import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_lang_refined_types/lang_refined_types.dart'
    as rlt;
import 'package:coding_adventures_lang_refinement_protocol/lang_refinement_protocol.dart';
import 'package:test/test.dart';

import 'protocol_test.dart' as mock;

const _names = ['x', 'y', 'n', 'ghost', ''];

int _at(Uint8List input, int k) => input[k % input.length];

BigInt _int(int b) {
  switch (b % 5) {
    case 0:
      return BigInt.from(b) - BigInt.from(128);
    case 1:
      return BigInt.from((b % 21) - 10);
    case 2:
      return BigInt.from(b) * BigInt.from(b);
    case 3:
      return BigInt.from(0x7fffffffffffffff);
    default:
      return BigInt.from(-0x8000000000000000);
  }
}

mock.MockExpr _expr(Uint8List input, int k, int depth) {
  final b = _at(input, k);
  switch (b % (depth > 0 ? 5 : 4)) {
    case 0:
      return mock.IntLit(_int(b).toInt());
    case 1:
      return mock.Var(_names[b % _names.length]);
    case 2:
      return mock.LtGuard(
          _names[_at(input, k + 1) % _names.length], _int(b).toInt());
    case 3:
      return const mock.Other();
    default:
      return mock.AndGuard(
          _expr(input, k + 1, depth - 1), _expr(input, k + 5, depth - 1));
  }
}

rlt.Predicate _pred(Uint8List input, int k) {
  final b = _at(input, k);
  switch (b % 4) {
    case 0:
      return rlt.Range(
          lo: b & 1 == 0 ? null : _int(b),
          hi: b & 2 == 0 ? null : _int(_at(input, k + 1)),
          inclusiveHi: b & 4 == 0);
    case 1:
      return rlt.Membership(values: [
        for (var i = 0, n = b % 4; i < n; i++) _int(_at(input, k + 1 + i))
      ]);
    case 2:
      return rlt.Opaque(display: 'opaque${b % 3}');
    default:
      return rlt.And([
        rlt.Range(lo: _int(b), hi: null, inclusiveHi: true),
        rlt.Range(lo: null, hi: _int(_at(input, k + 1)), inclusiveHi: false),
      ]);
  }
}

mock.MockKind _kind(Uint8List input, int k) {
  switch (_at(input, k) % 3) {
    case 0:
      return const mock.IntKind();
    case 1:
      return const mock.BoolKind();
    default:
      return mock.RefinedInt(_pred(input, k + 1));
  }
}

rlt.RefinedType? _maybeAnn(Uint8List input, int k) {
  final b = _at(input, k);
  if (b % 3 == 0) {
    return null;
  }
  final kind = b % 5 == 0 ? const rlt.KindBool() : const rlt.KindInt();
  if (b % 7 == 0) {
    return rlt.RefinedType.unrefined(kind);
  }
  return rlt.RefinedType.refined(kind, _pred(input, k + 1));
}

String _render(RefinementDiagnostic d) => '${d.message}|${d.line}|${d.column}';

FuzzOutcome _target(Uint8List input, CoverageBitmap cov) {
  try {
    if (input.length < 4) {
      return const OutcomePass();
    }
    const bridge = mock.MockBridge();
    int at(int k) => _at(input, k);
    cov.recordEdge(input[0] % 32);

    // Hostile call site.
    final exprs = [
      for (var i = 0, n = at(0) % 4; i < n; i++) _expr(input, 4 + i * 3, 2)
    ];
    final kinds = [
      for (var i = 0, n = at(1) % 4; i < n; i++) _kind(input, 20 + i * 3)
    ];
    final anns = [
      for (var i = 0, n = at(2) % 4; i < n; i++) _maybeAnn(input, 36 + i * 3)
    ];
    final line = 1 + at(3) % 50;
    final column = 1 + at(4) % 50;

    final lenient = checkCallSiteRefinements(bridge, 'fuzz', line, column,
        exprs, kinds, anns, RefinementMode.Lenient);
    final strict = checkCallSiteRefinements(bridge, 'fuzz', line, column, exprs,
        kinds, anns, RefinementMode.Strict);
    final again = checkCallSiteRefinements(bridge, 'fuzz', line, column, exprs,
        kinds, anns, RefinementMode.Strict);
    cov.recordEdge(40 + lenient.length % 8);
    cov.recordEdge(50 + strict.length % 8);
    if (strict.length != again.length) {
      return const OutcomeCrash('model-divergence', ['determinism']);
    }
    for (var i = 0; i < strict.length; i++) {
      if (_render(strict[i]) != _render(again[i])) {
        return const OutcomeCrash('model-divergence', ['determinism']);
      }
    }

    // Lenient subsequence of strict.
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
      if (!found) {
        return const OutcomeCrash('model-divergence', ['mode-subset']);
      }
    }

    // Diagnostic-shape invariants.
    for (final d in [...lenient, ...strict]) {
      if (d.line != line || d.column != column || d.message.isEmpty) {
        return const OutcomeCrash('model-divergence', ['diag-shape']);
      }
      final isStrictUnknown = d.message.contains('strict mode');
      final isUnsafe = d.message.contains('violates annotation: ');
      if (!isStrictUnknown && !isUnsafe) {
        return const OutcomeCrash('model-divergence', ['diag-kind']);
      }
      if (isStrictUnknown && lenient.contains(d)) {
        return const OutcomeCrash('model-divergence', ['strict-only']);
      }
      if (d !=
          RefinementDiagnostic(
              message: d.message, line: d.line, column: d.column)) {
        return const OutcomeCrash('model-divergence', ['diag-eq']);
      }
    }

    // Hostile narrowing.
    final guard = _expr(input, 52, 2);
    final scope = <String, mock.MockKind>{};
    for (var i = 0, n = at(5) % 4; i < n; i++) {
      scope[_names[at(60 + i) % _names.length]] = _kind(input, 64 + i * 3);
    }
    final nb = computeIfNarrowing(bridge, guard, (v) => scope[v]);
    cov.recordEdge(60 + nb.trueBranch.length % 8);
    if (nb.trueBranch.length != nb.falseBranch.length) {
      return const OutcomeCrash('model-divergence', ['branch-shape']);
    }
    for (var i = 0; i < nb.trueBranch.length; i++) {
      if (nb.trueBranch[i].$1 != nb.falseBranch[i].$1 ||
          !scope.containsKey(nb.trueBranch[i].$1)) {
        return const OutcomeCrash('model-divergence', ['branch-vars']);
      }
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
/// 638); longer ad-hoc runs import this file and pass bigger budgets.
FuzzReport runCampaign({int maxIterations = 2000, BigInt? seed}) => fuzzTarget(
      _corpus,
      FuzzOptions(
          maxIterations: maxIterations,
          maxInputLen: 96,
          seed: seed ?? BigInt.from(638)),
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
