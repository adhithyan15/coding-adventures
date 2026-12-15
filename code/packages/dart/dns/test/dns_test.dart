/// Reference mirrors and edge census for `coding_adventures_dns`.
///
/// The `ref/` group transcribes the 39 Rust `#[test]`s one by one
/// (same vectors, same mutations, same assertions; the
/// `infoCernQueryBytes()` and `emptyMessage()` helpers are transcribed
/// too). The remaining groups pin trailing-byte tolerance, pointer
/// bounds, rdata overrun arms, flag-bit handling, name edges,
/// RangeError boundaries, accessor semantics, all 9 error messages
/// byte-for-byte, and the value semantics of every type.
library;

import 'dart:io';

import 'package:coding_adventures_dns/dns.dart';
import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';

/// The Rust `info_cern_query_bytes` helper, transcribed byte-for-byte.
List<int> infoCernQueryBytes() => [
      0x12, 0x34, 0x01, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
      0x04, 0x69, // i
      0x6e, 0x66, 0x6f, // nfo
      0x04, 0x63, 0x65, 0x72, 0x6e, // cern
      0x02, 0x63, 0x68, 0x00, // ch root
      0x00, 0x01, 0x00, 0x01,
    ];

/// The Rust `empty_message` helper.
DnsMessage emptyMessage() => DnsMessage(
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

/// Throws unless [fn] raises the [DnsError] equal to [want].
void expectError(void Function() fn, DnsError want) {
  try {
    fn();
  } on DnsError catch (e) {
    expect(e == want).toBeTruthy();
    expect(e.hashCode == want.hashCode).toBeTruthy();
    expect(e.debugName == want.debugName).toBeTruthy();
    expect(e.toString() == want.toString()).toBeTruthy();
    return;
  }
  throw StateError('expected $want, completed cleanly');
}

/// Throws unless [fn] raises a [RangeError].
void expectRangeError(void Function() fn) {
  try {
    fn();
  } on RangeError {
    return;
  }
  throw StateError('expected RangeError, completed cleanly');
}

Future<void> main(List<String> args) async {
  final suite = Suite()
    ..add('ref/builds-and-serializes-query', (_) {
      final query = buildQuery(
          0x1234, DnsName.fromAscii('info.cern.ch'), const DnsRecordTypeA());
      expect(serializeDnsMessage(query)).toEqual(infoCernQueryBytes());
      return const Pass();
    })
    ..add('ref/parses-query-round-trip', (_) {
      final parsed = parseDnsMessage(infoCernQueryBytes());
      expect(parsed.header.id == 0x1234).toBeTruthy();
      expect(parsed.header.flags.isResponse).toEqual(false);
      expect(parsed.header.flags.recursionDesired).toBeTruthy();
      expect(parsed.questions.length == 1).toBeTruthy();
      expect(parsed.questions[0].name.toString() == 'info.cern.ch')
          .toBeTruthy();
      expect(parsed.questions[0].qtype == const DnsRecordTypeA()).toBeTruthy();
      expect(parsed.questions[0].qclass == const DnsClassIN()).toBeTruthy();
      return const Pass();
    })
    ..add('ref/root-names-display-and-report-root', (_) {
      final root = DnsName.fromAscii('.');
      final trailingDot = DnsName.fromAscii('example.com.');
      expect(root.isRoot).toBeTruthy();
      expect(root.toString() == '.').toBeTruthy();
      expect(trailingDot.isRoot).toEqual(false);
      expect(trailingDot.toString() == 'example.com').toBeTruthy();
      return const Pass();
    })
    ..add('ref/rejects-empty-internal-label', (_) {
      expectError(
        () => DnsName.fromAscii('bad..example'),
        const Unsupported('empty DNS label'),
      );
      return const Pass();
    })
    ..add('ref/rejects-names-longer-than-wire-limit', (_) {
      final label = 'a' * 63;
      final tooLong = '$label.$label.$label.$label';
      expectError(
        () => DnsName.fromAscii(tooLong),
        const NameTooLong(),
      );
      return const Pass();
    })
    ..add('ref/parses-compressed-a-response', (_) {
      final bytes = infoCernQueryBytes();
      bytes[2] = 0x81;
      bytes[3] = 0x80;
      bytes[6] = 0x00;
      bytes[7] = 0x01;
      bytes.addAll([
        0xc0, 0x0c, 0x00, 0x01, 0x00, 0x01, //
        0x00, 0x00, 0x01, 0x2c, 0x00, 0x04, //
        188, 184, 21, 108,
      ]);
      final parsed = parseDnsMessage(bytes);
      expect(parsed.isSuccess()).toBeTruthy();
      expect(parsed.answers.length == 1).toBeTruthy();
      expect(parsed.answers[0].name.toString() == 'info.cern.ch').toBeTruthy();
      expect(parsed.answers[0].ttl == 300).toBeTruthy();
      expect(parsed.ipv4Answers().length == 1).toBeTruthy();
      final v4 = parsed.ipv4Answers()[0];
      expect(v4.length == 4).toBeTruthy();
      expect(v4[0] == 188 && v4[1] == 184 && v4[2] == 21 && v4[3] == 108)
          .toBeTruthy();
      return const Pass();
    })
    ..add('ref/parses-cname-with-compressed-target', (_) {
      final bytes = infoCernQueryBytes();
      bytes[2] = 0x81;
      bytes[3] = 0x80;
      bytes[6] = 0x00;
      bytes[7] = 0x01;
      bytes.addAll([
        0xc0, 0x0c, 0x00, 0x05, 0x00, 0x01, //
        0x00, 0x00, 0x00, 0x3c, 0x00, 0x08, //
        0x05, 0x61, 0x6c, 0x69, 0x61, 0x73, // alias
        0xc0, 0x11,
      ]);
      final parsed = parseDnsMessage(bytes);
      expect(parsed.answers[0].rrtype == const DnsRecordTypeCNAME())
          .toBeTruthy();
      expect(parsed.answers[0].data ==
              DnsRecordDataCNAME(DnsName.fromAscii('alias.cern.ch')))
          .toBeTruthy();
      return const Pass();
    })
    ..add('ref/parses-aaaa-answers', (_) {
      final name = DnsName.fromAscii('example.com');
      final message = DnsMessage(
        header: DnsHeader(
          id: 7,
          flags: const DnsFlags(
            isResponse: true,
            opcode: DnsOpcodeQuery(),
            authoritativeAnswer: false,
            truncated: false,
            recursionDesired: true,
            recursionAvailable: true,
            responseCode: DnsResponseCodeNoError(),
          ),
          questionCount: 0,
          answerCount: 1,
          authorityCount: 0,
          additionalCount: 0,
        ),
        questions: [],
        answers: [
          DnsResourceRecord(
            name: name,
            rrtype: const DnsRecordTypeAAAA(),
            rrclass: const DnsClassIN(),
            ttl: 10,
            data: DnsRecordDataAAAA([
              0x20, 0x01, 0x0d, 0xb8, 0, 0, 0, 0, //
              0, 0, 0, 0, 0, 0, 0, 1,
            ]),
          ),
        ],
        authorities: [],
        additionals: [],
      );
      final parsed = parseDnsMessage(serializeDnsMessage(message));
      expect(parsed.ipv6Answers().length == 1).toBeTruthy();
      expect(parsed.answers[0].ttl == 10).toBeTruthy();
      return const Pass();
    })
    ..add('ref/preserves-unknown-record-data', (_) {
      final record = DnsResourceRecord(
        name: DnsName.fromAscii('example.com'),
        rrtype: const DnsRecordTypeUnknown(65),
        rrclass: const DnsClassIN(),
        ttl: 1,
        data: DnsRecordDataRaw([1, 2, 3]),
      );
      final message = DnsMessage(
        header: DnsHeader(
          id: 1,
          flags: DnsFlags.query(),
          questionCount: 0,
          answerCount: 1,
          authorityCount: 0,
          additionalCount: 0,
        ),
        questions: [],
        answers: [record],
        authorities: [],
        additionals: [],
      );
      final parsed = parseDnsMessage(serializeDnsMessage(message));
      expect(parsed.answers[0] == record).toBeTruthy();
      return const Pass();
    })
    ..add('ref/serializes-authority-and-additional', (_) {
      final message = emptyMessage();
      final flagged = DnsMessage(
        header: DnsHeader(
          id: message.header.id,
          flags: const DnsFlags(
            isResponse: true,
            opcode: DnsOpcodeQuery(),
            authoritativeAnswer: true,
            truncated: false,
            recursionDesired: true,
            recursionAvailable: true,
            responseCode: DnsResponseCodeNoError(),
          ),
          questionCount: 0,
          answerCount: 0,
          authorityCount: 0,
          additionalCount: 0,
        ),
        questions: [],
        answers: [],
        authorities: [
          DnsResourceRecord(
            name: DnsName.fromAscii('example.com'),
            rrtype: const DnsRecordTypeNS(),
            rrclass: const DnsClassUnknown(3),
            ttl: 60,
            data: DnsRecordDataRaw([2, 0x6e, 0x73, 0]),
          ),
        ],
        additionals: [
          DnsResourceRecord(
            name: DnsName.fromAscii('ns.example.com'),
            rrtype: const DnsRecordTypeA(),
            rrclass: const DnsClassIN(),
            ttl: 60,
            data: DnsRecordDataA([192, 0, 2, 53]),
          ),
        ],
      );
      final parsed = parseDnsMessage(serializeDnsMessage(flagged));
      expect(parsed.header.flags.authoritativeAnswer).toBeTruthy();
      expect(parsed.authorities.length == 1).toBeTruthy();
      expect(parsed.additionals.length == 1).toBeTruthy();
      expect(parsed.authorities[0].rrclass == const DnsClassUnknown(3))
          .toBeTruthy();
      return const Pass();
    })
    ..add('ref/serializes-dns-sd-ptr-and-srv', (_) {
      final serviceName = DnsName.fromAscii('_hue._tcp.local');
      final instanceName = DnsName.fromAscii('bridge-1._hue._tcp.local');
      final target = DnsName.fromAscii('bridge-1.local');
      final service =
          DnsSrvRecord(priority: 0, weight: 0, port: 443, target: target);
      final message = DnsMessage(
        header: DnsHeader(
          id: 0,
          flags: const DnsFlags(
            isResponse: true,
            opcode: DnsOpcodeQuery(),
            authoritativeAnswer: true,
            truncated: false,
            recursionDesired: false,
            recursionAvailable: false,
            responseCode: DnsResponseCodeNoError(),
          ),
          questionCount: 0,
          answerCount: 1,
          authorityCount: 0,
          additionalCount: 1,
        ),
        questions: [],
        answers: [
          DnsResourceRecord(
            name: serviceName,
            rrtype: const DnsRecordTypePTR(),
            rrclass: const DnsClassIN(),
            ttl: 120,
            data: DnsRecordDataPTR(instanceName),
          ),
        ],
        authorities: [],
        additionals: [
          DnsResourceRecord(
            name: instanceName,
            rrtype: const DnsRecordTypeSRV(),
            rrclass: const DnsClassIN(),
            ttl: 120,
            data: DnsRecordDataSRV(service),
          ),
        ],
      );
      final parsed = parseDnsMessage(serializeDnsMessage(message));
      expect(parsed.ptrAnswers().length == 1).toBeTruthy();
      expect(parsed.ptrAnswers()[0].toString() == 'bridge-1._hue._tcp.local')
          .toBeTruthy();
      expect(parsed.serviceRecords().length == 1).toBeTruthy();
      expect(parsed.serviceRecords()[0] == service).toBeTruthy();
      expect(parsed.serviceRecords()[0].target == target).toBeTruthy();
      return const Pass();
    })
    ..add('ref/parses-compressed-ptr-for-mdns', (_) {
      final bytes = serializeDnsMessage(buildQuery(0xabcd,
          DnsName.fromAscii('_hue._tcp.local'), const DnsRecordTypePTR()));
      bytes[2] = 0x84;
      bytes[3] = 0x00;
      bytes[6] = 0x00;
      bytes[7] = 0x01;
      bytes.addAll([
        0xc0, 0x0c, 0x00, 0x0c, 0x00, 0x01, //
        0, 0, 0, 120, 0, 9, //
        0x06, 0x62, 0x72, 0x69, 0x64, 0x67, 0x65, // bridge
        0xc0, 0x0c,
      ]);
      final parsed = parseDnsMessage(bytes);
      expect(parsed.ptrAnswers()[0].toString() == 'bridge._hue._tcp.local')
          .toBeTruthy();
      return const Pass();
    })
    ..add('ref/first-answer-of-type-finds-match', (_) {
      final message = emptyMessage();
      message.answers.add(DnsResourceRecord(
        name: DnsName.fromAscii('example.com'),
        rrtype: const DnsRecordTypeA(),
        rrclass: const DnsClassIN(),
        ttl: 1,
        data: DnsRecordDataA([203, 0, 113, 7]),
      ));
      expect(message.firstAnswerOfType(const DnsRecordTypeA()) != null)
          .toBeTruthy();
      expect(message.firstAnswerOfType(const DnsRecordTypeAAAA()) == null)
          .toBeTruthy();
      return const Pass();
    })
    ..add('ref/round-trips-common-question-types', (_) {
      const types = [
        DnsRecordTypeNS(),
        DnsRecordTypeCNAME(),
        DnsRecordTypeSOA(),
        DnsRecordTypePTR(),
        DnsRecordTypeMX(),
        DnsRecordTypeTXT(),
        DnsRecordTypeAAAA(),
        DnsRecordTypeSRV(),
        DnsRecordTypeUnknown(65400),
      ];
      for (final qtype in types) {
        final query = buildQuery(5, DnsName.fromAscii('example.com'), qtype);
        final parsed = parseDnsMessage(serializeDnsMessage(query));
        expect(parsed.questions[0].qtype == qtype).toBeTruthy();
      }
      return const Pass();
    })
    ..add('ref/parses-unknown-opcode-and-rcode', (_) {
      final parsed =
          parseDnsMessage([0x00, 0x01, 0xf0, 0x0f, 0, 0, 0, 0, 0, 0, 0, 0]);
      expect(parsed.header.flags.opcode == const DnsOpcodeUnknown(14))
          .toBeTruthy();
      expect(parsed.header.flags.responseCode ==
              const DnsResponseCodeUnknown(15))
          .toBeTruthy();
      return const Pass();
    })
    ..add('ref/serializes-unknown-opcode-and-rcodes', (_) {
      const codes = [
        DnsResponseCodeFormatError(),
        DnsResponseCodeServerFailure(),
        DnsResponseCodeNameError(),
        DnsResponseCodeNotImplemented(),
        DnsResponseCodeRefused(),
        DnsResponseCodeUnknown(9),
      ];
      for (final responseCode in codes) {
        final message = emptyMessage();
        final flagged = DnsMessage(
          header: DnsHeader(
            id: message.header.id,
            flags: DnsFlags(
              isResponse: true,
              opcode: const DnsOpcodeUnknown(2),
              authoritativeAnswer: true,
              truncated: true,
              recursionDesired: true,
              recursionAvailable: true,
              responseCode: responseCode,
            ),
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
        final parsed = parseDnsMessage(serializeDnsMessage(flagged));
        expect(parsed.header.flags.opcode == const DnsOpcodeUnknown(2))
            .toBeTruthy();
        expect(parsed.header.flags.responseCode == responseCode).toBeTruthy();
        expect(parsed.header.flags.authoritativeAnswer).toBeTruthy();
        expect(parsed.header.flags.truncated).toBeTruthy();
      }
      return const Pass();
    })
    ..add('ref/parses-nxdomain-rcode', (_) {
      final bytes = infoCernQueryBytes();
      bytes[2] = 0x81;
      bytes[3] = 0x83;
      final parsed = parseDnsMessage(bytes);
      expect(parsed.header.flags.responseCode ==
              const DnsResponseCodeNameError())
          .toBeTruthy();
      expect(parsed.isSuccess()).toEqual(false);
      return const Pass();
    })
    ..add('ref/exposes-truncated-flag', (_) {
      final bytes = infoCernQueryBytes();
      bytes[2] = 0x82;
      bytes[3] = 0x80;
      final parsed = parseDnsMessage(bytes);
      expect(parsed.header.flags.truncated).toBeTruthy();
      return const Pass();
    })
    ..add('ref/rejects-truncated-header', (_) {
      expectError(
        () => parseDnsMessage(List.filled(11, 0)),
        const TruncatedHeader(),
      );
      return const Pass();
    })
    ..add('ref/rejects-eof-inside-question', (_) {
      final bytes = infoCernQueryBytes()..removeLast();
      expectError(
        () => parseDnsMessage(bytes),
        const UnexpectedEof(),
      );
      return const Pass();
    })
    ..add('ref/rejects-eof-inside-record-header', (_) {
      final bytes = infoCernQueryBytes();
      bytes[2] = 0x81;
      bytes[3] = 0x80;
      bytes[6] = 0x00;
      bytes[7] = 0x01;
      bytes.addAll([0xc0, 0x0c, 0x00, 0x01]);
      expectError(
        () => parseDnsMessage(bytes),
        const UnexpectedEof(),
      );
      return const Pass();
    })
    ..add('ref/rejects-eof-inside-rdata', (_) {
      final bytes = infoCernQueryBytes();
      bytes[2] = 0x81;
      bytes[3] = 0x80;
      bytes[6] = 0x00;
      bytes[7] = 0x01;
      bytes
          .addAll([0xc0, 0x0c, 0x00, 0x01, 0x00, 0x01, 0, 0, 0, 1, 0, 4, 1, 2]);
      expectError(
        () => parseDnsMessage(bytes),
        const UnexpectedEof(),
      );
      return const Pass();
    })
    ..add('ref/rejects-pointer-loop', (_) {
      final bytes = [
        0x00, 0x01, 0x01, 0x00, 0x00, 0x01, //
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, //
        0xc0, 0x0c, 0x00, 0x01, 0x00, 0x01,
      ];
      expectError(
        () => parseDnsMessage(bytes),
        const PointerLoop(),
      );
      return const Pass();
    })
    ..add('ref/rejects-excessive-pointer-chain', (_) {
      final bytes = [
        0x00, 0x01, 0x01, 0x00, 0x00, 0x01, //
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, //
      ];
      for (var hop = 0; hop <= 128; hop++) {
        final target = 12 + ((hop + 1) * 2);
        bytes.add(0xc0 | ((target >> 8) & 0x3f));
        bytes.add(target & 0xff);
      }
      expectError(
        () => parseDnsMessage(bytes),
        const PointerLoop(),
      );
      return const Pass();
    })
    ..add('ref/rejects-pointer-out-of-bounds', (_) {
      final bytes = [
        0x00, 0x01, 0x01, 0x00, 0x00, 0x01, //
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, //
        0xc0, 0xff, 0x00, 0x01, 0x00, 0x01,
      ];
      expectError(
        () => parseDnsMessage(bytes),
        const PointerOutOfBounds(offset: 255),
      );
      return const Pass();
    })
    ..add('ref/rejects-pointer-missing-second-byte', (_) {
      final bytes = [
        0x00, 0x01, 0x01, 0x00, 0x00, 0x01, //
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, //
        0xc0,
      ];
      expectError(
        () => parseDnsMessage(bytes),
        const UnexpectedEof(),
      );
      return const Pass();
    })
    ..add('ref/rejects-non-ascii-names', (_) {
      expectError(
        () => DnsName.fromAscii('cafe\u00e9.example'),
        const NonAsciiLabel(),
      );
      return const Pass();
    })
    ..add('ref/rejects-non-ascii-wire-label', (_) {
      final bytes = [
        0x00, 0x01, 0x01, 0x00, 0x00, 0x01, //
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, //
        0x01, 0xff, 0x00, 0x00, 0x01, 0x00, 0x01,
      ];
      expectError(
        () => parseDnsMessage(bytes),
        const NonAsciiLabel(),
      );
      return const Pass();
    })
    ..add('ref/rejects-reserved-wire-label-prefix', (_) {
      final bytes = [
        0x00, 0x01, 0x01, 0x00, 0x00, 0x01, //
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, //
        0x40, 0x00, 0x01, 0x00, 0x01,
      ];
      expectError(
        () => parseDnsMessage(bytes),
        const Unsupported('reserved DNS label prefix'),
      );
      return const Pass();
    })
    ..add('ref/rejects-wire-name-longer-than-limit', (_) {
      final bytes = [
        0x00, 0x01, 0x01, 0x00, 0x00, 0x01, //
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, //
      ];
      for (var i = 0; i < 4; i++) {
        bytes.add(63);
        bytes.addAll(List.filled(63, 0x61));
      }
      bytes.addAll([0x00, 0x00, 0x01, 0x00, 0x01]);
      expectError(
        () => parseDnsMessage(bytes),
        const NameTooLong(),
      );
      return const Pass();
    })
    ..add('ref/rejects-labels-longer-than-63', (_) {
      final long = 'a' * 64;
      expectError(
        () => DnsName.fromAscii('$long.example'),
        const LabelTooLong(length: 64),
      );
      return const Pass();
    })
    ..add('ref/rejects-cname-with-trailing-rdata', (_) {
      final bytes = infoCernQueryBytes();
      bytes[2] = 0x81;
      bytes[3] = 0x80;
      bytes[6] = 0x00;
      bytes[7] = 0x01;
      bytes.addAll([
        0xc0, 0x0c, 0x00, 0x05, 0x00, 0x01, //
        0, 0, 0, 1, 0, 3, 0xc0, 0x0c, 0xff,
      ]);
      expectError(
        () => parseDnsMessage(bytes),
        const Unsupported(
            'CNAME record data must contain exactly one DNS name'),
      );
      return const Pass();
    })
    ..add('ref/encodes-root-name', (_) {
      final query =
          buildQuery(1, DnsName.fromAscii('.'), const DnsRecordTypeNS());
      final bytes = serializeDnsMessage(query);
      expect(bytes[12] == 0).toBeTruthy();
      return const Pass();
    })
    ..add('ref/rejects-wrong-a-record-length', (_) {
      final bytes = infoCernQueryBytes();
      bytes[2] = 0x81;
      bytes[3] = 0x80;
      bytes[6] = 0x00;
      bytes[7] = 0x01;
      bytes.addAll([
        0xc0, 0x0c, 0x00, 0x01, 0x00, 0x01, //
        0, 0, 0, 1, 0, 3, 1, 2, 3,
      ]);
      expectError(
        () => parseDnsMessage(bytes),
        const Unsupported('A record data must be 4 bytes'),
      );
      return const Pass();
    })
    ..add('ref/rejects-wrong-aaaa-record-length', (_) {
      final bytes = infoCernQueryBytes();
      bytes[2] = 0x81;
      bytes[3] = 0x80;
      bytes[6] = 0x00;
      bytes[7] = 0x01;
      bytes.addAll([0xc0, 0x0c, 0x00, 0x1c, 0x00, 0x01, 0, 0, 0, 1, 0, 15]);
      bytes.addAll(List.filled(15, 0));
      expectError(
        () => parseDnsMessage(bytes),
        const Unsupported('AAAA record data must be 16 bytes'),
      );
      return const Pass();
    })
    ..add('ref/rejects-srv-without-target-name', (_) {
      final message = emptyMessage();
      final flagged = DnsMessage(
        header: DnsHeader(
          id: message.header.id,
          flags: const DnsFlags(
            isResponse: true,
            opcode: DnsOpcodeQuery(),
            authoritativeAnswer: false,
            truncated: false,
            recursionDesired: true,
            recursionAvailable: false,
            responseCode: DnsResponseCodeNoError(),
          ),
          questionCount: 0,
          answerCount: 0,
          authorityCount: 0,
          additionalCount: 0,
        ),
        questions: [],
        answers: [
          DnsResourceRecord(
            name: DnsName.fromAscii('_hue._tcp.local'),
            rrtype: const DnsRecordTypeSRV(),
            rrclass: const DnsClassIN(),
            ttl: 0,
            data: DnsRecordDataRaw([0, 0, 0, 0, 1, 187]),
          ),
        ],
        authorities: [],
        additionals: [],
      );
      expectError(
        () => parseDnsMessage(serializeDnsMessage(flagged)),
        const Unsupported(
            'SRV record data must contain priority, weight, port, and target'),
      );
      return const Pass();
    })
    ..add('ref/rejects-too-many-questions', (_) {
      final message = emptyMessage();
      final question = DnsQuestion(
        name: DnsName.fromAscii('.'),
        qtype: const DnsRecordTypeA(),
        qclass: const DnsClassIN(),
      );
      final loaded = DnsMessage(
        header: message.header,
        questions: List.filled(0x10000, question),
        answers: [],
        authorities: [],
        additionals: [],
      );
      expectError(
        () => serializeDnsMessage(loaded),
        const InvalidSectionCount(),
      );
      return const Pass();
    })
    ..add('ref/rejects-huge-count-without-preallocation', (_) {
      final bytes = [
        0x00, 0x01, 0x01, 0x00, 0xff, 0xff, //
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, //
      ];
      expectError(
        () => parseDnsMessage(bytes),
        const UnexpectedEof(),
      );
      return const Pass();
    })
    ..add('ref/rejects-record-data-too-large', (_) {
      final message = emptyMessage();
      message.answers.add(DnsResourceRecord(
        name: DnsName.fromAscii('.'),
        rrtype: const DnsRecordTypeUnknown(65000),
        rrclass: const DnsClassIN(),
        ttl: 0,
        data: DnsRecordDataRaw(List.filled(0x10000, 0)),
      ));
      expectError(
        () => serializeDnsMessage(message),
        const Unsupported('record data too large'),
      );
      return const Pass();
    })
    ..add('edge/parse-ignores-trailing-bytes', (_) {
      final padded = [...infoCernQueryBytes(), 0xff, 0x00, 0x42];
      final parsed = parseDnsMessage(padded);
      expect(parsed.questions.length == 1).toBeTruthy();
      expect(parsed.header.id == 0x1234).toBeTruthy();
      // Counts rule, not content: zero counts parse with no sections.
      final bare =
          parseDnsMessage([0x00, 0x07, 0x01, 0x00, 0, 0, 0, 0, 0, 0, 0, 0]);
      expect(bare.questions.isEmpty).toBeTruthy();
      expect(bare.answers.isEmpty).toBeTruthy();
      return const Pass();
    })
    ..add('edge/pointer-exact-end-is-out-of-bounds', (_) {
      // A pointer aimed exactly at the input end is out of bounds.
      final bytes = [
        0x00, 0x01, 0x01, 0x00, 0x00, 0x01, //
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, //
        0xc0, 0x0e,
      ];
      expect(bytes.length == 14).toBeTruthy();
      expectError(
        () => parseDnsMessage(bytes),
        const PointerOutOfBounds(offset: 14),
      );
      // The question name is a pointer to 16, landing on the 0x00
      // byte shared with the following qtype half-word: root name.
      final clean = [
        0x00, 0x01, 0x01, 0x00, 0x00, 0x01, //
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, //
        0xc0, 0x10, 0x00, 0x01, 0x00, 0x01, 0x00,
      ];
      final parsed = parseDnsMessage(clean);
      expect(parsed.questions[0].name.isRoot).toBeTruthy();
      return const Pass();
    })
    ..add('edge/rdata-pointer-past-end-is-eof', (_) {
      List<int> responseHeader() {
        final bytes = infoCernQueryBytes();
        bytes[2] = 0x81;
        bytes[3] = 0x80;
        bytes[6] = 0x00;
        bytes[7] = 0x01;
        return bytes;
      }

      // CNAME rdlength 1: the pointer consumes past rdata end.
      final cname = responseHeader()
        ..addAll([
          0xc0, 0x0c, 0x00, 0x05, 0x00, 0x01, //
          0, 0, 0, 1, 0, 1, 0xc0, 0x0c,
        ]);
      expectError(
        () => parseDnsMessage(cname),
        const UnexpectedEof(),
      );
      // SRV rdlength 7 with a pointer target: 8 consumed past 7.
      final srv = responseHeader()
        ..addAll([
          0xc0, 0x0c, 0x00, 0x21, 0x00, 0x01, //
          0, 0, 0, 1, 0, 7, //
          0, 1, 0, 2, 0, 3, // priority/weight/port
          0xc0, 0x0c, // target pointer (consumes 2, ends at 8)
        ]);
      expectError(
        () => parseDnsMessage(srv),
        const UnexpectedEof(),
      );
      // SRV with trailing bytes names the exact variant.
      final trailing = responseHeader()
        ..addAll([
          0xc0, 0x0c, 0x00, 0x21, 0x00, 0x01, //
          0, 0, 0, 1, 0, 8, //
          0, 1, 0, 2, 0, 3, 0, 0xff,
        ]);
      expectError(
        () => parseDnsMessage(trailing),
        const Unsupported(
            'SRV record data must contain exactly priority, weight, port, and target'),
      );
      return const Pass();
    })
    ..add('edge/flag-bits-round-trip', (_) {
      // The reserved Z bits are dropped on parse and emitted zero.
      final parsed =
          parseDnsMessage([0x12, 0x34, 0x81, 0xf0, 0, 0, 0, 0, 0, 0, 0, 0]);
      expect(parsed.header.flags.isResponse).toBeTruthy();
      expect(parsed.header.flags.authoritativeAnswer).toEqual(false);
      expect(parsed.header.flags.recursionAvailable).toBeTruthy();
      final reserialized = serializeDnsMessage(parsed);
      expect(reserialized[2] == 0x81).toBeTruthy();
      expect(reserialized[3] == 0x80).toBeTruthy();
      // Unknown opcode/code masks keep the low nibble on the wire.
      final masked = DnsMessage(
        header: DnsHeader(
          id: 1,
          flags: const DnsFlags(
            isResponse: false,
            opcode: DnsOpcodeUnknown(0x1f),
            authoritativeAnswer: false,
            truncated: false,
            recursionDesired: false,
            recursionAvailable: false,
            responseCode: DnsResponseCodeUnknown(0x2e),
          ),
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
      final rewired = parseDnsMessage(serializeDnsMessage(masked));
      expect(rewired.header.flags.opcode == const DnsOpcodeUnknown(0x0f))
          .toBeTruthy();
      expect(rewired.header.flags.responseCode ==
              const DnsResponseCodeUnknown(0x0e))
          .toBeTruthy();
      return const Pass();
    })
    ..add('edge/name-edges', (_) {
      expect(DnsName.fromAscii('').isRoot).toBeTruthy();
      expect(DnsName.fromAscii('...').isRoot).toBeTruthy();
      expect(DnsName.fromAscii('a.b...').toString() == 'a.b').toBeTruthy();
      expect(DnsName.fromAscii('EXAMPLE.com').toString() == 'EXAMPLE.com')
          .toBeTruthy();
      expect(DnsName.fromAscii('a').labels).toEqual(['a']);
      expectError(
        () => DnsName.fromAscii('.a'),
        const Unsupported('empty DNS label'),
      );
      // 63 bytes is the longest encodable label.
      final edge = DnsName.fromAscii('${'b' * 63}.example');
      expect(edge.labels[0].length == 63).toBeTruthy();
      // Length counts bytes: 63 multibyte chars exceed it.
      expectError(
        () => DnsName.fromAscii('${'\u00e9' * 63}'),
        const LabelTooLong(length: 126),
      );
      // Three 63-octet labels fit (1 + 3*64 = 193).
      final roomy = DnsName.fromAscii('${'c' * 63}.${'d' * 63}.${'e' * 63}');
      expect(roomy.labels.length == 3).toBeTruthy();
      // Hand-built oversized names fail at serialization with the
      // same errors the builder raises.
      final wideLabel = 'w' * 63;
      expectError(
        () => serializeDnsMessage(buildQuery(
            1,
            DnsName(labels: [wideLabel, wideLabel, wideLabel, wideLabel]),
            const DnsRecordTypeA())),
        const NameTooLong(),
      );
      expectError(
        () => serializeDnsMessage(
            buildQuery(1, DnsName(labels: ['x' * 64]), const DnsRecordTypeA())),
        const LabelTooLong(length: 64),
      );
      expectError(
        () => serializeDnsMessage(buildQuery(
            1, DnsName(labels: ['caf\u00e9']), const DnsRecordTypeA())),
        const NonAsciiLabel(),
      );
      return const Pass();
    })
    ..add('edge/range-errors', (_) {
      final name = DnsName.fromAscii('example.com');
      expectRangeError(() => buildQuery(-1, name, const DnsRecordTypeA()));
      expectRangeError(() => buildQuery(0x10000, name, const DnsRecordTypeA()));
      expect(buildQuery(0xffff, name, const DnsRecordTypeA()).header.id ==
              0xffff)
          .toBeTruthy();
      expectRangeError(() => parseDnsMessage([0, 1, 256]));
      expectRangeError(() => parseDnsMessage([0, -1]));
      DnsMessage withRecord(DnsResourceRecord record) {
        final message = emptyMessage();
        message.answers.add(record);
        return message;
      }

      DnsResourceRecord aRecord() => DnsResourceRecord(
            name: name,
            rrtype: const DnsRecordTypeA(),
            rrclass: const DnsClassIN(),
            ttl: 1,
            data: DnsRecordDataA([192, 0, 2, 1]),
          );
      final badId = withRecord(aRecord());
      final badIdMessage = DnsMessage(
        header: DnsHeader(
          id: 70000,
          flags: badId.header.flags,
          questionCount: 0,
          answerCount: 1,
          authorityCount: 0,
          additionalCount: 0,
        ),
        questions: [],
        answers: badId.answers,
        authorities: [],
        additionals: [],
      );
      expectRangeError(() => serializeDnsMessage(badIdMessage));
      for (final ttl in [-1, 0x100000000]) {
        final record = DnsResourceRecord(
          name: name,
          rrtype: const DnsRecordTypeA(),
          rrclass: const DnsClassIN(),
          ttl: ttl,
          data: DnsRecordDataA([192, 0, 2, 1]),
        );
        expectRangeError(() => serializeDnsMessage(withRecord(record)));
      }
      final ceiling = DnsResourceRecord(
        name: name,
        rrtype: const DnsRecordTypeA(),
        rrclass: const DnsClassIN(),
        ttl: 0xffffffff,
        data: DnsRecordDataA([192, 0, 2, 1]),
      );
      expect(serializeDnsMessage(withRecord(ceiling)).length > 12).toBeTruthy();
      for (final port in [-1, 70000]) {
        final record = DnsResourceRecord(
          name: name,
          rrtype: const DnsRecordTypeSRV(),
          rrclass: const DnsClassIN(),
          ttl: 1,
          data: DnsRecordDataSRV(
              DnsSrvRecord(priority: 0, weight: 0, port: port, target: name)),
        );
        expectRangeError(() => serializeDnsMessage(withRecord(record)));
      }
      final badType = DnsResourceRecord(
        name: name,
        rrtype: const DnsRecordTypeUnknown(70000),
        rrclass: const DnsClassIN(),
        ttl: 1,
        data: DnsRecordDataRaw([1]),
      );
      expectRangeError(() => serializeDnsMessage(withRecord(badType)));
      final badClass = DnsResourceRecord(
        name: name,
        rrtype: const DnsRecordTypeA(),
        rrclass: const DnsClassUnknown(-2),
        ttl: 1,
        data: DnsRecordDataA([192, 0, 2, 1]),
      );
      expectRangeError(() => serializeDnsMessage(withRecord(badClass)));
      // Payload factories fail fast on shape and byte range.
      expectRangeError(() => DnsRecordDataA([1, 2, 3]));
      expectRangeError(() => DnsRecordDataA([1, 2, 3, 256]));
      expectRangeError(() => DnsRecordDataAAAA(List.filled(15, 0)));
      expectRangeError(() => DnsRecordDataRaw([0, -1]));
      return const Pass();
    })
    ..add('edge/accessor-semantics', (_) {
      final name = DnsName.fromAscii('example.com');
      final first = DnsResourceRecord(
        name: name,
        rrtype: const DnsRecordTypeA(),
        rrclass: const DnsClassIN(),
        ttl: 1,
        data: DnsRecordDataA([10, 0, 0, 1]),
      );
      final second = DnsResourceRecord(
        name: name,
        rrtype: const DnsRecordTypeA(),
        rrclass: const DnsClassIN(),
        ttl: 2,
        data: DnsRecordDataA([10, 0, 0, 2]),
      );
      final message = emptyMessage();
      message.answers.addAll([first, second]);
      // First match wins, and variant identity holds: Unknown(1) is
      // not A even though the codes coincide.
      expect(message.firstAnswerOfType(const DnsRecordTypeA()) == first)
          .toBeTruthy();
      expect(message.firstAnswerOfType(const DnsRecordTypeUnknown(1)) == null)
          .toBeTruthy();
      expect(const DnsRecordTypeA() == const DnsRecordTypeUnknown(1))
          .toEqual(false);
      expect(message.ipv4Answers().length == 2).toBeTruthy();
      expect(message.ipv6Answers().isEmpty).toBeTruthy();
      expect(message.ptrAnswers().isEmpty).toBeTruthy();
      expect(message.serviceRecords().isEmpty).toBeTruthy();
      // Service records also come from the additional section.
      final service =
          DnsSrvRecord(priority: 1, weight: 2, port: 80, target: name);
      message.additionals.add(DnsResourceRecord(
        name: name,
        rrtype: const DnsRecordTypeSRV(),
        rrclass: const DnsClassIN(),
        ttl: 3,
        data: DnsRecordDataSRV(service),
      ));
      expect(message.serviceRecords().length == 1).toBeTruthy();
      expect(message.serviceRecords()[0] == service).toBeTruthy();
      // Success needs both the response bit and NoError.
      expect(message.isSuccess()).toEqual(false);
      final query = buildQuery(1, name, const DnsRecordTypeA());
      expect(query.isSuccess()).toEqual(false);
      return const Pass();
    })
    ..add('edge/cname-serializes-uncompressed', (_) {
      final message = emptyMessage();
      message.answers.add(DnsResourceRecord(
        name: DnsName.fromAscii('alias.example.com'),
        rrtype: const DnsRecordTypeCNAME(),
        rrclass: const DnsClassIN(),
        ttl: 30,
        data: DnsRecordDataCNAME(DnsName.fromAscii('example.com')),
      ));
      final parsed = parseDnsMessage(serializeDnsMessage(message));
      expect(parsed.answers[0].data ==
              DnsRecordDataCNAME(DnsName.fromAscii('example.com')))
          .toBeTruthy();
      return const Pass();
    })
    ..add('edge/value-pins', (_) {
      // Every variant renders, hashes, and compares: line coverage
      // for the small value types.
      final opcodes = [
        const DnsOpcodeQuery(),
        const DnsOpcodeUnknown(9),
      ];
      expect(opcodes[0].toString() == 'DnsOpcode.query').toBeTruthy();
      expect(opcodes[1].toString() == 'DnsOpcode.unknown(9)').toBeTruthy();
      expect(opcodes[0].hashCode == 0).toBeTruthy();
      expect(opcodes[1].hashCode == 9.hashCode).toBeTruthy();
      expect(opcodes[0] == const DnsOpcodeQuery()).toBeTruthy();
      expect(opcodes[0] == opcodes[1]).toEqual(false);
      expect(opcodes[1] == const DnsOpcodeUnknown(9)).toBeTruthy();
      expect(opcodes[1] == const DnsOpcodeUnknown(8)).toEqual(false);
      final codes = [
        const DnsResponseCodeNoError(),
        const DnsResponseCodeFormatError(),
        const DnsResponseCodeServerFailure(),
        const DnsResponseCodeNameError(),
        const DnsResponseCodeNotImplemented(),
        const DnsResponseCodeRefused(),
        const DnsResponseCodeUnknown(11),
      ];
      const codeNames = [
        'DnsResponseCode.noError',
        'DnsResponseCode.formatError',
        'DnsResponseCode.serverFailure',
        'DnsResponseCode.nameError',
        'DnsResponseCode.notImplemented',
        'DnsResponseCode.refused',
        'DnsResponseCode.unknown(11)',
      ];
      // Unit variants hash to their literal codes; the unknown arm
      // hashes its payload the way `int.hashCode` does.
      final codeHashes = [0, 1, 2, 3, 4, 5, 11.hashCode];
      for (var i = 0; i < codes.length; i++) {
        expect(codes[i].toString() == codeNames[i]).toBeTruthy();
        expect(codes[i] == codes[i]).toBeTruthy();
        expect(codes[i].hashCode == codeHashes[i]).toBeTruthy();
      }
      expect(codes[0] == codes[1]).toEqual(false);
      expect(codes[6] == const DnsResponseCodeUnknown(12)).toEqual(false);
      const types = [
        DnsRecordTypeA(),
        DnsRecordTypeNS(),
        DnsRecordTypeCNAME(),
        DnsRecordTypeSOA(),
        DnsRecordTypePTR(),
        DnsRecordTypeMX(),
        DnsRecordTypeTXT(),
        DnsRecordTypeAAAA(),
        DnsRecordTypeSRV(),
        DnsRecordTypeUnknown(77),
      ];
      const typeNames = [
        'DnsRecordType.a',
        'DnsRecordType.ns',
        'DnsRecordType.cname',
        'DnsRecordType.soa',
        'DnsRecordType.ptr',
        'DnsRecordType.mx',
        'DnsRecordType.txt',
        'DnsRecordType.aaaa',
        'DnsRecordType.srv',
        'DnsRecordType.unknown(77)',
      ];
      final typeHashes = [1, 2, 5, 6, 12, 15, 16, 28, 33, 77.hashCode];
      for (var i = 0; i < types.length; i++) {
        expect(types[i].toString() == typeNames[i]).toBeTruthy();
        expect(types[i] == types[i]).toBeTruthy();
        expect(types[i].hashCode == typeHashes[i]).toBeTruthy();
      }
      expect(types[0] == types[1]).toEqual(false);
      expect(types[9] == const DnsRecordTypeUnknown(78)).toEqual(false);
      const classes = [DnsClassIN(), DnsClassUnknown(4)];
      expect(classes[0].toString() == 'DnsClass.in').toBeTruthy();
      expect(classes[1].toString() == 'DnsClass.unknown(4)').toBeTruthy();
      expect(classes[0].hashCode == 1).toBeTruthy();
      expect(classes[1].hashCode == 4.hashCode).toBeTruthy();
      expect(classes[0] == const DnsClassIN()).toBeTruthy();
      expect(classes[0] == classes[1]).toEqual(false);
      expect(classes[1] == const DnsClassUnknown(5)).toEqual(false);
      // Composite values render, hash, and compare too.
      final flags = DnsFlags.query();
      expect(flags.toString() ==
              'DnsFlags(response: false, DnsOpcode.query, '
                  'rcode: DnsResponseCode.noError)')
          .toBeTruthy();
      expect(flags.hashCode == DnsFlags.query().hashCode).toBeTruthy();
      expect(flags == DnsFlags.query()).toBeTruthy();
      final header = DnsHeader(
          id: 7,
          flags: flags,
          questionCount: 1,
          answerCount: 0,
          authorityCount: 0,
          additionalCount: 0);
      expect(header.toString().startsWith('DnsHeader(id: 7')).toBeTruthy();
      expect(header.hashCode ==
              DnsHeader(
                      id: 7,
                      flags: DnsFlags.query(),
                      questionCount: 1,
                      answerCount: 0,
                      authorityCount: 0,
                      additionalCount: 0)
                  .hashCode)
          .toBeTruthy();
      expect(header == header).toBeTruthy();
      final name = DnsName.fromAscii('example.com');
      expect(name.hashCode == DnsName.fromAscii('example.com').hashCode)
          .toBeTruthy();
      expect(name == name).toBeTruthy();
      expect(name == DnsName.fromAscii('other.com')).toEqual(false);
      final question = DnsQuestion(
          name: name,
          qtype: const DnsRecordTypeA(),
          qclass: const DnsClassIN());
      expect(question.hashCode == question.hashCode).toBeTruthy();
      expect(question == question).toBeTruthy();
      final service =
          DnsSrvRecord(priority: 1, weight: 2, port: 80, target: name);
      expect(service.toString() == 'DnsSrvRecord(1, 2, 80, example.com)')
          .toBeTruthy();
      expect(service.hashCode == service.hashCode).toBeTruthy();
      expect(service == service).toBeTruthy();
      expect(service ==
              DnsSrvRecord(priority: 1, weight: 2, port: 81, target: name))
          .toEqual(false);
      final payloads = [
        DnsRecordDataA([10, 0, 0, 1]),
        DnsRecordDataAAAA(List.filled(16, 0)),
        DnsRecordDataCNAME(name),
        DnsRecordDataPTR(name),
        DnsRecordDataSRV(service),
        DnsRecordDataRaw([9]),
      ];
      expect(payloads[0].toString() == 'DnsRecordData.a(10.0.0.1)')
          .toBeTruthy();
      expect(payloads[1].toString() == 'DnsRecordData.aaaa(16 bytes)')
          .toBeTruthy();
      expect(payloads[2].toString() == 'DnsRecordData.cname(example.com)')
          .toBeTruthy();
      expect(payloads[3].toString() == 'DnsRecordData.ptr(example.com)')
          .toBeTruthy();
      expect(payloads[4].toString().startsWith('DnsRecordData.srv('))
          .toBeTruthy();
      expect(payloads[5].toString() == 'DnsRecordData.raw(1 bytes)')
          .toBeTruthy();
      for (final payload in payloads) {
        expect(payload.hashCode == payload.hashCode).toBeTruthy();
        expect(payload == payload).toBeTruthy();
      }
      expect(payloads[0] == DnsRecordDataA([10, 0, 0, 2])).toEqual(false);
      expect(payloads[0] == payloads[5]).toEqual(false);
      final built = buildQuery(3, name, const DnsRecordTypeA());
      expect(built.toString().startsWith('DnsMessage(')).toBeTruthy();
      expect(built.hashCode ==
              buildQuery(3, DnsName.fromAscii('example.com'),
                      const DnsRecordTypeA())
                  .hashCode)
          .toBeTruthy();
      expect(built == built).toBeTruthy();
      expect(built == emptyMessage()).toEqual(false);
      return const Pass();
    })
    ..add('edge/uninterpreted-types-stay-raw', (_) {
      final name = DnsName.fromAscii('example.com');
      const types = [
        DnsRecordTypeNS(),
        DnsRecordTypeSOA(),
        DnsRecordTypeMX(),
        DnsRecordTypeTXT(),
      ];
      for (final type in types) {
        final message = emptyMessage();
        message.answers.add(DnsResourceRecord(
          name: name,
          rrtype: type,
          rrclass: const DnsClassIN(),
          ttl: 4,
          data: DnsRecordDataRaw([9, 8, 7]),
        ));
        final parsed = parseDnsMessage(serializeDnsMessage(message));
        expect(parsed.answers[0].data == DnsRecordDataRaw([9, 8, 7]))
            .toBeTruthy();
      }
      return const Pass();
    })
    ..add('edge/error-messages', (_) {
      final probes = <DnsError, String>{
        const TruncatedHeader(): 'TruncatedHeader',
        const UnexpectedEof(): 'UnexpectedEof',
        const LabelTooLong(length: 64): 'LabelTooLong { length: 64 }',
        const NameTooLong(): 'NameTooLong',
        const PointerOutOfBounds(offset: 255):
            'PointerOutOfBounds { offset: 255 }',
        const PointerLoop(): 'PointerLoop',
        const NonAsciiLabel(): 'NonAsciiLabel',
        const InvalidSectionCount(): 'InvalidSectionCount',
        const Unsupported('empty DNS label'): 'Unsupported("empty DNS label")',
      };
      for (final entry in probes.entries) {
        expect(entry.key.toString() == entry.value).toBeTruthy();
      }
      expect(probes.length == 9).toBeTruthy();
      return const Pass();
    })
    ..add('edge/value-semantics', (_) {
      expect(dnsVersion == '0.1.0').toBeTruthy();
      // Query flags and query shape.
      final flags = DnsFlags.query();
      expect(flags.isResponse).toEqual(false);
      expect(flags.opcode == const DnsOpcodeQuery()).toBeTruthy();
      expect(flags.recursionDesired).toBeTruthy();
      expect(flags.responseCode == const DnsResponseCodeNoError()).toBeTruthy();
      final query = buildQuery(
          9, DnsName.fromAscii('example.com'), const DnsRecordTypeMX());
      expect(query.header.id == 9).toBeTruthy();
      expect(query.header.questionCount == 1).toBeTruthy();
      expect(query.questions[0].qclass == const DnsClassIN()).toBeTruthy();
      expect(query.answers.isEmpty).toBeTruthy();
      // Code maps round-trip every known value.
      const typeCodes = [1, 2, 5, 6, 12, 15, 16, 28, 33];
      for (final code in typeCodes) {
        expect(DnsRecordType.fromU16(code).toU16 == code).toBeTruthy();
      }
      expect(DnsRecordType.fromU16(99) == const DnsRecordTypeUnknown(99))
          .toBeTruthy();
      expect(DnsRecordType.fromU16(0) == const DnsRecordTypeUnknown(0))
          .toBeTruthy();
      expect(DnsClass.fromU16(1) == const DnsClassIN()).toBeTruthy();
      expect(DnsClass.fromU16(4) == const DnsClassUnknown(4)).toBeTruthy();
      expect(DnsOpcode.fromBits(0) == const DnsOpcodeQuery()).toBeTruthy();
      expect(DnsOpcode.fromBits(7) == const DnsOpcodeUnknown(7)).toBeTruthy();
      expect(DnsResponseCode.fromBits(5) == const DnsResponseCodeRefused())
          .toBeTruthy();
      // Error equality is structural; neighbors stay unequal.
      expect(const LabelTooLong(length: 1) == const LabelTooLong(length: 1))
          .toBeTruthy();
      expect(const LabelTooLong(length: 1) == const LabelTooLong(length: 2))
          .toEqual(false);
      expect(const LabelTooLong(length: 1).hashCode ==
              const LabelTooLong(length: 1).hashCode)
          .toBeTruthy();
      expect(const TruncatedHeader() == const UnexpectedEof()).toEqual(false);
      expect(const Unsupported('a') == const Unsupported('a')).toBeTruthy();
      expect(const Unsupported('a') == const Unsupported('b')).toEqual(false);
      expect(const PointerOutOfBounds(offset: 1) ==
              const PointerOutOfBounds(offset: 1))
          .toBeTruthy();
      expect(const PointerOutOfBounds(offset: 1) ==
              const PointerOutOfBounds(offset: 2))
          .toEqual(false);
      // Records and messages compare field by field.
      final name = DnsName.fromAscii('example.com');
      final record = DnsResourceRecord(
        name: name,
        rrtype: const DnsRecordTypeA(),
        rrclass: const DnsClassIN(),
        ttl: 1,
        data: DnsRecordDataA([192, 0, 2, 1]),
      );
      final same = DnsResourceRecord(
        name: DnsName.fromAscii('example.com'),
        rrtype: const DnsRecordTypeA(),
        rrclass: const DnsClassIN(),
        ttl: 1,
        data: DnsRecordDataA([192, 0, 2, 1]),
      );
      expect(record == same).toBeTruthy();
      expect(record.hashCode == same.hashCode).toBeTruthy();
      expect(record.toString() ==
              'DnsResourceRecord(example.com, DnsRecordType.a, ttl: 1)')
          .toBeTruthy();
      expect(record == 'example.com').toEqual(false);
      final question = DnsQuestion(
          name: name,
          qtype: const DnsRecordTypeA(),
          qclass: const DnsClassIN());
      expect(question.toString() ==
              'DnsQuestion(example.com, DnsRecordType.a, DnsClass.in)')
          .toBeTruthy();
      expect(question ==
              DnsQuestion(
                  name: name,
                  qtype: const DnsRecordTypeAAAA(),
                  qclass: const DnsClassIN()))
          .toEqual(false);
      return const Pass();
    });
  exitCode = await runMain(suite, args);
}
