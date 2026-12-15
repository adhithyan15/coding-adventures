/// Hostile-input fuzz campaign for `coding_adventures_snmp`, using the
/// in-lane `fuzz` package: raw bytes (0–255 only, so the RangeError
/// integer boundaries — pinned by committed tests — stay out of scope)
/// drive [decodeGetResponse], plus [encodeGetRequest] and
/// [ObjectIdentifier.parse] over sliced inputs. Only [SnmpError] may
/// escape, and every input must produce the identical verdict on a
/// second run. Fixed seed, so the campaign reproduces exactly.
library;

import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_snmp/snmp.dart';
import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';

GetRequest fuzzRequest(List<int> input) {
  final padded = [...input, 1, 3, 6, 1, 4, 1, 9];
  final oids = <ObjectIdentifier>[];
  for (var i = 0; i + 1 < padded.length && oids.length < 3; i += 2) {
    try {
      oids.add(
        ObjectIdentifier([padded[i] % 3, 1, padded[i + 1] % 40]),
      );
    } on SnmpError {
      // Skip unbuildable OIDs.
    }
  }
  if (oids.isEmpty) oids.add(ObjectIdentifier.parse('1.3'));
  return GetRequest.create((padded[0] % 127) + 1, oids);
}

String runDecode(List<int> input) {
  try {
    final decoded = decodeGetResponse(
      input,
      input.isEmpty ? [0x78] : input.sublist(0, 1),
      fuzzRequest(input),
    );
    return 'ok:${decoded.variableBindings.length}';
  } on SnmpError catch (e) {
    return 'err:${e.debugName}';
  }
}

String runEncode(List<int> input) {
  try {
    final bytes = encodeGetRequest(
      input.isEmpty ? [0x78] : input,
      fuzzRequest(input),
    );
    return 'ok:${bytes.length}';
  } on SnmpError catch (e) {
    return 'err:${e.debugName}';
  }
}

String runParse(List<int> input) {
  try {
    final oid = ObjectIdentifier.parse(latin1.decode(input));
    return 'ok:${oid.arcs.length}';
  } on SnmpError catch (e) {
    return 'err:${e.debugName}';
  }
}

FuzzOutcome target(Uint8List input, CoverageBitmap cov) {
  cov.recordEdge(input.length % 64);
  try {
    final first = '${runDecode(input)}/${runEncode(input)}/${runParse(input)}';
    cov.recordEdge(100 + (first.length % 16));
    if ('${runDecode(input)}/${runEncode(input)}/${runParse(input)}' != first) {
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
        Uint8List.fromList([0x30, 0x80, 0, 0]),
        Uint8List.fromList([0x30, 0x81, 0x01, 0]),
        Uint8List.fromList(
          '1.3.6.1.2.1.1.3.0'.codeUnits,
        ),
        Uint8List.fromList(List.filled(64, 0xFF)),
        Uint8List.fromList(List.filled(1473, 0)),
        Uint8List.fromList(List.generate(128, (i) => (i * 31 + 7) & 255)),
      ];
      final report = fuzzTarget(
        seeds,
        FuzzOptions(maxIterations: 2000, seed: BigInt.from(21309)),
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
