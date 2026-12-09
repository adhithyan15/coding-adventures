/// Fuzz campaign for `coding_adventures_tls13_record_protection_state`
/// over the in-lane `fuzz` package: hostile secrets, ceilings,
/// and reserve counts must only fail in the declared channel (a
/// raw error would be a crash) and must be deterministic.
library;

import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_hkdf/hkdf.dart';
import 'package:coding_adventures_tls13_cipher_suite_policy/tls13_cipher_suite_policy.dart';
import 'package:coding_adventures_tls13_record_protection_state/tls13_record_protection_state.dart';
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
    // Exact hash-length secret cycled from the input.
    final secret = Uint8List.fromList(
      [for (var i = 0; i < fixedHash.hashLen; i++) b()],
    );
    // Small ceilings usually; chacha sometimes probes the
    // int64 gate and the u64 top.
    final BigInt limit;
    if (suite == CipherSuite.tlsChacha20Poly1305Sha256 && b() % 4 == 0) {
      final pick = b() % 4;
      limit = switch (pick) {
        0 => BigInt.from(maxSequencedRecords),
        1 => BigInt.from(maxSequencedRecords) + BigInt.one,
        2 => BigInt.parse('18446744073709551615') - BigInt.from(b()),
        _ => BigInt.from(1 + (b() % 64)),
      };
    } else {
      limit = BigInt.from(1 + (b() % 64));
    }
    // Bounded reserves: huge ceilings never loop to exhaustion.
    final reserves = b() % 70;

    String run() {
      try {
        final entry = CipherSuitePolicyEntry(suite, limit);
        final selected = CipherSuitePolicy([entry]).select(suite.wireId);
        final prk = HkdfPrk.importExact(fixedHash, secret);
        final storage = TrafficKeyMaterialStorage(selected);
        final material = deriveTrafficKeyMaterial(prk, storage);
        final state = RecordProtectionState(material);
        final nonces = <String>[];
        var exhausted = 0;
        for (var i = 0; i < reserves; i++) {
          try {
            final reservation = state.reserveNext();
            nonces.add(reservation.nonce.join(','));
          } on RecordProtectionStateError catch (e) {
            if (e != RecordProtectionStateError.sequenceExhausted) {
              return 'mid:${e.debugName}';
            }
            exhausted++;
          }
        }
        final tail = nonces.isEmpty ? '-' : nonces.last;
        return 'ok:${state.recordsUsed}:${state.remainingRecords}:$exhausted:$tail';
      } on RecordProtectionStateError catch (e) {
        return 'state:${e.debugName}';
      }
    }

    final a = run();
    cov.recordEdge(a.startsWith('ok:') ? 128 : 129);
    cov.recordEdge(140 + (a.hashCode & 7));
    final c = run();
    if (a != c) {
      return OutcomeCrash('flaky-reserve', ['determinism']);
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
/// 1766); longer ad-hoc runs import this file and pass bigger budgets.
FuzzReport runCampaign({int maxIterations = 2000, BigInt? seed}) => fuzzTarget(
      _corpus,
      FuzzOptions(
          maxIterations: maxIterations,
          maxInputLen: 96,
          seed: seed ?? BigInt.from(1766)),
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
