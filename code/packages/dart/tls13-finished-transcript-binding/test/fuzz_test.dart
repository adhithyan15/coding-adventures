/// Fuzz campaign for
/// `coding_adventures_tls13_finished_transcript_binding`,
/// using the in-lane `fuzz` package: hostile bytes drive
/// transcript framing, suite selection, key derivation, and
/// peer-data verification through both forms. The model
/// asserts only the documented errors ever escape, verdicts
/// stay deterministic, and successful evidence binds the
/// exact inputs. Fixed seed, so the campaign reproduces
/// exactly.
library;

import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_hkdf/hkdf.dart';
import 'package:coding_adventures_tls13_cipher_suite_policy/tls13_cipher_suite_policy.dart';
import 'package:coding_adventures_tls13_finished/tls13_finished.dart';
import 'package:coding_adventures_tls13_finished_transcript_binding/tls13_finished_transcript_binding.dart';
import 'package:coding_adventures_tls13_transcript/tls13_transcript.dart';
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
    final transcriptSuite = _suites[b() % _suites.length];
    final keySuite = _suites[b() % _suites.length];
    final role = b() % 2 == 0 ? FinishedRole.client : FinishedRole.server;
    final transcriptLength = b() % 24;
    final transcriptBytes = Uint8List.fromList(
      [for (var i = 0; i < transcriptLength; i++) b()],
    );
    final prkLength = [31, 32, 33, 47, 48, 49][b() % 6];
    final prkBytes = Uint8List.fromList(
      [for (var i = 0; i < prkLength; i++) b()],
    );
    final prkHash = b() % 2 == 0 ? FixedHkdfHash.sha256 : FixedHkdfHash.sha384;
    final peerLength = [31, 32, 33, 47, 48, 49][b() % 6];
    final peerBytes = Uint8List.fromList(
      [for (var i = 0; i < peerLength; i++) b()],
    );
    final owned = b() % 2 == 0;
    cov.recordEdge(32 + transcriptLength + peerLength);

    String run() {
      try {
        final pending = PendingTls13Transcript(TranscriptPolicy(1024));
        pending.update(Uint8List.fromList(transcriptBytes));
        final transcript = pending.select(
          _authorize(transcriptSuite),
        );
        final prk = HkdfPrk.importExact(prkHash, prkBytes);
        final key = deriveFinishedKey(
          prk,
          FinishedKeyStorage(_authorize(keySuite), role),
        );
        if (owned) {
          final verified = verifyOwnedTranscriptBoundFinished(
            transcript,
            key,
            Uint8List.fromList(peerBytes),
          );
          return 'ok:$verified';
        } else {
          final verified = verifyTranscriptBoundFinished(
            transcript,
            key,
            Uint8List.fromList(peerBytes),
          );
          return 'ok:$verified';
        }
      } on TranscriptBoundFinishedError catch (e) {
        return 'err:$e';
      } on TranscriptError catch (e) {
        return 'terr:$e';
      } on HkdfPrkImportError catch (e) {
        return 'prk:$e';
      } on FinishedError catch (e) {
        return 'fin:$e';
      }
    }

    final a = run();
    cov.recordEdge(a.startsWith('ok:') ? 128 : 129);
    final c = run();
    if (a != c) {
      return OutcomeCrash('flaky-binding', ['determinism']);
    }
    if (a.startsWith('ok:')) {
      // Successful evidence binds the exact inputs: rebuild
      // and check the suite, role, and snapshot linkage.
      final pending = PendingTls13Transcript(TranscriptPolicy(1024));
      pending.update(Uint8List.fromList(transcriptBytes));
      final transcript = pending.select(_authorize(transcriptSuite));
      final prk = HkdfPrk.importExact(prkHash, Uint8List.fromList(prkBytes));
      final key = deriveFinishedKey(
        prk,
        FinishedKeyStorage(_authorize(keySuite), role),
      );
      final verified = owned
          ? verifyOwnedTranscriptBoundFinished(
              transcript,
              key,
              Uint8List.fromList(peerBytes),
            ).verification
          : verifyTranscriptBoundFinished(
              transcript,
              key,
              Uint8List.fromList(peerBytes),
            ).verification;
      if (verified.selectedSuite.parameters.suite != keySuite ||
          verified.role != role ||
          verified.transcriptHash.length !=
              transcript.snapshot().asBytes().length) {
        return OutcomeCrash('evidence-drift', ['model']);
      }
      for (var i = 0; i < verified.transcriptHash.length; i++) {
        if (verified.transcriptHash[i] != transcript.snapshot().asBytes()[i]) {
          return OutcomeCrash('evidence-drift', ['model']);
        }
      }
    }
    return const OutcomePass();
  } catch (e) {
    return OutcomeCrash(e.runtimeType.toString(), ['fuzz-target']);
  }
}

SelectedCipherSuite _authorize(CipherSuite suite) {
  final entry = CipherSuitePolicyEntry(suite, BigInt.from(1024));
  return CipherSuitePolicy([entry]).select(suite.wireId);
}

List<Uint8List> get _corpus => [
      Uint8List(0),
      Uint8List.fromList([0, 0, 0, 1, 2, 3]),
      Uint8List.fromList(List<int>.filled(20, 0xff)),
      Uint8List.fromList(List<int>.generate(32, (i) => i * 5)),
      Uint8List.fromList(List<int>.filled(48, 0x42)),
    ];

/// Runs the campaign over [_corpus] with [_target].
///
/// The committed test uses the defaults (2,000 iterations, seed
/// 1576); longer ad-hoc runs import this file and pass bigger budgets.
FuzzReport runCampaign({int maxIterations = 2000, BigInt? seed}) => fuzzTarget(
      _corpus,
      FuzzOptions(
          maxIterations: maxIterations,
          maxInputLen: 96,
          seed: seed ?? BigInt.from(1576)),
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
