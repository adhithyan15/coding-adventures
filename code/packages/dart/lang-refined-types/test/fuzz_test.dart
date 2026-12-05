/// Fuzz campaign for `coding_adventures_lang_refined_types`,
/// using the in-lane `fuzz` package: hostile bytes decode into
/// predicates driving the algebra (simplify, canonicalise,
/// lowering, display, compare), and the model asserts the fixed
/// points, totality, and order laws with no exceptions escaping.
/// Fixed seed, so the campaign reproduces exactly.
library;

import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_lang_refined_types/lang_refined_types.dart';
import 'package:test/test.dart';

const _names = ['x', 'y', 'i', 'j', 'a', 'bb', ''];

BigInt _int(int b) {
  switch (b % 6) {
    case 0:
      return BigInt.from(b) - BigInt.from(128);
    case 1:
      return BigInt.from((b % 21) - 10);
    case 2:
      return BigInt.from(b) * BigInt.from(b);
    case 3:
      return -(BigInt.one << 127); // i128::MIN
    case 4:
      return (BigInt.one << 127) - BigInt.one; // i128::MAX
    default:
      return BigInt.zero;
  }
}

BigInt? _optInt(int b) => b & 1 == 0 ? null : _int(b >> 1);

Predicate _buildPred(Uint8List input, int k, int depth) {
  Predicate atom(int b) {
    switch (b % 4) {
      case 0:
        return Range(
            lo: _optInt(b), hi: _optInt(b + 1), inclusiveHi: b & 2 == 0);
      case 1:
        return Membership(
            values: [for (var i = 0, n = b % 4; i < n; i++) _int(b + i)]);
      case 2:
        return LinearCmp(coefs: [
          for (var i = 0, n = b % 3; i < n; i++)
            (VarId(_names[(b + i) % _names.length]), _int(b + i))
        ], op: CmpOp.values[b % CmpOp.values.length], rhs: _int(b + 1));
      default:
        return Opaque(display: 'd${b % 5}');
    }
  }

  final b = input[k % input.length];
  if (depth <= 0) {
    return atom(b);
  }
  switch (b % 6) {
    case 0:
      return atom(input[(k + 1) % input.length]);
    case 1:
      return And([
        for (var i = 0, n = b % 4; i < n; i++)
          _buildPred(input, k + 1 + i, depth - 1)
      ]);
    case 2:
      return Or([
        for (var i = 0, n = b % 4; i < n; i++)
          _buildPred(input, k + 1 + i, depth - 1)
      ]);
    case 3:
      return Not(_buildPred(input, k + 1, depth - 1));
    case 4:
      return atom((b + 1) & 0xff);
    default:
      return atom((b + 2) & 0xff);
  }
}

bool _containsOpaque(Predicate p) {
  if (p is Opaque) {
    return true;
  } else if (p is And) {
    return p.parts.any(_containsOpaque);
  } else if (p is Or) {
    return p.parts.any(_containsOpaque);
  } else if (p is Not) {
    return _containsOpaque(p.inner);
  }
  return false;
}

FuzzOutcome _target(Uint8List input, CoverageBitmap cov) {
  try {
    if (input.length < 2) {
      return const OutcomePass();
    }
    final p = _buildPred(input, 0, 3);
    final q = _buildPred(input, 1, 3);
    cov.recordEdge(p.toString().length % 32);

    // Fixed points (double application is stable).
    final sp2 = p.simplify().simplify();
    if (sp2.simplify() != sp2) {
      return const OutcomeCrash('model-divergence', ['simplify-fixpoint']);
    }
    final cp2 = p.canonicalise().canonicalise();
    if (cp2.canonicalise() != cp2) {
      return const OutcomeCrash('model-divergence', ['canonicalise-fixpoint']);
    }
    cov.recordEdge(40);

    // Lowering totality.
    if ((p.toConstraintPredicate('x') == null) != _containsOpaque(p)) {
      return const OutcomeCrash('model-divergence', ['lowering-totality']);
    }
    cov.recordEdge(41);

    // Order laws.
    final ab = p.compareTo(q);
    final ba = q.compareTo(p);
    if (ab.sign != -ba.sign || ((ab == 0) != (p == q))) {
      return const OutcomeCrash('model-divergence', ['compare-laws']);
    }
    if (p == q && p.hashCode != q.hashCode) {
      return const OutcomeCrash('model-divergence', ['hash-consistency']);
    }
    cov.recordEdge(42);

    // Display never throws and canonicalise is order free.
    final ab2 = And([p, q]).canonicalise();
    final ba2 = And([q, p]).canonicalise();
    if (ab2 != ba2) {
      return const OutcomeCrash('model-divergence', ['canonicalise-order']);
    }
    '$ab2$ba2${p.simplify()}';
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
/// 633); longer ad-hoc runs import this file and pass bigger budgets.
FuzzReport runCampaign({int maxIterations = 2000, BigInt? seed}) => fuzzTarget(
      _corpus,
      FuzzOptions(
          maxIterations: maxIterations,
          maxInputLen: 64,
          seed: seed ?? BigInt.from(633)),
      _target,
    );

void main() {
  group('fuzz campaign', () {
    test('bounded run: algebra laws hold, nothing escapes', () {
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
