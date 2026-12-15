/// Hostile-input fuzz campaign for `coding_adventures_boardvm`,
/// using the in-lane `fuzz` package: raw bytes (0–255 only, so the
/// RangeError integer boundaries — pinned by committed tests —
/// stay out of scope) drive every decode entry point: frames,
/// wire frames, stream frames, COBS, uleb128, all scalar reads,
/// all 15 payload codecs, and both streaming headers. Only
/// [ProtocolError] may escape, and every input must produce the
/// identical verdict on a second run. Fixed seed, so the campaign
/// reproduces exactly.
library;

import 'dart:io';
import 'dart:typed_data';

import 'package:coding_adventures_boardvm/boardvm.dart';
import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart'
    hide encodeValue;

/// Stable fingerprint: identity [Object.hashCode] differs across
/// runs (decoded payload lists hash by identity), so hash the
/// value-stable [Object.toString] instead.
int _stableHash(Object? value) {
  var hash = 0x811c9dc5;
  for (final unit in '$value'.codeUnits) {
    hash = ((hash ^ unit) * 0x01000193) & 0xffffffff;
  }
  return hash & 0xffff;
}

String _try(String tag, Object? Function() fn) {
  try {
    return '$tag:${_stableHash(fn())}';
  } on ProtocolError catch (e) {
    return '$tag:err:$e';
  }
}

String runAll(List<int> input) {
  final padded = [...input];
  while (padded.length < 64) {
    padded.add(padded.length);
  }
  final parts = <String>[];
  parts.add(_try('frame', () => decodeFrame(padded)));
  parts.add(_try('wire', () => decodeWireFrame(padded)));
  parts.add(_try('stream', () => decodeStreamFrame(padded)));
  parts.add(_try('cobs', () => cobsDecode(padded)));
  parts.add(_try('crc', () => crc16CcittFalse(padded)));
  parts.add(_try('uleb', () => BoardDecoder(padded).readUleb128()));
  parts.add(_try('u16', () => BoardDecoder(padded).readU16()));
  parts.add(_try('u32', () => BoardDecoder(padded).readU32()));
  parts.add(_try('i16', () => BoardDecoder(padded).readI16()));
  parts.add(_try('bool', () => BoardDecoder(padded).readBool()));
  parts.add(_try('str', () => BoardDecoder(padded).readString()));
  parts.add(_try('hello', () => decodeHello(padded)));
  parts.add(_try('ack', () => decodeHelloAck(padded)));
  parts.add(_try('cap', () => decodeCapabilityDescriptor(padded)));
  parts.add(_try('caps',
      () => decodeCapsReportHeader(padded).decoder.readCapabilityDescriptor()));
  parts.add(_try('begin', () => decodeProgramBegin(padded)));
  parts.add(_try('chunk', () => decodeProgramChunk(padded)));
  parts.add(_try('end', () => decodeProgramEnd(padded)));
  parts.add(_try('run', () => decodeRunRequest(padded)));
  parts.add(
      _try('report', () => decodeRunReportHeader(padded).decoder.readValue()));
  parts.add(_try('store', () => decodeStoreProgram(padded)));
  parts.add(_try('error', () => decodeErrorPayload(padded)));
  parts.add(_try('ping', () => decodePing(padded)));
  parts.add(_try('pong', () => decodePong(padded)));
  parts.add(_try('value', () => decodeValue(padded)));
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
    ..add('fuzz/decode-never-escapes', (_) {
      final seeds = [
        Uint8List(0),
        Uint8List.fromList([0]),
        Uint8List.fromList(List.filled(64, 0xFF)),
        Uint8List.fromList(List.filled(64, 0)),
        Uint8List.fromList(List.generate(128, (i) => (i * 31 + 7) & 255)),
        Uint8List.fromList(goldenHelloRawFrameBvmV1),
        Uint8List.fromList(goldenHelloWireFrameBvmV1),
      ];
      final report = fuzzTarget(
        seeds,
        FuzzOptions(maxIterations: 3000, seed: BigInt.from(21921)),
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
