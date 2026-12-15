/// Seeded properties for `coding_adventures_dns`, on the in-lane
/// `pbt` engine: a name validity model, query shape invariants, parse
/// totality over random and mutated bytes, a message round-trip
/// model, the flag-word bit model, and an SRV field model.
library;

import 'dart:convert';
import 'dart:io';

import 'package:coding_adventures_dns/dns.dart';
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart'
    hide Fail, Pass, Verdict;
import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';

/// The name validity model: labels ASCII, each at most 63 bytes, and
/// the length-prefixed encoding at most 255 bytes.
bool modelValidLabels(List<String> labels) {
  if (labels.isEmpty) {
    return true;
  }
  var total = 1;
  for (final label in labels) {
    if (label.isEmpty) {
      return false;
    }
    final bytes = utf8.encode(label);
    if (bytes.length > 63 || bytes.any((b) => b > 0x7f)) {
      return false;
    }
    total += 1 + bytes.length;
  }
  return total <= 255;
}

/// Canonical verdict string for message parse.
String verdictParse(List<int> bytes) {
  try {
    final m = parseDnsMessage(bytes);
    final questions = [
      for (final q in m.questions)
        '${q.name}:${q.qtype.toU16}:${q.qclass.toU16}'
    ].join('~');
    String record(DnsResourceRecord r) =>
        '${r.name}:${r.rrtype.toU16}:${r.rrclass.toU16}:${r.ttl}:${recordData(r.data)}';
    final answers = [for (final r in m.answers) record(r)].join('~');
    return 'ok:${m.header.id}:$questions:$answers';
  } on DnsError catch (e) {
    return 'err:${e.debugName}:$e';
  }
}

String recordData(DnsRecordData data) => switch (data) {
      DnsRecordDataA(address: final a) => 'a:${a.join(',')}',
      DnsRecordDataAAAA(address: final a) => 'aaaa:${a.length}',
      DnsRecordDataCNAME(name: final n) => 'cname:$n',
      DnsRecordDataPTR(name: final n) => 'ptr:$n',
      DnsRecordDataSRV(service: final s) =>
        'srv:${s.priority}/${s.weight}/${s.port}/${s.target}',
      DnsRecordDataRaw(bytes: final b) => 'raw:${b.length}',
    };

DnsName validName(String word) => DnsName.fromAscii('$word.example');

DnsMessage validMessage({
  required int id,
  required String word,
  required int ttl,
  required List<int> address,
}) =>
    DnsMessage(
      header: DnsHeader(
        id: id,
        flags: DnsFlags.query(),
        questionCount: 1,
        answerCount: 1,
        authorityCount: 0,
        additionalCount: 0,
      ),
      questions: [
        DnsQuestion(
            name: validName(word),
            qtype: const DnsRecordTypeA(),
            qclass: const DnsClassIN()),
      ],
      answers: [
        DnsResourceRecord(
          name: validName(word),
          rrtype: const DnsRecordTypeA(),
          rrclass: const DnsClassIN(),
          ttl: ttl,
          data: DnsRecordDataA(address),
        ),
      ],
      authorities: [],
      additionals: [],
    );

