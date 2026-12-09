/// Edge tests for `coding_adventures_tls13_handshake`:
/// exact renderings, equality, policy order, the full
/// unknown-type sweep, and boundary capacities.
library;

import 'dart:typed_data';

import 'package:coding_adventures_tls13_handshake/tls13_handshake.dart';
import 'package:test/test.dart';

void main() {
  group('edges', () {
    test('errors render every stable spelling', () {
      final cases = <HandshakeErrorKind, String>{
        HandshakeErrorKind.emptyHandshakeTypePolicy: 'EmptyHandshakeTypePolicy',
        HandshakeErrorKind.duplicateHandshakeType: 'DuplicateHandshakeType',
        HandshakeErrorKind.bodyLimitOutOfRange: 'BodyLimitOutOfRange',
        HandshakeErrorKind.truncatedHeader: 'TruncatedHeader',
        HandshakeErrorKind.unknownHandshakeType: 'UnknownHandshakeType',
        HandshakeErrorKind.disallowedHandshakeType: 'DisallowedHandshakeType',
        HandshakeErrorKind.bodyTooLong: 'BodyTooLong',
        HandshakeErrorKind.truncatedBody: 'TruncatedBody',
        HandshakeErrorKind.trailingData: 'TrailingData',
        HandshakeErrorKind.outputTooSmall: 'OutputTooSmall',
      };
      cases.forEach((kind, debug) {
        expect(kind.debugName, debug);
        expect(
          '${HandshakeError(kind)}',
          'TLS 1.3 handshake framing error $debug',
        );
      });
    });

    test('types render every wire spelling', () {
      final cases = <Tls13HandshakeType, String>{
        Tls13HandshakeType.clientHello: 'ClientHello',
        Tls13HandshakeType.serverHello: 'ServerHello',
        Tls13HandshakeType.newSessionTicket: 'NewSessionTicket',
        Tls13HandshakeType.endOfEarlyData: 'EndOfEarlyData',
        Tls13HandshakeType.encryptedExtensions: 'EncryptedExtensions',
        Tls13HandshakeType.certificate: 'Certificate',
        Tls13HandshakeType.certificateRequest: 'CertificateRequest',
        Tls13HandshakeType.certificateVerify: 'CertificateVerify',
        Tls13HandshakeType.finished: 'Finished',
        Tls13HandshakeType.keyUpdate: 'KeyUpdate',
      };
      cases.forEach((type, debug) {
        expect(type.debugName, debug);
      });
    });

    test('policies render the derived debug and compare by value', () {
      final policy = Tls13HandshakePolicy(
        Tls13HandshakeType.values,
        16,
      );
      // All ten types set bits 0..9: 0x3ff.
      expect(
        '$policy',
        'Tls13HandshakePolicy { allowed_handshake_types: 1023, '
            'maximum_body_length: 16 }',
      );
      expect(
        policy,
        Tls13HandshakePolicy(Tls13HandshakeType.values, 16),
      );
      expect(
        policy.hashCode,
        Tls13HandshakePolicy(Tls13HandshakeType.values, 16).hashCode,
      );
      expect(
        policy ==
            Tls13HandshakePolicy(
              [Tls13HandshakeType.finished],
              16,
            ),
        isFalse,
      );
      expect(
        policy == Tls13HandshakePolicy(Tls13HandshakeType.values, 17),
        isFalse,
      );
      expect(policy == 'not a policy', isFalse);

      const error = HandshakeError(HandshakeErrorKind.trailingData);
      expect(error, const HandshakeError(HandshakeErrorKind.trailingData));
      expect(
        error.hashCode,
        const HandshakeError(HandshakeErrorKind.trailingData).hashCode,
      );
      expect(
        error == const HandshakeError(HandshakeErrorKind.truncatedBody),
        isFalse,
      );
      expect(error == 'not an error', isFalse);
    });

    test('messages compare by value and alias the tail', () {
      Tls13HandshakeMessage decode(List<int> bytes) => decodeTls13Handshake(
            Tls13HandshakePolicy(Tls13HandshakeType.values, 16),
            Uint8List.fromList(bytes),
          );
      final messageA = decode([20, 0, 0, 3, 1, 2, 3]);
      final messageB = decode([20, 0, 0, 3, 1, 2, 3]);
      expect(messageA, messageB);
      expect(messageA.hashCode, messageB.hashCode);
      expect(messageA, messageA);
      expect(messageA == decode([20, 0, 0, 3, 1, 2, 4]), isFalse);
      expect(messageA == decode([24, 0, 0, 3, 1, 2, 3]), isFalse);
      expect(messageA == decode([20, 0, 0, 2, 1, 2]), isFalse);
      expect(messageA == 'not a message', isFalse);

      final bytes = Uint8List.fromList([20, 0, 0, 3, 1, 2, 3, 24, 0, 0]);
      final (:message, :remainder) = decodeTls13HandshakePrefix(
        Tls13HandshakePolicy([Tls13HandshakeType.finished], 16),
        bytes,
      );
      expect(message, messageA);
      bytes[7] = 0xff;
      expect(remainder[0], 0xff);
    });

    test('policy checks run empty range then duplicates', () {
      // Empty wins over an out-of-range ceiling.
      try {
        Tls13HandshakePolicy([], tls13MaxHandshakeBodyLength + 1);
        fail('expected an error');
      } on HandshakeError catch (error) {
        expect(error.kind, HandshakeErrorKind.emptyHandshakeTypePolicy);
      }
      // Range wins over duplicates.
      try {
        Tls13HandshakePolicy(
          [Tls13HandshakeType.finished, Tls13HandshakeType.finished],
          tls13MaxHandshakeBodyLength + 1,
        );
        fail('expected an error');
      } on HandshakeError catch (error) {
        expect(error.kind, HandshakeErrorKind.bodyLimitOutOfRange);
      }
      // Late duplicates still fail.
      try {
        Tls13HandshakePolicy(
          [
            Tls13HandshakeType.clientHello,
            Tls13HandshakeType.serverHello,
            Tls13HandshakeType.clientHello,
          ],
          16,
        );
        fail('expected an error');
      } on HandshakeError catch (error) {
        expect(error.kind, HandshakeErrorKind.duplicateHandshakeType);
      }
      // Negative ceilings are unrepresentable as the reference
      // `usize` and join the out-of-range channel.
      for (final bad in [-1, -(1 << 40)]) {
        try {
          Tls13HandshakePolicy([Tls13HandshakeType.finished], bad);
          fail('expected an error');
        } on HandshakeError catch (error) {
          expect(error.kind, HandshakeErrorKind.bodyLimitOutOfRange);
        }
      }
    });

    test('every non-wire type byte is unknown', () {
      const known = {1, 2, 4, 5, 8, 11, 13, 15, 20, 24};
      final policy = Tls13HandshakePolicy(Tls13HandshakeType.values, 16);
      for (var byte = 0; byte < 256; byte++) {
        if (known.contains(byte)) {
          continue;
        }
        try {
          decodeTls13Handshake(
            policy,
            Uint8List.fromList([byte, 0, 0, 0]),
          );
          fail('expected an error for $byte');
        } on HandshakeError catch (error) {
          expect(
            error.kind,
            HandshakeErrorKind.unknownHandshakeType,
            reason: 'byte $byte',
          );
        }
      }
    });

    test('empty bodies decode for every allowed type', () {
      // Per-type body rules belong to later parsers: the framer
      // accepts an empty body under any allowed type.
      for (final type in Tls13HandshakeType.values) {
        final policy = Tls13HandshakePolicy([type], 16);
        final output = Uint8List(4);
        final used = encodeTls13Handshake(policy, type, Uint8List(0), output);
        expect(used, 4);
        final message = decodeTls13Handshake(policy, output);
        expect(message.handshakeType, type);
        expect(message.body, isEmpty);
        expect(message.encoded, output);
      }
    });
  });
}
