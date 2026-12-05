/// Hostile-input fuzz campaign for the logic-core lane over the in-lane
/// `fuzz` package: raw bytes decode (malformed sequences become U+FFFD) and
/// build atoms, strings, numbers, and shallow compounds. Unification and
/// display never throw, so the campaign asserts determinism, reflexivity,
/// and walk-idempotence instead. Fixed seed, so it reproduces exactly.
library;

import 'dart:convert';
import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_logic_core/logic_core.dart';
import 'package:test/test.dart';

/// Builds a small term deterministically from bytes (depth-capped: nested
/// compounds reuse the leaf pool, so adversarial input cannot nest deeply).
Term termFromBytes(Uint8List input, int seed) {
  final text = utf8.decode(input, allowMalformed: true);
  final leaves = <Term>[
    atom(text),
    string(text),
    intTerm(text.length),
    float(text.length.toDouble()),
    VarTerm(LogicVar.fresh('F$seed')),
  ];
  final pick = seed % 7;
  if (pick <= 2) return leaves[seed % leaves.length];
  if (pick <= 4) {
    return compound('f$seed', [
      leaves[(seed + 1) % leaves.length],
      leaves[(seed + 2) % leaves.length],
    ]);
  }
  return compound('p', [
    compound('q', [leaves[(seed + 3) % leaves.length]]),
    leaves[(seed + 4) % leaves.length],
  ]);
}

FuzzOutcome target(Uint8List input, CoverageBitmap cov) {
  cov.recordEdge(input.length % 64);
  final a = termFromBytes(input, input.length);
  final b = termFromBytes(input, input.length + 1);
  cov.recordEdge(a.toString().length % 64);

  // Display determinism.
  if (a.toString() != a.toString() || b.toString() != b.toString()) {
    return const OutcomeCrash('model-divergence', ['display-nondeterministic']);
  }
  // Reflexivity: every term unifies with itself.
  if (unify(a, a, Substitution.empty()) == null ||
      unify(b, b, Substitution.empty()) == null) {
    return const OutcomeCrash('model-divergence', ['reflexivity']);
  }
  // Success symmetry + walk-idempotence on whatever comes out.
  final fwd = unify(a, b, Substitution.empty());
  final bwd = unify(b, a, Substitution.empty());
  if ((fwd == null) != (bwd == null)) {
    return const OutcomeCrash('model-divergence', ['asymmetric']);
  }
  if (fwd != null) {
    if (fwd.walk(fwd.walk(a)) != fwd.walk(a)) {
      return const OutcomeCrash('model-divergence', ['walk-not-idempotent']);
    }
    // Extend-purity under fuzz: the original gains no binding, and the
    // new binding walks to whatever `a` walks to (`walk` chases through).
    final v = LogicVar.fresh('Z');
    final ext = fwd.extend(v.id, a);
    if (fwd.walkVar(v) != VarTerm(v) || ext.walkVar(v) != fwd.walk(a)) {
      return const OutcomeCrash('model-divergence', ['extend-impure']);
    }
  }
  return const OutcomePass();
}

void main() {
  test('fuzz hostile bytes stay consistent', () {
    final corpus = <Uint8List>[
      Uint8List.fromList('homer'.codeUnits),
      Uint8List.fromList('"quoted (string),"'.codeUnits),
      Uint8List.fromList([0, 255, 128, 200, 10, 34, 92]),
      Uint8List.fromList('father(homer,X)'.codeUnits),
      Uint8List(0),
    ];
    final report = fuzzTarget(
      corpus,
      FuzzOptions(
          maxIterations: 2000, seed: BigInt.from(31415), maxInputLen: 64),
      target,
    );
    expect(report.crashes, isEmpty,
        reason: report.crashes
            .map((c) => '${c.kind} ${c.frames} ${c.minimalInput}')
            .join('\n'));
    expect(report.iterations, equals(2000));
  });
}
