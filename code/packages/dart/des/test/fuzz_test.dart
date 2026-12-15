/// Hostile-input fuzz campaign for `coding_adventures_des`, using
/// the in-lane `fuzz` package: raw bytes (0–255 only, so the
/// RangeError integer boundaries — pinned by committed tests — stay
/// out of scope) drive block encrypt/decrypt, ECB encrypt/decrypt,
/// and the key schedule. Only [DesError] may escape, and every input
/// must produce the identical verdict on a second run. Fixed seed, so
/// the campaign reproduces exactly.
library;

import 'dart:io';
import 'dart:typed_data';

import 'package:coding_adventures_des/des.dart';
import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';

String runAll(List<int> input) {
  final padded = [...input];
  while (padded.length < 24) {
    padded.add(padded.length);
  }
  final key = padded.sublist(0, 8);
  final block = padded.sublist(8, 16);
  final blob = padded.sublist(16);
  final parts = <String>[];
  try {
    final ct = encryptBlock(block, key);
    parts.add('e:${decryptBlock(ct, key).length}');
  } on DesError catch (e) {
    parts.add('e:err:$e');
  }
  try {
    final ct = ecbEncrypt(blob, key);
    parts.add('c:${ecbDecrypt(ct, key).length}');
  } on DesError catch (e) {
    parts.add('c:err:$e');
  }
  try {
    parts.add('d:${ecbDecrypt(blob, key).length}');
  } on DesError catch (e) {
    parts.add('d:err:$e');
  }
  parts.add('k:${expandKey(key).length}');
  return parts.join('/');
}

FuzzOutcome target(Uint8List input, CoverageBitmap cov) {
  cov.recordEdge(input.length % 64);
  try {
    final first = runAll(input);
    cov.recordEdge(100 + (first.length % 16));
    if (runAll(input) != first) {
      return const OutcomeCrash('model-divergence', ['nondeterministic']);
    }
    return const OutcomePass();
  } catch (_) {
    return const OutcomeCrash('model-divergence', ['unexpected-throw']);
  }
}

Future<void> main(List<String> args) async {
  final suite = Suite()
    ..add('fuzz/hostile-bytes-fail-closed-and-stay-consistent', (_) {
      final key = [0x13, 0x34, 0x57, 0x79, 0x9b, 0xbc, 0xdf, 0xf1];
      final seeds = [
        Uint8List(0),
        Uint8List.fromList([0]),
        Uint8List.fromList(encryptBlock([1, 2, 3, 4, 5, 6, 7, 8], key)),
        Uint8List.fromList(ecbEncrypt([104, 105], key)),
        Uint8List.fromList(List.filled(64, 0xFF)),
        Uint8List.fromList(List.filled(64, 0)),
        Uint8List.fromList(List.generate(128, (i) => (i * 31 + 7) & 255)),
      ];
      final report = fuzzTarget(
        seeds,
        FuzzOptions(maxIterations: 2000, seed: BigInt.from(21809)),
        target,
      );
      if (report.crashes.isNotEmpty) {
        throw StateError(
          'fuzz crashes: ${report.crashes.take(5).join('; ')}',
        );
      }
      return const Pass();
    });
  exitCode = await runMain(suite, args);
}
