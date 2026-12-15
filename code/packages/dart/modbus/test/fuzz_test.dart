/// Hostile-input fuzz campaign for `coding_adventures_modbus`, using
/// the in-lane `fuzz` package: raw bytes (0–255 only, so the RangeError
/// integer boundaries — pinned by committed tests — stay out of scope)
/// drive both decoders, plus both encoders over sliced contexts. Only
/// [ModbusError] may escape, and every input must produce the identical
/// verdict on a second run. Fixed seed, so the campaign reproduces
/// exactly.
library;

import 'dart:io';
import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_modbus/modbus.dart';
import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';

String runRead(List<int> input) {
  final padded = [...input, 0, 0, 0, 0, 0, 0];
  final table = padded[0].isEven ? RegisterTable.holding : RegisterTable.input;
  try {
    final req = ReadRegistersRequest.create(
      table,
      (padded[1] << 8) | padded[2],
      ((padded[3] % 125) + 1),
    );
    final registers = decodeReadResponse(
      input,
      (padded[4] << 8) | padded[5],
      padded[0],
      req,
    );
    return 'ok:${registers.length}';
  } on ModbusError catch (e) {
    return 'err:${e.debugName}';
  }
}

String runIdent(List<int> input) {
  final padded = [...input, 0, 0, 0, 0, 0, 0, 0];
  try {
    final page = decodeReadDeviceIdentificationResponse(
      input,
      (padded[0] << 8) | padded[1],
      padded[2],
      padded[3] % 4,
    );
    return 'ok:${page.objects.length}';
  } on ModbusError catch (e) {
    return 'err:${e.debugName}';
  }
}

String runEncode(List<int> input) {
  final padded = [...input, 0, 0, 0, 0, 0, 0];
  try {
    final req = ReadRegistersRequest.create(
      RegisterTable.holding,
      (padded[0] << 8) | padded[1],
      ((padded[2] % 125) + 1),
    );
    final read =
        encodeReadRequest((padded[3] << 8) | padded[4], padded[5], req);
    var ident = 'skip';
    try {
      ident =
          '${encodeReadDeviceIdentificationRequest(9, 0x11, padded[0] % 4).length}';
    } on ModbusError catch (e) {
      ident = 'err:${e.debugName}';
    }
    return 'ok:${read.length}/$ident';
  } on ModbusError catch (e) {
    return 'err:${e.debugName}';
  }
}

FuzzOutcome target(Uint8List input, CoverageBitmap cov) {
  cov.recordEdge(input.length % 64);
  try {
    final first = '${runRead(input)}/${runIdent(input)}/${runEncode(input)}';
    cov.recordEdge(100 + (first.length % 16));
    if ('${runRead(input)}/${runIdent(input)}/${runEncode(input)}' != first) {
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
        Uint8List.fromList([0, 1, 0, 0, 0, 5, 0x11, 0x03, 2, 0, 9]),
        Uint8List.fromList([
          0, 9, 0, 0, 0, 14, 0x11, 0x2b, 0x0e, 0x01, 0x01, 0, 0, 1, //
          0, 4, 65, 99, 109, 101,
        ]),
        Uint8List.fromList([0, 7, 0, 0, 0, 3, 1, 0x84, 2]),
        Uint8List.fromList(List.filled(64, 0xFF)),
        Uint8List.fromList(List.filled(261, 0)),
        Uint8List.fromList(List.generate(128, (i) => (i * 31 + 7) & 255)),
      ];
      final report = fuzzTarget(
        seeds,
        FuzzOptions(maxIterations: 2000, seed: BigInt.from(21209)),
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
