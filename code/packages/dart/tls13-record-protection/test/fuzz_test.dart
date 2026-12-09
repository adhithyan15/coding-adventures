/// Fuzz campaign for `coding_adventures_tls13_record_protection`
/// over the in-lane `fuzz` package: hostile suites, framing,
/// lengths, and wire bytes must only fail in the declared
/// channel (a raw error would be a crash) and must be
/// deterministic.
library;

import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_hkdf/hkdf.dart';
import 'package:coding_adventures_tls13_cipher_suite_policy/tls13_cipher_suite_policy.dart';
import 'package:coding_adventures_tls13_inner_plaintext/tls13_inner_plaintext.dart';
import 'package:coding_adventures_tls13_record/tls13_record.dart';
import 'package:coding_adventures_tls13_record_protection/tls13_record_protection.dart';
import 'package:coding_adventures_tls13_record_protection_state/tls13_record_protection_state.dart';
import 'package:coding_adventures_tls13_traffic_key_material/tls13_traffic_key_material.dart';
import 'package:test/test.dart';

int _at(Uint8List input, int k) => input[k % input.length];

const _suites = [
  CipherSuite.tlsAes128GcmSha256,
  CipherSuite.tlsAes256GcmSha384,
  CipherSuite.tlsChacha20Poly1305Sha256,
];

const _types = [
  TlsContentType.changeCipherSpec,
  TlsContentType.alert,
  TlsContentType.handshake,
  TlsContentType.applicationData,
];

RecordProtectionState _state(CipherSuite suite, Uint8List secret) {
  final entry = CipherSuitePolicyEntry(suite, BigInt.from(8));
  final selected = CipherSuitePolicy([entry]).select(suite.wireId);
  final hash = suite == CipherSuite.tlsAes256GcmSha384
      ? FixedHkdfHash.sha384
      : FixedHkdfHash.sha256;
  final prk = HkdfPrk.importExact(hash, secret);
  final storage = TrafficKeyMaterialStorage(selected);
  return RecordProtectionState(
    deriveTrafficKeyMaterial(prk, storage),
  );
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
    final suite = _suites[b() % 3];
    final hashLen = suite == CipherSuite.tlsAes256GcmSha384 ? 48 : 32;
    // Exact hash-length secret cycled from the input.
    final secret = Uint8List.fromList(
      [for (var i = 0; i < hashLen; i++) b()],
    );
    final type = _types[b() % _types.length];
    final contentLength = b() % 70;
    final content = Uint8List.fromList(
      [for (var i = 0; i < contentLength; i++) b()],
    );
    final padding = b() % 40;
    final scratchLength = b() % 130;
    final outputLength = b() % 130;
    final openLength = b() % 130;
    final mutation = b() % 4;
    final flipAt = b() % 96;
    // Precomputed outside run(): consuming the input stream
    // inside run() would desynchronize the determinism check.
    final hostileRaw = Uint8List.fromList(
      [for (var i = 0; i < 40; i++) _at(input, 1000 + i)],
    );

    String run() {
      try {
        final ciphertextPolicy = Tls13CiphertextPolicy(1024);
        final innerPolicy = Tls13InnerPlaintextPolicy(
          [TlsContentType.handshake, TlsContentType.applicationData],
          1008,
        );
        final scratch = Uint8List(scratchLength);
        final wire = Uint8List.fromList(
          List<int>.filled(128, 0xcc),
        );
        final int used;
        try {
          used = sealTls13Record(
            _state(suite, secret),
            ciphertextPolicy,
            innerPolicy,
            Tls13Plaintext(type, content, padding),
            scratch,
            Uint8List.sublistView(
              wire,
              0,
              outputLength > 128 ? 128 : outputLength,
            ),
          );
        } on RecordProtectionError catch (e) {
          return 'seal:${e.kind.debugName}';
        }
        final record = Uint8List.sublistView(wire, 0, used);
        final Uint8List hostile;
        switch (mutation) {
          case 0:
            hostile = record;
          case 1:
            hostile = Uint8List.fromList(record);
            if (hostile.isNotEmpty) {
              hostile[flipAt % hostile.length] ^= 0x01;
            }
          case 2:
            hostile = Uint8List.sublistView(
              record,
              0,
              flipAt % (record.length + 1),
            );
          default:
            hostile = Uint8List.sublistView(hostileRaw, 0, flipAt % 40);
        }
        try {
          final opened = openTls13Record(
            _state(suite, Uint8List.fromList(secret)),
            ciphertextPolicy,
            innerPolicy,
            hostile,
            Uint8List(openLength),
          );
          final summary =
              'open:${opened.content.length}:${opened.paddingLength}';
          opened.dispose();
          return summary;
        } on RecordProtectionError catch (e) {
          return 'open:${e.kind.debugName}';
        }
      } on RecordProtectionError catch (e) {
        return 'outer:${e.kind.debugName}';
      }
    }

    final a = run();
    cov.recordEdge(a.startsWith('open:') ? 128 : 129);
    cov.recordEdge(140 + (a.hashCode & 7));
    final c = run();
    if (a != c) {
      return OutcomeCrash('flaky-route', ['determinism']);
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
/// 1796); longer ad-hoc runs import this file and pass bigger budgets.
FuzzReport runCampaign({int maxIterations = 2000, BigInt? seed}) => fuzzTarget(
      _corpus,
      FuzzOptions(
          maxIterations: maxIterations,
          maxInputLen: 96,
          seed: seed ?? BigInt.from(1796)),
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
