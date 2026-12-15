/// Hostile-input fuzz campaign for `coding_adventures_ssdp`, using the
/// in-lane `fuzz` package: raw bytes drive [decodeSearchResponse] (with a
/// rotating requested target) and [encodeMSearch] (with hostile target/UA
/// strings sliced from the input). Only [SsdpError] may escape, and every
/// input must produce the identical verdict on a second run. Fixed seed,
/// so the campaign reproduces exactly.
library;

import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_ssdp/ssdp.dart';
import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';

const _requested = [
  'ssdp:all',
  'upnp:rootdevice',
  'uuid:x',
  'bogus target',
  '',
];

String runDecode(List<int> input) {
  try {
    final r = decodeSearchResponse(input, _requested[input.length % 5]);
    return 'ok:${r.maxAgeSeconds}:${r.searchTarget.length}';
  } on SsdpError catch (e) {
    return 'err:${e.debugName}';
  }
}

String runEncode(List<int> input) {
  final half = input.length ~/ 2;
  final target = latin1.decode(input.sublist(0, half));
  final ua = latin1.decode(input.sublist(half));
  try {
    final bytes = encodeMSearch(SearchRequest(
      searchTarget: target,
      maximumWaitSeconds: input.length % 8,
      userAgent: ua,
    ));
    return 'ok:${bytes.length}';
  } on SsdpError catch (e) {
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
      final valid = latin1.encode(
        'HTTP/1.1 200 OK\r\n'
        'CACHE-CONTROL: max-age=1800\r\n'
        'EXT:\r\n'
        'LOCATION: http://192.168.1.10:1400/xml/device.xml\r\n'
        'SERVER: TestOS/1.0 UPnP/2.0 Test/1.0\r\n'
        'ST: upnp:rootdevice\r\n'
        'USN: uuid:device-123::upnp:rootdevice\r\n'
        '\r\n',
      );
      final seeds = [
        Uint8List(0),
        Uint8List.fromList([0]),
        Uint8List.fromList(valid),
        Uint8List.fromList(valid.sublist(0, valid.length ~/ 2)),
        Uint8List.fromList(utf8.encode('ssdp:all\x00urn:x\r\nMX: 9\r\n')),
        Uint8List.fromList(utf8.encode('HTTP/1.1 200 OK\r\n\r\n')),
        Uint8List.fromList(List.filled(64, 0xFF)),
        Uint8List.fromList(List.generate(128, (i) => (i * 31 + 7) & 255)),
      ];
      final report = fuzzTarget(
        seeds,
        FuzzOptions(maxIterations: 2000, seed: BigInt.from(20909)),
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