Future<void> main(List<String> args) async {
  final suite = Suite()
    ..add('props/name-model-matches-builder', (_) {
      assertProperty(
        Gen.list(0, 6, Gen.list(0, 70, Gen.u8())),
        (raw) {
          // Dots would split labels under the model; fold them away.
          final labels = [
            for (final bytes in raw)
              String.fromCharCodes(bytes.map((b) => b == 0x2e ? 0x61 : b))
          ];
          final dotted = labels.join('.');
          var threw = false;
          try {
            DnsName.fromAscii(dotted);
          } on DnsError {
            threw = true;
          }
          // The builder strips trailing dots, so trailing empty
          // labels collapse; an all-empty list folds to root.
          final effective = labels.toList();
          while (effective.isNotEmpty && effective.last.isEmpty) {
            effective.removeLast();
          }
          return threw == !modelValidLabels(effective);
        },
        PbtOptions(numTests: 800, seed: BigInt.from(21601)),
      );
      return const Pass();
    })
    ..add('props/query-shape-invariants', (_) {
      final gen = Gen.tuple2(
        Gen.integer(BigInt.zero, BigInt.from(0xffff)),
        Gen.list(1, 12, Gen.u8()),
      );
      assertProperty(
        gen,
        (t) {
          final id = t.$1.toInt();
          final word = String.fromCharCodes(t.$2.map((b) => 0x61 + (b % 26)));
          final bytes = serializeDnsMessage(
              buildQuery(id, validName(word), const DnsRecordTypeA()));
          if (bytes[0] != (id >> 8) || bytes[1] != (id & 0xff)) {
            return false;
          }
          if (bytes[2] != 0x01 || bytes[3] != 0x00) return false;
          if (bytes[4] != 0x00 || bytes[5] != 0x01) return false;
          if (bytes[bytes.length - 4] != 0x00 ||
              bytes[bytes.length - 3] != 0x01 ||
              bytes[bytes.length - 2] != 0x00 ||
              bytes[bytes.length - 1] != 0x01) {
            return false;
          }
          return bytes[12] == word.length;
        },
        PbtOptions(numTests: 300, seed: BigInt.from(21602)),
      );
      return const Pass();
    })
    ..add('props/decode-totality-and-determinism', (_) {
      assertProperty(
        Gen.bytes(0, 300),
        (input) {
          final bytes = input.toList();
          final first = verdictParse(bytes);
          if (verdictParse(bytes) != first) return false;
          return first.startsWith('ok:') || first.startsWith('err:');
        },
        PbtOptions(numTests: 800, seed: BigInt.from(21603)),
      );
      return const Pass();
    })
    ..add('props/mutation-totality-and-determinism', (_) {
      final gen = Gen.tuple3(
        Gen.integer(BigInt.zero, BigInt.from(2)),
        Gen.integer(BigInt.zero, BigInt.from(400)),
        Gen.u8(),
      );
      assertProperty(
        gen,
        (t) {
          final base = serializeDnsMessage(validMessage(
              id: 9, word: 'probe', ttl: 60, address: [10, 9, 8, 7]));
          final kind = t.$1.toInt();
          final at = t.$2.toInt() % (base.length + 1);
          final byte = t.$3;
          final mutated = base.toList();
          if (kind == 0 && mutated.isNotEmpty) {
            mutated[at % mutated.length] = byte;
          } else if (kind == 1 && mutated.isNotEmpty) {
            mutated.removeAt(at % mutated.length);
          } else {
            mutated.insert(at, byte);
          }
          final first = verdictParse(mutated);
          if (verdictParse(mutated) != first) return false;
          return first.startsWith('ok:') || first.startsWith('err:');
        },
        PbtOptions(numTests: 800, seed: BigInt.from(21604)),
      );
      return const Pass();
    })
    ..add('props/message-round-trip', (_) {
      final gen = Gen.tuple3(
        Gen.integer(BigInt.zero, BigInt.from(0xffff)),
        Gen.list(1, 10, Gen.u8()),
        Gen.integer(BigInt.zero, BigInt.from(0xffffffff)),
      );
      assertProperty(
        gen,
        (t) {
          final id = t.$1.toInt();
          final word = String.fromCharCodes(t.$2.map((b) => 0x61 + (b % 26)));
          final ttl = t.$3.toInt();
          final message = validMessage(
              id: id,
              word: word,
              ttl: ttl,
              address: [10, (id >> 8) & 0xff, id & 0xff, 1]);
          final parsed = parseDnsMessage(serializeDnsMessage(message));
          return parsed == message;
        },
        PbtOptions(numTests: 300, seed: BigInt.from(21605)),
      );
      return const Pass();
    })
    ..add('props/flag-word-model', (_) {
      assertProperty(
        Gen.integer(BigInt.zero, BigInt.from(0xffff)),
        (v) {
          final word = v.toInt();
          final bytes = [
            0, 7, (word >> 8) & 0xff, word & 0xff, //
            0, 0, 0, 0, 0, 0, 0, 0,
          ];
          final flags = parseDnsMessage(bytes).header.flags;
          // Every byte-2 bit is meaningful; only byte-3's 0x70 Z
          // bits drop on the round trip.
          final kept = word & 0xff8f;
          final back = serializeDnsMessage(DnsMessage(
            header: DnsHeader(
              id: 7,
              flags: flags,
              questionCount: 0,
              answerCount: 0,
              authorityCount: 0,
              additionalCount: 0,
            ),
            questions: [],
            answers: [],
            authorities: [],
            additionals: [],
          ));
          final rewired = (back[2] << 8) | back[3];
          return rewired == kept &&
              flags.isResponse == (word & 0x8000 != 0) &&
              flags.authoritativeAnswer == (word & 0x0400 != 0) &&
              flags.truncated == (word & 0x0200 != 0) &&
              flags.recursionDesired == (word & 0x0100 != 0) &&
              flags.recursionAvailable == (word & 0x0080 != 0);
        },
        PbtOptions(numTests: 500, seed: BigInt.from(21606)),
      );
      return const Pass();
    })
    ..add('props/srv-field-model', (_) {
      final gen = Gen.tuple3(
        Gen.integer(BigInt.zero, BigInt.from(0xffff)),
        Gen.integer(BigInt.zero, BigInt.from(0xffff)),
        Gen.integer(BigInt.zero, BigInt.from(0xffff)),
      );
      assertProperty(
        gen,
        (t) {
          final service = DnsSrvRecord(
            priority: t.$1.toInt(),
            weight: t.$2.toInt(),
            port: t.$3.toInt(),
            target: validName('host'),
          );
          final message = emptyLike();
          message.answers.add(DnsResourceRecord(
            name: validName('svc'),
            rrtype: const DnsRecordTypeSRV(),
            rrclass: const DnsClassIN(),
            ttl: 120,
            data: DnsRecordDataSRV(service),
          ));
          final parsed = parseDnsMessage(serializeDnsMessage(message));
          return parsed.serviceRecords().length == 1 &&
              parsed.serviceRecords()[0] == service;
        },
        PbtOptions(numTests: 300, seed: BigInt.from(21607)),
      );
      return const Pass();
    });
  exitCode = await runMain(suite, args);
}

DnsMessage emptyLike() => DnsMessage(
      header: DnsHeader(
        id: 0x9999,
        flags: DnsFlags.query(),
        questionCount: 0,
        answerCount: 0,
        authorityCount: 0,
        additionalCount: 0,
      ),
      questions: [],
      answers: [],
      authorities: [],
      additionals: [],
    );
