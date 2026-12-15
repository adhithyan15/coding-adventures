/// Hostile-input fuzz campaign for `coding_adventures_knxnet_ip`, using
/// the in-lane `fuzz` package: raw bytes (0–255 only, so the RangeError
/// integer boundaries — pinned by committed tests — stay out of scope)
/// drive [decodeSearchResponse], plus [encodeSearchRequest] over sliced
/// endpoints. Only [KnxnetIpError] may escape, and every input must
/// produce the identical verdict on a second run. Fixed seed, so the
/// campaign reproduces exactly.
library;

import 'dart:io';
import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_knxnet_ip/knxnet_ip.dart';
import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';

String runDecode(List<int> input) {
  try {
    final decoded = decodeSearchResponse(input);
    return 'ok:${decoded.friendlyName}:${decoded.supportedServiceFamilies.length}';
  } on KnxnetIpError catch (e) {
    return 'err:${e.debugName}';
  }
}

String runEncode(List<int> input) {
  final padded = [...input, 0, 0, 0, 0, 0, 0];
  try {
    final bytes = encodeSearchRequest(
      KnxSocketAddress(
        KnxIpv4Address(padded[0], padded[1], padded[2], padded[3]),
        (padded[4] << 8) | padded[5],
      ),
    );
    return 'ok:${bytes.length}';
  } on KnxnetIpError catch (e) {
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
        Uint8List.fromList([
          6, 0x10, 0x02, 0x02, 0, 74, //
          8, 1, 192, 0, 2, 10, 0x0e, 0x57, //
          54, 1, 0x02, 1, 0x11, 0x0a, 0x12, 0x33, //
          1, 2, 3, 4, 5, 6, //
          224, 0, 23, 12, //
          0xaa, 0xbb, 0xcc, 0xdd, 0xee, 0xff, //
          ...'KNX Interface'.codeUnits,
          ...List.filled(17, 0), //
          6, 2, 2, 1, 4, 1,
        ]),
        Uint8List.fromList([6, 0x10, 0x02, 0x01, 0, 14]),
        Uint8List.fromList(List.filled(64, 0xFF)),
        Uint8List.fromList(List.filled(1025, 0)),
        Uint8List.fromList(List.generate(128, (i) => (i * 31 + 7) & 255)),
      ];
      final report = fuzzTarget(
        seeds,
        FuzzOptions(maxIterations: 2000, seed: BigInt.from(21109)),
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
