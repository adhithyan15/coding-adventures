/// Hostile-input fuzz campaign for `coding_adventures_coap`, using the
/// in-lane `fuzz` package: raw bytes (0–255 only, so the RangeError
/// integer boundaries — pinned by committed tests — stay out of scope)
/// drive [decodeResponse] with sliced contexts, plus [GetRequest.create]
/// and [encodeConfirmableGet] over hostile paths. Only [CoapError] may
/// escape, and every input must produce the identical verdict on a
/// second run. Fixed seed, so the campaign reproduces exactly.
library;

import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import 'package:coding_adventures_coap/coap.dart';
import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';

String runDecode(List<int> input) {
  final mid = input.isEmpty ? 0 : (input[0] << 8) | input[input.length - 1];
  final token = input.length < 3 ? [0x53] : input.sublist(1, 3);
  try {
    final decoded = decodeResponse(
      input,
      RequestContext.unchecked(mid & 0xffff, token),
    );
    return 'ok:$decoded';
  } on CoapError catch (e) {
    return 'err:${e.debugName}';
  }
}

String runEncode(List<int> input) {
  try {
    final request = GetRequest.create(latin1.decode(input));
    final bytes = encodeConfirmableGet(
      RequestContext.create(input.length & 0xffff, [input.length & 0xff]),
      request,
    );
    return 'ok:${bytes.length}';
  } on CoapError catch (e) {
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

Future<void> main(List<String> args) async {
  final suite = Suite()
    ..add('fuzz/hostile-bytes-fail-closed-and-stay-consistent', (_) {
      final seeds = [
        Uint8List(0),
        Uint8List.fromList([0]),
        Uint8List.fromList(
            [0x62, 0x45, 0x7d, 0x38, 0x53, 0x19, 0xc1, 50, 0xff, 123, 125]),
        Uint8List.fromList([0x60, 0, 0x7d, 0x38]),
        Uint8List.fromList('/sensors/temperature'.codeUnits),
        Uint8List.fromList([0x2f, 0x61, 0x00, 0x62]),
        Uint8List.fromList(List.filled(64, 0xFF)),
        Uint8List.fromList(List.generate(128, (i) => (i * 31 + 7) & 255)),
      ];
      final report = fuzzTarget(
        seeds,
        FuzzOptions(maxIterations: 2000, seed: BigInt.from(21009)),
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
