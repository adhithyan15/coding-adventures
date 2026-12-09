/// Property tests for
/// `coding_adventures_tls13_client_hello_message` over the
/// in-lane `pbt` package: an independent frame model and
/// accessor consistency. Fixed seeds.
library;

import 'dart:typed_data';

import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:coding_adventures_tls13_client_hello_message/tls13_client_hello_message.dart';
import 'package:coding_adventures_tls13_extension_block/tls13_extension_block.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

BigInt _b(int v) => BigInt.from(v);

int _u16(Uint8List bytes, int offset) =>
    (bytes[offset] << 8) | bytes[offset + 1];

/// Independent frame model: parse [bytes] with the reference
/// check order and return the expected outcome tag. The
/// extension region holds only well-formed empty entries, so
/// entry framing always decodes and only the tail agreement
/// and the minimum can fire.
String _model(Uint8List bytes, int maxSuites) {
  if (bytes.length < 35) return 'missingFixedFields';
  if (_u16(bytes, 0) != 0x0303) return 'invalidLegacyVersion';
  final sessionLength = bytes[34];
  if (sessionLength > 32) return 'legacySessionIdTooLong';
  final sessionEnd = 35 + sessionLength;
  if (bytes.length < sessionEnd) return 'truncatedLegacySessionId';
  if (bytes.length < sessionEnd + 2) return 'missingCipherSuiteLength';
  final suiteLength = _u16(bytes, sessionEnd);
  if (suiteLength == 0) return 'emptyCipherSuiteList';
  if (suiteLength & 1 != 0) return 'oddCipherSuiteLength';
  if (suiteLength ~/ 2 > maxSuites) return 'tooManyCipherSuites';
  final suitesEnd = sessionEnd + 2 + suiteLength;
  if (bytes.length < suitesEnd) return 'truncatedCipherSuites';
  if (bytes.length <= suitesEnd) return 'missingCompressionMethodsLength';
  final compressionLength = bytes[suitesEnd];
  if (bytes.length < suitesEnd + 1 + compressionLength) {
    return 'truncatedCompressionMethods';
  }
  if (compressionLength != 1 || bytes[suitesEnd + 1] != 0) {
    return 'invalidCompressionMethods';
  }
  final extStart = suitesEnd + 2;
  if (bytes.length < extStart + 2) return 'extensions';
  final extLength = _u16(bytes, extStart);
  if (bytes.length != extStart + 2 + extLength) return 'extensions';
  if (extLength < 7) return 'extensionVectorTooShort';
  return 'ok';
}

String _actual(ClientHelloError error) {
  const map = {
    'missing ClientHello fixed fields': 'missingFixedFields',
    'invalid ClientHello legacy version': 'invalidLegacyVersion',
    'ClientHello legacy session ID is too long': 'legacySessionIdTooLong',
    'truncated ClientHello legacy session ID': 'truncatedLegacySessionId',
    'missing ClientHello cipher-suite length': 'missingCipherSuiteLength',
    'empty ClientHello cipher-suite list': 'emptyCipherSuiteList',
    'odd ClientHello cipher-suite length': 'oddCipherSuiteLength',
    'ClientHello cipher-suite list exceeds caller limit': 'tooManyCipherSuites',
    'truncated ClientHello cipher-suite list': 'truncatedCipherSuites',
    'missing ClientHello compression-method length':
        'missingCompressionMethodsLength',
    'truncated ClientHello compression methods': 'truncatedCompressionMethods',
    'invalid ClientHello compression methods': 'invalidCompressionMethods',
    'ClientHello extension vector is too short': 'extensionVectorTooShort',
    'invalid ClientHello extension vector': 'extensions',
  };
  return map['$error']!;
}

