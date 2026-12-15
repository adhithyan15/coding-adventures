/// Hostile-input fuzz campaign for `coding_adventures_dns`, using
/// the in-lane `fuzz` package: raw bytes (0–255 only, so the
/// RangeError integer boundaries — pinned by committed tests — stay
/// out of scope) drive the parser, plus the serializer over sliced
/// messages and the query builder over sliced ids. Only [DnsError]
/// may escape, and every input must produce the identical verdict on
/// a second run. Fixed seed, so the campaign reproduces exactly.
library;

import 'dart:io';
import 'dart:typed_data';

import 'package:coding_adventures_dns/dns.dart';
import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';

String runParse(List<int> input) {
  try {
    final m = parseDnsMessage(input);
    return 'ok:${m.header.id}:${m.questions.length}:${m.answers.length}';
  } on DnsError catch (e) {
    return 'err:${e.debugName}';
  }
}

String runSerialize(List<int> input) {
  final padded = [...input];
  while (padded.length < 19) {
    padded.add(padded.length);
  }
  final word = String.fromCharCodes(padded.take(8).map((b) => 0x61 + (b % 26)));
  final message = DnsMessage(
    header: DnsHeader(
      id: (padded[0] << 8) | padded[1],
      flags: DnsFlags(
        isResponse: padded[2].isEven,
        opcode: DnsOpcode.fromBits(padded[3] & 0x0f),
        authoritativeAnswer: padded[4].isEven,
        truncated: padded[5].isEven,
        recursionDesired: padded[6].isEven,
        recursionAvailable: padded[7].isEven,
        responseCode: DnsResponseCode.fromBits(padded[8] & 0x0f),
      ),
      questionCount: 0,
      answerCount: 0,
      authorityCount: 0,
      additionalCount: 0,
    ),
    questions: [
      DnsQuestion(
          name: DnsName.fromAscii('$word.example'),
          qtype: DnsRecordType.fromU16((padded[9] << 8) | padded[10]),
          qclass: const DnsClassIN()),
    ],
    answers: [
      DnsResourceRecord(
        name: DnsName.fromAscii('example.com'),
        rrtype: const DnsRecordTypeA(),
        rrclass: const DnsClassIN(),
        ttl: (padded[11] << 24) |
            (padded[12] << 16) |
            (padded[13] << 8) |
            padded[14],
        data: DnsRecordDataA(padded.sublist(15, 19)),
      ),
    ],
    authorities: [],
    additionals: [],
  );
  try {
    final bytes = serializeDnsMessage(message);
    return 'ok:${bytes.length}';
  } on DnsError catch (e) {
    return 'err:${e.debugName}';
  }
}

String runBuild(List<int> input) {
  final padded = [...input, 0x12, 0x34];
  try {
    final query = buildQuery((padded[0] << 8) | padded[1],
        DnsName.fromAscii('fuzz.example'), const DnsRecordTypeA());
    return 'ok:${query.header.id}';
  } on DnsError catch (e) {
    return 'err:${e.debugName}';
  }
}

FuzzOutcome target(Uint8List input, CoverageBitmap cov) {
  cov.recordEdge(input.length % 64);
  try {
    final first =
        '${runParse(input)}/${runSerialize(input)}/${runBuild(input)}';
    cov.recordEdge(100 + (first.length % 16));
    if ('${runParse(input)}/${runSerialize(input)}/${runBuild(input)}' !=
        first) {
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
      final query = serializeDnsMessage(buildQuery(
          0x1234, DnsName.fromAscii('info.cern.ch'), const DnsRecordTypeA()));
      final seeds = [
        Uint8List(0),
        Uint8List.fromList([0]),
        Uint8List.fromList(query),
        Uint8List.fromList(query.sublist(0, 20)),
        Uint8List.fromList([
          ...query,
          0xc0, 0x0c, 0x00, 0x01, 0x00, 0x01, //
          0x00, 0x00, 0x01, 0x2c, 0x00, 0x04, //
          188, 184, 21, 108,
        ]),
        Uint8List.fromList(List.filled(64, 0xFF)),
        Uint8List.fromList(List.filled(1498, 0)),
        Uint8List.fromList(List.generate(128, (i) => (i * 31 + 7) & 255)),
      ];
      final report = fuzzTarget(
        seeds,
        FuzzOptions(maxIterations: 2000, seed: BigInt.from(21609)),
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
