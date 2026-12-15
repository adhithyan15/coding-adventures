/// Hostile-input fuzz campaign for `coding_adventures_ipp`, using
/// the in-lane `fuzz` package: raw bytes drive the response decoder,
/// and sliced inputs drive the request encoder over derived URIs and
/// ids. Only [IppProtocolError] may escape, and every input must
/// produce the identical verdict on a second run. Fixed seed, so the
/// campaign reproduces exactly.
library;

import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_ipp/ipp.dart';
import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';

String runDecode(List<int> input) {
  try {
    final d = decodeGetPrinterAttributesResponse(input, 9);
    return 'ok:${d.printerName.length}:${d.printerState.code}:'
        '${d.printerStateReasons.length}:${d.queuedJobCount}';
  } on IppProtocolError catch (e) {
    return 'err:${e.debugName}';
  }
}

String runEncode(List<int> input) {
  final padded = [...input, 7, 0, 0, 9];
  final id =
      (padded[0] << 24) | (padded[1] << 16) | (padded[2] << 8) | padded[3];
  final tail = padded.sublist(4);
  final uri = 'ipp://${String.fromCharCodes(tail.take(48))}';
  try {
    final bytes = encodeGetPrinterAttributes(id, uri);
    return 'ok:${bytes.length}';
  } on IppProtocolError catch (e) {
    return 'err:${e.debugName}';
  }
}

FuzzOutcome target(Uint8List input, CoverageBitmap cov) {
  cov.recordEdge(input.length % 64);
  try {
    final first = '${runDecode(input)}/${runEncode(input)}';
    cov.recordEdge(100 + (first.length % 16));
    if ('${runDecode(input)}/${runEncode(input)}' != first) {
      return const OutcomeCrash('model-divergence', ['nondeterministic']);
    }
    return const OutcomePass();
  } catch (_) {
    return const OutcomeCrash('model-divergence', ['unexpected-throw']);
  }
}

List<int> seedResponse() {
  final bytes = <int>[1, 1, 0, 0, 0, 0, 0, 9, 0x01];
  void push(int tag, String name, List<int> value) {
    final nameBytes = utf8.encode(name);
    bytes
      ..add(tag)
      ..add((nameBytes.length >> 8) & 0xff)
      ..add(nameBytes.length & 0xff)
      ..addAll(nameBytes)
      ..add((value.length >> 8) & 0xff)
      ..add(value.length & 0xff)
      ..addAll(value);
  }

  push(0x47, 'attributes-charset', utf8.encode('utf-8'));
  push(0x48, 'attributes-natural-language', utf8.encode('en-us'));
  bytes.add(0x04);
  push(0x42, 'printer-name', utf8.encode('Office'));
  push(0x44, 'printer-state-reasons', utf8.encode('none'));
  push(0x41, 'printer-make-and-model', utf8.encode('Example Laser 2'));
  push(0x23, 'printer-state', [0, 0, 0, 3]);
  push(0x22, 'printer-is-accepting-jobs', [1]);
  push(0x21, 'queued-job-count', [0, 0, 0, 2]);
  push(0x21, 'printer-up-time', [0, 0, 0, 90]);
  bytes.add(0x03);
  return bytes;
}

Future<void> main(List<String> args) async {
  final suite = Suite()
    ..add('fuzz/hostile-bytes-fail-closed-and-stay-consistent', (_) {
      final seeds = [
        Uint8List(0),
        Uint8List.fromList([0]),
        Uint8List.fromList([1, 1, 0, 0, 0, 0, 0, 9]),
        Uint8List.fromList(seedResponse()),
        Uint8List.fromList(seedResponse().sublist(0, 40)),
        Uint8List.fromList([
          ...encodeGetPrinterAttributes(7, 'ipp://127.0.0.1:631/ipp/print'),
        ]),
        Uint8List.fromList(List.filled(64, 0xFF)),
        Uint8List.fromList(List.filled(1498, 0)),
        Uint8List.fromList(List.generate(128, (i) => (i * 31 + 7) & 255)),
      ];
      final report = fuzzTarget(
        seeds,
        FuzzOptions(maxIterations: 2000, seed: BigInt.from(21509)),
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
