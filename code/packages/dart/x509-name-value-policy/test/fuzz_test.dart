/// Fuzz campaign for `coding_adventures_x509_name_value_policy`,
/// using the in-lane `fuzz` package: hostile bytes choose
/// policies and name pairs, and the model asserts definition
/// only ever throws [X509NameValuePolicyDefinitionError],
/// comparison only ever throws [X509NameValueComparisonError],
/// and both stay deterministic. Fixed seed, so the campaign
/// reproduces exactly.
library;

import 'dart:typed_data';

import 'package:coding_adventures_der_asn1/der_asn1.dart';
import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_x509_name/x509_name.dart';
import 'package:coding_adventures_x509_name_value_policy/x509_name_value_policy.dart';
import 'package:test/test.dart';

int _at(Uint8List input, int k) => input[k % input.length];

Uint8List _der(int tag, List<int> value) {
  final length = value.length;
  final header = <int>[tag];
  if (length <= 127) {
    header.add(length);
  } else if (length <= 255) {
    header.addAll([0x81, length]);
  } else {
    header.addAll([0x82, length >> 8, length & 0xff]);
  }
  return Uint8List.fromList([...header, ...value]);
}

String _hex(Uint8List bytes) =>
    bytes.map((b) => b.toRadixString(16).padLeft(2, '0')).join();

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
    // Policy: a few small-arc entries with random rules.
    final entryCount = b() % 5;
    final entries = <X509NameValuePolicyEntry>[];
    for (var i = 0; i < entryCount; i++) {
      final arcCount = b() % 4;
      final arcs = [for (var k = 0; k < arcCount; k++) BigInt.from(b() % 40)];
      entries.add(X509NameValuePolicyEntry(
          arcs,
          b().isEven
              ? X509NameValueComparisonRule.exactDer
              : X509NameValueComparisonRule.directoryStringScalar));
    }
    // Name pair: structured RDNs over hostile bytes.
    Uint8List side() {
      final rdnCount = b() % 3;
      final rdns = <int>[];
      for (var r = 0; r < rdnCount; r++) {
        final attrCount = b() % 4;
        final attrs = <int>[];
        for (var a = 0; a < attrCount; a++) {
          final oid = [0x55, 0x04, b() % 8];
          final vtag = [0x0c, 0x13, 0x14][b() % 3];
          final vlen = b() % 8;
          attrs.addAll(_der(0x30, [
            ..._der(0x06, oid),
            ..._der(vtag, [for (var i = 0; i < vlen; i++) b()]),
          ]));
        }
        // DER SET order by sorting member encodings.
        final members = <Uint8List>[];
        final raw = Uint8List.fromList(attrs);
        var at = 0;
        while (at + 2 <= raw.length) {
          final total = 2 + raw[at + 1];
          if (at + total > raw.length) {
            break;
          }
          members.add(Uint8List.sublistView(raw, at, at + total));
          at += total;
        }
        members.sort((x, y) => _hex(x).compareTo(_hex(y)));
        rdns.addAll(_der(0x31, [for (final m in members) ...m]));
      }
      return _der(0x30, rdns);
    }

    final leftBytes = side();
    final rightBytes = side();
    cov.recordEdge(32 + (entryCount % 32));
    cov.recordEdge(64 + ((leftBytes.length + rightBytes.length) % 32));

    String run() {
      late final X509NameValuePolicy policy;
      try {
        policy = X509NameValuePolicy(entries);
      } on X509NameValuePolicyDefinitionError catch (e) {
        return 'def:$e';
      }
      X509Name? left;
      X509Name? right;
      try {
        left =
            decodeX509Name(Asn1Decoder(), Asn1Decoder().decodeExact(leftBytes));
        right = decodeX509Name(
            Asn1Decoder(), Asn1Decoder().decodeExact(rightBytes));
      } on Asn1Exception catch (e) {
        return 'root:${e.kind}:${e.offset}';
      } on X509NameError catch (e) {
        return 'name:$e';
      }
      try {
        final verdict = policy.compareNames(left, right);
        final mirror = policy.compareNames(right, left);
        // Success is symmetric (multiset equality under
        // symmetric callbacks); failures may differ by
        // preflight order and take the error channel instead.
        if (verdict != mirror) {
          throw StateError('asymmetric success');
        }
        return 'ok:$verdict';
      } on X509NameValueComparisonError catch (e) {
        return 'err:$e';
      }
    }

    final a = run();
    cov.recordEdge(a.startsWith('ok:') ? 128 : 129);
    final c = run();
    if (a != c) {
      return OutcomeCrash('flaky-compare', ['determinism']);
    }
    // Success symmetry is model-checked separately: rerun and
    // require the verdict pair to be consistent.
    return const OutcomePass();
  } on StateError catch (e) {
    return OutcomeCrash(e.message, ['model']);
  } catch (e) {
    return OutcomeCrash(e.runtimeType.toString(), ['fuzz-target']);
  }
}

List<Uint8List> get _corpus => [
      Uint8List(0),
      Uint8List.fromList([1, 2, 5, 4, 3]),
      Uint8List.fromList(List<int>.generate(32, (i) => i)),
      Uint8List.fromList(List<int>.filled(24, 0x30)),
    ];

/// Runs the campaign over [_corpus] with [_target].
///
/// The committed test uses the defaults (2,000 iterations, seed
/// 1246); longer ad-hoc runs import this file and pass bigger budgets.
FuzzReport runCampaign({int maxIterations = 2000, BigInt? seed}) => fuzzTarget(
      _corpus,
      FuzzOptions(
          maxIterations: maxIterations,
          maxInputLen: 96,
          seed: seed ?? BigInt.from(1246)),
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
