/// Behavioral mirrors of the Rust `tls13_handshake` test
/// suite: each `test` below matches one `#[test]` in
/// `tests/tls13_handshake.rs` (plus the `uint24` unit test,
/// mirrored behaviorally through public round-trips), with
/// a source-hygiene guard proving the port owns no protocol
/// state.
library;

import 'dart:io';
import 'dart:typed_data';

import 'package:coding_adventures_tls13_handshake/tls13_handshake.dart';
import 'package:test/test.dart';

const List<Tls13HandshakeType> _allTypes = [
  Tls13HandshakeType.clientHello,
  Tls13HandshakeType.serverHello,
  Tls13HandshakeType.newSessionTicket,
  Tls13HandshakeType.endOfEarlyData,
  Tls13HandshakeType.encryptedExtensions,
  Tls13HandshakeType.certificate,
  Tls13HandshakeType.certificateRequest,
  Tls13HandshakeType.certificateVerify,
  Tls13HandshakeType.finished,
  Tls13HandshakeType.keyUpdate,
];

Tls13HandshakePolicy _policy(
  List<Tls13HandshakeType> types,
  int maximumBodyLength,
) =>
    Tls13HandshakePolicy(types, maximumBodyLength);

void main() {
  group('mirrors', () {
    test('constants and wire values match rfc 8446', () {
      expect(tls13HandshakeHeaderLength, 4);
      expect(tls13MaxHandshakeBodyLength, 0x00ffffff);
      expect(
        [for (final type in _allTypes) type.wireValue],
        [1, 2, 4, 5, 8, 11, 13, 15, 20, 24],
      );
    });

    test('policy is explicit duplicate free and protocol bounded', () {
      try {
        Tls13HandshakePolicy([], 0);
        fail('expected an error');
      } on HandshakeError catch (error) {
        expect(error.kind, HandshakeErrorKind.emptyHandshakeTypePolicy);
      }
      try {
        Tls13HandshakePolicy(
          [Tls13HandshakeType.finished, Tls13HandshakeType.finished],
          32,
        );
        fail('expected an error');
      } on HandshakeError catch (error) {
        expect(error.kind, HandshakeErrorKind.duplicateHandshakeType);
      }
      try {
        Tls13HandshakePolicy(
          [Tls13HandshakeType.finished],
          tls13MaxHandshakeBodyLength + 1,
        );
        fail('expected an error');
      } on HandshakeError catch (error) {
        expect(error.kind, HandshakeErrorKind.bodyLimitOutOfRange);
      }

      final emptyBodyPolicy = _policy([Tls13HandshakeType.endOfEarlyData], 0);
      expect(emptyBodyPolicy.allows(Tls13HandshakeType.endOfEarlyData), isTrue);
      expect(emptyBodyPolicy.allows(Tls13HandshakeType.finished), isFalse);
      expect(emptyBodyPolicy.maximumBodyLength, 0);

      final maximumPolicy = _policy(
        [Tls13HandshakeType.certificate],
        tls13MaxHandshakeBodyLength,
      );
      expect(
        maximumPolicy.maximumBodyLength,
        tls13MaxHandshakeBodyLength,
      );
    });

    test('every recognized wire type round trips', () {
      final policy = _policy(_allTypes, 16);

      for (final handshakeType in _allTypes) {
        final body = handshakeType == Tls13HandshakeType.endOfEarlyData
            ? Uint8List(0)
            : Uint8List.fromList('body'.codeUnits);
        final output = Uint8List.fromList(List<int>.filled(32, 0xa5));
        final used = encodeTls13Handshake(policy, handshakeType, body, output);
        final message = decodeTls13Handshake(
          policy,
          Uint8List.sublistView(output, 0, used),
        );

        expect(message.handshakeType, handshakeType);
        expect(message.body, body);
        expect(message.encoded, Uint8List.sublistView(output, 0, used));
        // The reference pins raw pointers; the behavioral
        // mirror pins the aliasing those pointers prove.
        output[0] = 0xff;
        expect(message.encoded[0], 0xff);
        if (body.isNotEmpty) {
          output[4] = 0xfe;
          expect(message.body[0], 0xfe);
        }
      }
    });

    test('uint24 length is network order and not truncated to u16', () {
      final policy = _policy([Tls13HandshakeType.certificate], 0x010203);
      final body = Uint8List.fromList(List<int>.filled(0x010203, 0x5a));
      final output = Uint8List.fromList(
        List<int>.filled(tls13HandshakeHeaderLength + body.length, 0xa5),
      );
      final used = encodeTls13Handshake(
        policy,
        Tls13HandshakeType.certificate,
        body,
        output,
      );

      expect(output.sublist(0, 4), [11, 0x01, 0x02, 0x03]);
      expect(used, output.length);
      expect(
        decodeTls13Handshake(policy, output).body,
        body,
      );
    });

    test('prefix decode returns exact message and stream tail', () {
      final policy = _policy([Tls13HandshakeType.finished], 16);
      final bytes = Uint8List.fromList([20, 0, 0, 3, 1, 2, 3, 24, 0, 0]);
      final (:message, :remainder) = decodeTls13HandshakePrefix(policy, bytes);

      expect(message.encoded, Uint8List.sublistView(bytes, 0, 7));
      expect(message.body, [1, 2, 3]);
      expect(remainder, Uint8List.sublistView(bytes, 7));
      try {
        decodeTls13Handshake(policy, bytes);
        fail('expected an error');
      } on HandshakeError catch (error) {
        expect(error.kind, HandshakeErrorKind.trailingData);
      }
    });

    test('malformed headers types lengths and bodies fail closed', () {
      final policy = _policy([Tls13HandshakeType.finished], 3);
      final cases = <List<int>, HandshakeErrorKind>{
        [20, 0, 0]: HandshakeErrorKind.truncatedHeader,
        [254, 0, 0, 0]: HandshakeErrorKind.unknownHandshakeType,
        [25, 0, 0, 0]: HandshakeErrorKind.unknownHandshakeType,
        [24, 0, 0, 0]: HandshakeErrorKind.disallowedHandshakeType,
        [20, 0, 0, 4]: HandshakeErrorKind.bodyTooLong,
        [20, 0, 0, 2, 0]: HandshakeErrorKind.truncatedBody,
      };

      cases.forEach((bytes, expected) {
        try {
          decodeTls13Handshake(policy, Uint8List.fromList(bytes));
          fail('expected an error');
        } on HandshakeError catch (error) {
          expect(error.kind, expected);
        }
      });
    });

    test('encoder failure is atomic for every preflight rejection', () {
      final policy = _policy([Tls13HandshakeType.finished], 3);
      final cases = [
        (
          Tls13HandshakeType.keyUpdate,
          Uint8List(0),
          8,
          HandshakeErrorKind.disallowedHandshakeType,
        ),
        (
          Tls13HandshakeType.finished,
          Uint8List.fromList('four'.codeUnits),
          8,
          HandshakeErrorKind.bodyTooLong,
        ),
        (
          Tls13HandshakeType.finished,
          Uint8List.fromList('abc'.codeUnits),
          6,
          HandshakeErrorKind.outputTooSmall,
        ),
      ];

      for (final (handshakeType, body, outputLength, expected) in cases) {
        final output = Uint8List.fromList(List<int>.filled(8, 0xa5));
        try {
          encodeTls13Handshake(
            policy,
            handshakeType,
            body,
            Uint8List.sublistView(output, 0, outputLength),
          );
          fail('expected an error');
        } on HandshakeError catch (error) {
          expect(error.kind, expected);
        }
        expect(output, List<int>.filled(8, 0xa5));
      }
    });

    test('errors are payload free stable categories', () {
      // The reference pins `size_of` equality (the error holds
      // only the kind); the behavioral mirror pins that the
      // rendering retains no input bytes or lengths.
      final error = _decodeExpectError(
        _policy([Tls13HandshakeType.finished], 8),
        Uint8List.fromList([20, 0, 0]),
      );
      expect(error.kind, HandshakeErrorKind.truncatedHeader);
      expect(
        '$error',
        'TLS 1.3 handshake framing error TruncatedHeader',
      );
      expect('$error'.contains('20'), isFalse);
    });

    test('uint24 helpers cover boundaries behaviorally', () {
      // The reference unit test drives the private helpers
      // directly; the port mirrors it through public
      // encode/decode round-trips at the same boundary lengths.
      for (final value in [0, 1, 0xff, 0x0100, 0x010203]) {
        final policy = _policy([Tls13HandshakeType.certificate], value);
        final body = Uint8List.fromList(List<int>.filled(value, 0x5a));
        final output = Uint8List(tls13HandshakeHeaderLength + value);
        final used = encodeTls13Handshake(
          policy,
          Tls13HandshakeType.certificate,
          body,
          output,
        );
        expect(used, tls13HandshakeHeaderLength + value);
        final message = decodeTls13Handshake(policy, output);
        expect(message.body, body);
      }
      // The maximum length encodes to three 0xff bytes.
      final maxPolicy = _policy(
        [Tls13HandshakeType.certificate],
        tls13MaxHandshakeBodyLength,
      );
      final maxBody = Uint8List.fromList(
        List<int>.filled(tls13MaxHandshakeBodyLength, 0x5a),
      );
      final maxOutput = Uint8List(tls13HandshakeHeaderLength + maxBody.length);
      encodeTls13Handshake(
        maxPolicy,
        Tls13HandshakeType.certificate,
        maxBody,
        maxOutput,
      );
      expect(maxOutput.sublist(1, 4), [0xff, 0xff, 0xff]);
      expect(
        decodeTls13Handshake(maxPolicy, maxOutput).body.length,
        tls13MaxHandshakeBodyLength,
      );
    });

    test('source owns no protocol state', () {
      final source = File(
        'lib/src/tls13_handshake.dart',
      ).readAsStringSync();
      expect(source.contains('decodeTls13HandshakePrefix'), isTrue);
      expect(source.contains('encodeTls13Handshake'), isTrue);
      for (final forbidden in [
        'reassemble(',
        'Buffer(',
        'BytesBuilder',
        'transcriptHash',
        'parseBody',
        'decrypt(',
      ]) {
        expect(
          source.contains(forbidden),
          isFalse,
          reason: 'forbidden: $forbidden',
        );
      }
    });
  });
}

HandshakeError _decodeExpectError(
    Tls13HandshakePolicy policy, Uint8List input) {
  try {
    decodeTls13Handshake(policy, input);
    fail('expected an error');
  } on HandshakeError catch (error) {
    return error;
  }
}
