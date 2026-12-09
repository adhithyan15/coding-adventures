/// Fuzz campaign for
/// `coding_adventures_tls13_extension_context_policy` over
/// the in-lane `fuzz` package: hostile rule tables and
/// blocks must only fail in declared channels and must be
/// deterministic.
library;

import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_tls13_extension_block/tls13_extension_block.dart';
import 'package:coding_adventures_tls13_extension_context_policy/tls13_extension_context_policy.dart';
import 'package:test/test.dart';

int _at(Uint8List input, int k) => input[k % input.length];

FuzzOutcome _target(Uint8List input, CoverageBitmap cov) {
  if (input.isEmpty) {
    return const OutcomePass();
  }
  cov.recordEdge(input[0] % 32);
  var j = 0;
  int b() {
    final v = _at(input, j);
    j++;
    return v;
  }

  try {
    var ruleCount = b() % 12;
    if (b() % 8 == 0) {
      ruleCount = 64 + (b() % 8);
    }
    final rules = <ExtensionContextRule>[];
    for (var i = 0; i < ruleCount; i++) {
      final type = (b() << 8) | b();
      var contexts = const ExtensionContextSet.empty();
      final bits = b() % 128;
      for (var bit = 0; bit < 7; bit++) {
        if ((bits >> bit) & 1 == 1) {
          contexts = contexts.withContext(ExtensionContext.values[bit]);
        }
      }
      rules.add(ExtensionContextRule(type, contexts));
    }
    final context = ServerExtensionContext.values[b() % 6];

    Uint8List block() {
      final count = b() % 9;
      final withData = b() % 2 == 0;
      final payload = <int>[];
      for (var i = 0; i < count; i++) {
        final type = (b() << 8) | b();
        payload.addAll([(type >> 8) & 0xff, type & 0xff]);
        if (withData) {
          final data = [b(), b(), b()];
          payload.addAll([0, data.length, ...data]);
        } else {
          payload.addAll([0, 0]);
        }
      }
      return Uint8List.fromList([0, payload.length, ...payload]);
    }

    final serverBytes = block();
    final offerBytes = block();

    String run() {
      try {
        final policy = ExtensionContextPolicy(rules);
        try {
          final server = decodeExtensionBlock(
            serverBytes,
            ExtensionBlockLimits(0xffff, 64),
          );
          final offer = decodeExtensionBlock(
            offerBytes,
            ExtensionBlockLimits(0xffff, 64),
          );
          try {
            policy.validateServerMessage(context, server, offer);
            return 'ok';
          } on ExtensionContextPolicyError catch (e) {
            return 'policy:${e.debugName}';
          }
        } on ExtensionBlockError {
          return 'dep';
        }
      } on ExtensionContextPolicyError catch (e) {
        return 'constr:${e.debugName}';
      }
    }

    final a = run();
    cov.recordEdge(a.startsWith('ok') ? 128 : 129);
    cov.recordEdge(140 + (a.hashCode & 7));
    final c = run();
    if (a != c) {
      return OutcomeCrash('flaky-validate', ['determinism']);
    }
    return const OutcomePass();
  } catch (e) {
    return OutcomeCrash(e.runtimeType.toString(), ['fuzz-target']);
  }
}

List<Uint8List> get _corpus => [
      Uint8List(0),
      Uint8List.fromList([0, 0]),
      Uint8List.fromList([1, 0, 0, 41, 3, 0, 0, 0, 4, 0, 0, 0, 0]),
      Uint8List.fromList(List<int>.filled(20, 0xff)),
      Uint8List.fromList(List<int>.generate(32, (i) => i * 5)),
    ];

/// Runs the campaign over [_corpus] with [_target].
///
/// The committed test uses the defaults (2,000 iterations, seed
/// 1596); longer ad-hoc runs import this file and pass bigger budgets.
FuzzReport runCampaign({int maxIterations = 2000, BigInt? seed}) => fuzzTarget(
      _corpus,
      FuzzOptions(
          maxIterations: maxIterations,
          maxInputLen: 96,
          seed: seed ?? BigInt.from(1596)),
      _target,
    );

void main() {
  group('fuzz campaign', () {
    test('bounded run: total, deterministic, well-formed', () {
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
