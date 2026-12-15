/// Hostile-input fuzz campaign for `coding_adventures_dsmr_p1`, using the
/// in-lane `fuzz` package: raw bytes drive [parseTelegram] and
/// [parseTelegramWithLimit] directly. Only [DsmrP1Error] may escape, and
/// every input must produce the identical verdict on a second run. Fixed
/// seed, so the campaign reproduces exactly.
library;

import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import 'package:coding_adventures_dsmr_p1/dsmr_p1.dart';
import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';

List<int> frame(String body) {
  final bytes = <int>[...utf8.encode(body), 0x21];
  final sum = crc16(bytes).toRadixString(16).toUpperCase().padLeft(4, '0');
  return [...bytes, ...utf8.encode(sum), 0x0d, 0x0a];
}

String validBody() => '/ISK5\\2MT382-1000\r\n'
    '\r\n'
    '1-3:0.2.8(50)\r\n'
    '0-0:1.0.0(101209113020W)\r\n'
    '0-0:96.1.1(4B384547303034303436333935353037)\r\n'
    '1-0:1.8.1(123456.789*kWh)\r\n'
    '1-0:1.8.2(123456.790*kWh)\r\n'
    '1-0:2.8.1(000001.001*kWh)\r\n'
    '1-0:2.8.2(000002.002*kWh)\r\n'
    '0-0:96.14.0(0002)\r\n'
    '1-0:1.7.0(01.193*kW)\r\n'
    '1-0:2.7.0(00.000*kW)\r\n';

/// Normalizes a parse verdict to a comparable string.
String run(List<int> input, [int? limit]) {
  try {
    final telegram = limit == null
        ? parseTelegram(input)
        : parseTelegramWithLimit(input, limit);
    return 'ok:${telegram.header.length}:${telegram.electricityImportKw}';
  } on DsmrP1Error catch (e) {
    return 'err:${e.debugName}';
  }
}

FuzzOutcome target(Uint8List input, CoverageBitmap cov) {
  cov.recordEdge(input.length % 64);
  try {
    final first = run(input);
    cov.recordEdge(100 + (first.length % 16));
    // The default entry point is the limited one at 8 KiB: they must agree
    // on every input, including oversized ones (both raise TooLarge).
    if (run(input, defaultMaxTelegramBytes) != first) {
      return const OutcomeCrash('model-divergence', ['limit-disagreement']);
    }
    if (run(input) != first) {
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
      final valid = frame(validBody());
      final seeds = [
        Uint8List(0),
        Uint8List.fromList([0]),
        Uint8List.fromList([0x21]),
        Uint8List.fromList(valid),
        Uint8List.fromList(valid.sublist(0, valid.length ~/ 2)),
        Uint8List.fromList(utf8.encode(validBody().replaceAll('\r\n', '\n'))),
        Uint8List.fromList(utf8.encode('!\r\n')),
        Uint8List.fromList(List.filled(64, 0xFF)),
        Uint8List.fromList(List.generate(128, (i) => (i * 31 + 7) & 255)),
      ];
      final report = fuzzTarget(
        seeds,
        FuzzOptions(maxIterations: 2000, seed: BigInt.from(20809)),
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
