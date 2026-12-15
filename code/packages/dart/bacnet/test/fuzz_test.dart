/// Hostile-input fuzz campaign for `coding_adventures_bacnet`, using
/// the in-lane `fuzz` package: raw bytes (0–255 only, so the RangeError
/// integer boundaries — pinned by committed tests — stay out of scope)
/// drive both decoders, plus both encoders over sliced requests. Only
/// [BacnetError] may escape, and every input must produce the identical
/// verdict on a second run. Fixed seed, so the campaign reproduces
/// exactly.
library;

import 'dart:io';
import 'dart:typed_data';

import 'package:coding_adventures_bacnet/bacnet.dart';
import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';

ReadPropertyRequest fuzzRequest(List<int> input) {
  final padded = [...input, 7, 0, 0, 123];
  return ReadPropertyRequest.create(
    padded[0],
    (padded[1] << 8) | padded[2],
    DeviceProperty.all[padded[3] % 8],
  );
}

String runAck(List<int> input) {
  try {
    return 'ok:${decodeReadPropertyAck(input, fuzzRequest(input))}';
  } on BacnetError catch (e) {
    return 'err:${e.debugName}';
  }
}

String runIAm(List<int> input) {
  try {
    final decoded = decodeIAm(input);
    return 'ok:${decoded.deviceInstance}';
  } on BacnetError catch (e) {
    return 'err:${e.debugName}';
  }
}

String runEncode(List<int> input) {
  final padded = [...input, 0, 0, 0, 0, 0, 0];
  try {
    final who = padded[0].isEven
        ? const WhoIsAll()
        : WhoIsRange(
            lowLimit: (padded[1] << 8) | padded[2],
            highLimit: (padded[3] << 16) | (padded[4] << 8) | padded[5],
          );
    final a = encodeWhoIs(who);
    final b = encodeReadProperty(fuzzRequest(input));
    return 'ok:${a.length}/${b.length}';
  } on BacnetError catch (e) {
    return 'err:${e.debugName}';
  }
}

FuzzOutcome target(Uint8List input, CoverageBitmap cov) {
  cov.recordEdge(input.length % 64);
  try {
    final first = '${runAck(input)}/${runIAm(input)}/${runEncode(input)}';
    cov.recordEdge(100 + (first.length % 16));
    if ('${runAck(input)}/${runIAm(input)}/${runEncode(input)}' != first) {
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
      final seeds = [
        Uint8List(0),
        Uint8List.fromList([0]),
        Uint8List.fromList([0x81, 0x0b, 0, 8, 1, 0, 0x10, 0x08]),
        Uint8List.fromList([
          0x81, 0x0a, 0, 0x14, 1, 0, 0x10, 0, //
          0xc4, 0x02, 0, 0, 123, //
          0x22, 0x05, 0xc4, 0x91, 0x03, 0x21, 0x63,
        ]),
        Uint8List.fromList([0x81, 0x0a, 0, 17, 1, 0x04]),
        Uint8List.fromList(List.filled(64, 0xFF)),
        Uint8List.fromList(List.filled(1498, 0)),
        Uint8List.fromList(List.generate(128, (i) => (i * 31 + 7) & 255)),
      ];
      final report = fuzzTarget(
        seeds,
        FuzzOptions(maxIterations: 2000, seed: BigInt.from(21409)),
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
