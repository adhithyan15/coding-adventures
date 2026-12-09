/// Fuzz campaign for `coding_adventures_tls13_traffic_key_material`
/// over the in-lane `fuzz` package: hostile secrets must only
/// fail in the declared channel (a raw error would be a crash)
/// and must be deterministic.
library;

import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_hkdf/hkdf.dart';
import 'package:coding_adventures_tls13_cipher_suite_policy/tls13_cipher_suite_policy.dart';
import 'package:coding_adventures_tls13_traffic_key_material/tls13_traffic_key_material.dart';
import 'package:test/test.dart';

int _at(Uint8List input, int k) => input[k % input.length];

const _suites = [
  CipherSuite.tlsAes128GcmSha256,
  CipherSuite.tlsAes256GcmSha384,
  CipherSuite.tlsChacha20Poly1305Sha256,
];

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
    final suite = _suites[b() % 3];
    final fixedHash = suite.parameters.hkdfHash == HkdfHash.sha384
        ? FixedHkdfHash.sha384
        : FixedHkdfHash.sha256;
    // Exact hash-length secret cycled from the input; the PRK
    // import below is infallible by construction.
    final secret = Uint8List.fromList(
      [for (var i = 0; i < fixedHash.hashLen; i++) b()],
    );
    final wrongHash = b() % 2 == 0;
    final limit = BigInt.from(
      1 + ((b() | (b() << 8) | (b() << 16)) % 0x1000000),
    );

    String run() {
      try {
        final entry = CipherSuitePolicyEntry(suite, limit);
        final selected = CipherSuitePolicy([entry]).select(suite.wireId);
        final prkHash = wrongHash
            ? (fixedHash == FixedHkdfHash.sha384
                ? FixedHkdfHash.sha256
                : FixedHkdfHash.sha384)
            : fixedHash;
        final prkBytes = Uint8List.fromList([
          for (var i = 0; i < prkHash.hashLen; i++) secret[i % secret.length],
        ]);
        final storage = TrafficKeyMaterialStorage(selected);
        final material = deriveTrafficKeyMaterial(
          HkdfPrk.importExact(prkHash, prkBytes),
          storage,
        );
        var checksum = material.key.length + material.iv.length;
        checksum += material.key[0] + material.iv[0];
        // Re-derive with the flipped hash, then dispose.
        try {
          final flipped = fixedHash == FixedHkdfHash.sha384
              ? FixedHkdfHash.sha256
              : FixedHkdfHash.sha384;
          final again = deriveTrafficKeyMaterial(
            HkdfPrk.importExact(
              flipped,
              Uint8List.fromList([
                for (var i = 0; i < flipped.hashLen; i++)
                  secret[i % secret.length],
              ]),
            ),
            storage,
          );
          checksum += again.key[0];
        } on TrafficKeyMaterialError catch (e) {
          checksum += e.debugName.length;
        }
        storage.dispose();
        return 'ok:$checksum';
      } on TrafficKeyMaterialError catch (e) {
        return 'material:${e.debugName}';
      }
    }

    final a = run();
    cov.recordEdge(a.startsWith('ok:') ? 128 : 129);
    cov.recordEdge(140 + (a.hashCode & 7));
    final c = run();
    if (a != c) {
      return OutcomeCrash('flaky-derive', ['determinism']);
    }
    return const OutcomePass();
  } catch (e) {
    return OutcomeCrash(e.runtimeType.toString(), ['fuzz-target']);
  }
}

List<Uint8List> get _corpus => [
      Uint8List(0),
      Uint8List.fromList([1]),
      Uint8List.fromList(List<int>.filled(32, 0x42)),
      Uint8List.fromList(List<int>.filled(48, 0xff)),
      Uint8List.fromList(List<int>.generate(64, (i) => (i * 5) & 0xff)),
    ];

/// Runs the campaign over [_corpus] with [_target].
///
/// The committed test uses the defaults (2,000 iterations, seed
/// 1756); longer ad-hoc runs import this file and pass bigger budgets.
FuzzReport runCampaign({int maxIterations = 2000, BigInt? seed}) => fuzzTarget(
      _corpus,
      FuzzOptions(
          maxIterations: maxIterations,
          maxInputLen: 96,
          seed: seed ?? BigInt.from(1756)),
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
