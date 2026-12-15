/// Hostile-input fuzz campaign for `coding_adventures_zwave`, using
/// the in-lane `fuzz` package: raw bytes (0–255 only, so the
/// RangeError integer boundaries — pinned by committed tests — stay
/// out of scope) drive both frame parsers, plus the encoders over
/// sliced values. Only [ZWaveError] may escape, and every input must
/// produce the identical verdict on a second run. Fixed seed, so the
/// campaign reproduces exactly.
library;

import 'dart:io';
import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_zwave/zwave.dart';
import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';

String runParsers(List<int> input) {
  String serial;
  try {
    final f = SerialFrame.parse(input);
    serial = 'ok:${f.functionId}:${f.payload.length}';
  } on ZWaveError catch (e) {
    serial = 'err:${e.debugName}';
  }
  String command;
  try {
    final f = CommandClassFrame.parse(input);
    command = 'ok:${f.commandClassId.value}:${f.commandId}:${f.payload.length}';
  } on ZWaveError catch (e) {
    command = 'err:${e.debugName}';
  }
  return '$serial/$command';
}

String runEncoders(List<int> input) {
  final padded = [...input];
  while (padded.length < 40) {
    padded.add(padded.length);
  }
  final serial = SerialFrame(
    padded[0].isEven ? SerialFrameType.request : SerialFrameType.response,
    padded[1],
    padded.sublist(2, 2 + (padded[3] % 32)),
  );
  final command = CommandClassFrame(
    CommandClassId((padded[4] << 8) | padded[5]),
    padded[6],
    padded.sublist(7, 7 + (padded[0] % 16)),
  );
  try {
    final a = serial.encode();
    final b = command.encode();
    return 'ok:${a.length}:${b.length}';
  } on ZWaveError catch (e) {
    return 'err:${e.debugName}';
  }
}

FuzzOutcome target(Uint8List input, CoverageBitmap cov) {
  cov.recordEdge(input.length % 64);
  try {
    final first = '${runParsers(input)}/${runEncoders(input)}';
    cov.recordEdge(100 + (first.length % 16));
    if ('${runParsers(input)}/${runEncoders(input)}' != first) {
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
      final serial =
          SerialFrame(SerialFrameType.request, 0x13, [0x02, 0x25, 0x01])
              .encode();
      final seeds = [
        Uint8List(0),
        Uint8List.fromList([0]),
        Uint8List.fromList(serial),
        Uint8List.fromList(serial.sublist(0, 5)),
        Uint8List.fromList(
            CommandClassFrame(CommandClassId.switchBinary, 0x01, [0xff])
                .encode()),
        Uint8List.fromList([0xf1]),
        Uint8List.fromList(List.filled(64, 0xFF)),
        Uint8List.fromList(List.filled(300, 0)),
        Uint8List.fromList(List.generate(128, (i) => (i * 31 + 7) & 255)),
      ];
      final report = fuzzTarget(
        seeds,
        FuzzOptions(maxIterations: 2000, seed: BigInt.from(21709)),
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