void main() {
  group('properties', () {
    test('frame model over hostile lengths', () {
      // ((version, drop, sidLen), (suiteHi, suiteLo, maxSuites),
      // (compLen, compByte, extIdx)).
      final gen = Gen.tuple3(
        Gen.tuple3(
          Gen.integer(_b(0), _b(5)),
          Gen.integer(_b(0), _b(5)),
          Gen.integer(_b(0), _b(40)),
        ),
        Gen.tuple3(
          Gen.integer(_b(0), _b(2)),
          Gen.integer(_b(0), _b(12)),
          Gen.integer(_b(1), _b(8)),
        ),
        Gen.tuple3(
          Gen.integer(_b(0), _b(3)),
          Gen.integer(_b(0), _b(2)),
          Gen.integer(_b(0), _b(3)),
        ),
      );
      _check(
        'frame model',
        checkProperty<
            (
              (BigInt, BigInt, BigInt),
              (BigInt, BigInt, BigInt),
              (BigInt, BigInt, BigInt)
            )>(
          _b(16001),
          PbtOptions(numTests: 500, seed: _b(16001)),
          (rng) => gen.sample(rng),
          (t) {
            const versions = [0x0303, 0x0301, 0x0304, 0x0000, 0xfefe, 0x0303];
            final version = versions[t.$1.$1.toInt()];
            final drop = t.$1.$2.toInt();
            final sessionLength = t.$1.$3.toInt();
            final suiteLength = t.$2.$1.toInt() * 256 + t.$2.$2.toInt();
            final maxSuites = t.$2.$3.toInt();
            final compressionLength = t.$3.$1.toInt();
            final compressionByte = t.$3.$2.toInt();
            const extPayloads = [0, 4, 8, 12];
            final extPayload = extPayloads[t.$3.$3.toInt()];

            final body = <int>[
              (version >> 8) & 0xff,
              version & 0xff,
              ...List<int>.filled(32, 0x11),
              sessionLength,
              ...List<int>.filled(sessionLength, 7),
            ];
            body.addAll([(suiteLength >> 8) & 0xff, suiteLength & 0xff]);
            body.addAll(List<int>.filled(suiteLength, 0x13));
            body.add(compressionLength);
            body.addAll(List<int>.filled(compressionLength, compressionByte));
            body.addAll([(extPayload >> 8) & 0xff, extPayload & 0xff]);
            // Distinct empty entries (type i), so the block
            // always decodes when the tail agrees.
            for (var i = 0; i < extPayload ~/ 4; i++) {
              body.addAll([0, i, 0, 0]);
            }
            final bytes = Uint8List.fromList(
              body.sublist(0, body.length - drop),
            );

            final expected = _model(bytes, maxSuites);
            String outcome;
            try {
              decodeClientHello(
                bytes,
                ClientHelloLimits(
                  maxSuites,
                  ExtensionBlockLimits(0xffff, 64),
                ),
              );
              outcome = 'ok';
            } on ClientHelloError catch (error) {
              outcome = _actual(error);
            }
            return outcome == expected;
          },
        ),
      );
    });

    test('accessors agree on valid bodies', () {
      // ((sessionLength, suiteCount), (suiteSeed, extEntries)).
      final gen = Gen.tuple2(
        Gen.tuple2(
          Gen.integer(_b(0), _b(32)),
          Gen.integer(_b(1), _b(6)),
        ),
        Gen.tuple2(
          Gen.integer(_b(0), _b(999)),
          Gen.integer(_b(2), _b(5)),
        ),
      );
      _check(
        'accessor agreement',
        checkProperty<((BigInt, BigInt), (BigInt, BigInt))>(
          _b(16002),
          PbtOptions(numTests: 300, seed: _b(16002)),
          (rng) => gen.sample(rng),
          (t) {
            final sessionLength = t.$1.$1.toInt();
            final suiteCount = t.$1.$2.toInt();
            var state = t.$2.$1.toInt() + 1;
            int next() {
              state = (state * 1103515245 + 12345) & 0x7fffffff;
              return state;
            }

            final suites = [
              for (var i = 0; i < suiteCount; i++) next() % 0x10000,
            ];
            // Distinct types: entry i uses type i, so the
            // block always decodes; two entries already clear
            // the 7-byte minimum.
            final extEntries = t.$2.$2.toInt();
            final extPayload = <int>[];
            for (var i = 0; i < extEntries; i++) {
              extPayload.addAll([0, i, 0, 1, next() % 256]);
            }
            final bytes = Uint8List.fromList([
              0x03,
              0x03,
              ...List<int>.filled(32, 0x11),
              sessionLength,
              ...List<int>.filled(sessionLength, 0x22),
              (suites.length * 2 >> 8) & 0xff,
              (suites.length * 2) & 0xff,
              for (final s in suites) ...[(s >> 8) & 0xff, s & 0xff],
              1,
              0,
              (extPayload.length >> 8) & 0xff,
              extPayload.length & 0xff,
              ...extPayload,
            ]);
            final message = decodeClientHello(
              bytes,
              ClientHelloLimits(8, ExtensionBlockLimits(0xffff, 64)),
            );
            if (message.cipherSuiteCount != suites.length) return false;
            for (var i = 0; i < suites.length; i++) {
              if (message.cipherSuite(i) != suites[i]) return false;
            }
            if (message.cipherSuites.toList().join(',') != suites.join(',')) {
              return false;
            }
            if (message.random.length != 32) return false;
            if (message.legacySessionId.length != sessionLength) return false;
            if (message.body.length != bytes.length) return false;
            for (var i = 0; i < bytes.length; i++) {
              if (message.body[i] != bytes[i]) return false;
            }
            return true;
          },
        ),
      );
    });
  });
}
