/// Fuzz campaign for `coding_adventures_x509_name_comparison`,
/// using the in-lane `fuzz` package: hostile bytes choose name
/// pairs, and the model asserts comparison never throws, stays
/// deterministic, and obeys reflexivity and symmetry under an
/// exact-value policy. Fixed seed, so the campaign reproduces
/// exactly.
library;

import 'dart:typed_data';

import 'package:coding_adventures_der_asn1/der_asn1.dart';
import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_x509_name/x509_name.dart';
import 'package:coding_adventures_x509_name_comparison/x509_name_comparison.dart';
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

bool _bytesEqual(Uint8List a, Uint8List b) {
  if (a.length != b.length) {
    return false;
  }
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) {
      return false;
    }
  }
  return true;
}

bool _exactValue(
        X509AttributeTypeAndValue left, X509AttributeTypeAndValue right) =>
    _bytesEqual(left.value.encoded, right.value.encoded);

X509Name? _tryDecode(Uint8List bytes) {
  try {
    final decoder = Asn1Decoder();
    return decodeX509Name(decoder, decoder.decodeExact(bytes));
  } on Asn1Exception {
    return null;
  } on X509NameError {
    return null;
  }
}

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
    // Two names: structured pairs often, raw bytes sometimes.
    Uint8List side() {
      if (b() % 100 < 70) {
        final rdnCount = b() % 4;
        final contents = <int>[];
        for (var r = 0; r < rdnCount; r++) {
          final attrCount = 1 + (b() % 3);
          final attrs = <int>[];
          for (var a = 0; a < attrCount; a++) {
            final oid = [0x55, 0x04, b() % 8];
            final vlen = b() % 6;
            attrs.addAll(_der(0x30, [
              ..._der(0x06, oid),
              ..._der(b().isEven ? 0x0c : 0x13,
                  [for (var i = 0; i < vlen; i++) b()]),
            ]));
          }
          // DER SET order: sort member encodings.
          final members = <Uint8List>[];
          var at = 0;
          final raw = Uint8List.fromList(attrs);
          while (at < raw.length) {
            // Members are short-form; resync on total length.
            if (at + 2 > raw.length) {
              break;
            }
            final total = 2 + raw[at + 1];
            if (at + total > raw.length) {
              break;
            }
            members.add(Uint8List.sublistView(raw, at, at + total));
            at += total;
          }
          members.sort((x, y) {
            for (var i = 0; i < x.length && i < y.length; i++) {
              if (x[i] != y[i]) {
                return x[i].compareTo(y[i]);
              }
            }
            return x.length.compareTo(y.length);
          });
          contents.addAll(_der(0x31, [for (final m in members) ...m]));
        }
        return _der(0x30, contents);
      }
      final len = b() % 64;
      return Uint8List.fromList([for (var i = 0; i < len; i++) b()]);
    }

    final leftBytes = side();
    final rightBytes = side();
    cov.recordEdge(32 + (leftBytes.length % 32));
    cov.recordEdge(64 + (rightBytes.length % 32));

    String run() {
      final left = _tryDecode(leftBytes);
      final right = _tryDecode(rightBytes);
      if (left == null || right == null) {
        return 'skip:${left == null}:${right == null}';
      }
      final ab = compareX509NamesBy(left, right, _exactValue);
      final ba = compareX509NamesBy(right, left, _exactValue);
      if (ab != ba) {
        throw StateError('asymmetric comparison');
      }
      if (!compareX509NamesBy(left, left, _exactValue) ||
          !compareX509NamesBy(right, right, _exactValue)) {
        throw StateError('reflexivity drift');
      }
      return 'ok:$ab';
    }

    final a = run();
    cov.recordEdge(a.startsWith('ok:') ? 128 : 129);
    final c = run();
    if (a != c) {
      return OutcomeCrash('flaky-compare', ['determinism']);
    }
    return const OutcomePass();
  } on StateError catch (e) {
    return OutcomeCrash(e.message, ['model']);
  } catch (e) {
    return OutcomeCrash(e.runtimeType.toString(), ['fuzz-target']);
  }
}

List<Uint8List> get _corpus => [
      Uint8List(0),
      Uint8List.fromList([0x30, 0x00]),
      Uint8List.fromList([
        0x30, 0x0f, 0x31, 0x0d, 0x30, 0x0b, 0x06, 0x03, 0x55, 0x04, 0x03,
        0x0c, 0x01, 0x41, //
      ]),
      Uint8List.fromList(List<int>.filled(24, 0x30)),
      Uint8List.fromList(List<int>.generate(40, (i) => 0x30 + (i % 8))),
    ];

/// Runs the campaign over [_corpus] with [_target].
///
/// The committed test uses the defaults (2,000 iterations, seed
/// 1236); longer ad-hoc runs import this file and pass bigger budgets.
FuzzReport runCampaign({int maxIterations = 2000, BigInt? seed}) => fuzzTarget(
      _corpus,
      FuzzOptions(
          maxIterations: maxIterations,
          maxInputLen: 96,
          seed: seed ?? BigInt.from(1236)),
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
