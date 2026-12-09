/// Edge tests for
/// `coding_adventures_tls13_handshake_reassembly`: exact
/// renderings, equality, clearing contracts, and boundary
/// pushes.
library;

import 'dart:typed_data';

import 'package:coding_adventures_tls13_handshake/tls13_handshake.dart';
import 'package:coding_adventures_tls13_handshake_reassembly/tls13_handshake_reassembly.dart';
import 'package:test/test.dart';

Tls13HandshakePolicy _policy(int maximumBodyLength) => Tls13HandshakePolicy(
      [
        Tls13HandshakeType.encryptedExtensions,
        Tls13HandshakeType.certificate,
        Tls13HandshakeType.finished,
      ],
      maximumBodyLength,
    );

Uint8List _encoded(Tls13HandshakeType handshakeType, List<int> body) {
  final bytes = Uint8List(body.length + 4);
  final used = encodeTls13Handshake(
    Tls13HandshakePolicy([handshakeType], body.length),
    handshakeType,
    Uint8List.fromList(body),
    bytes,
  );
  return Uint8List.sublistView(bytes, 0, used);
}

void main() {
  group('edges', () {
    test('errors render every nested spelling', () {
      final cases = <ReassemblyErrorKind, String>{
        const StorageTooSmall(): 'StorageTooSmall',
        const MessageTooLargeForStorage(): 'MessageTooLargeForStorage',
        const HandshakeFraming(
          HandshakeErrorKind.emptyHandshakeTypePolicy,
        ): 'HandshakeFraming(EmptyHandshakeTypePolicy)',
        const HandshakeFraming(
          HandshakeErrorKind.duplicateHandshakeType,
        ): 'HandshakeFraming(DuplicateHandshakeType)',
        const HandshakeFraming(
          HandshakeErrorKind.bodyLimitOutOfRange,
        ): 'HandshakeFraming(BodyLimitOutOfRange)',
        const HandshakeFraming(
          HandshakeErrorKind.truncatedHeader,
        ): 'HandshakeFraming(TruncatedHeader)',
        const HandshakeFraming(
          HandshakeErrorKind.unknownHandshakeType,
        ): 'HandshakeFraming(UnknownHandshakeType)',
        const HandshakeFraming(
          HandshakeErrorKind.disallowedHandshakeType,
        ): 'HandshakeFraming(DisallowedHandshakeType)',
        const HandshakeFraming(
          HandshakeErrorKind.bodyTooLong,
        ): 'HandshakeFraming(BodyTooLong)',
        const HandshakeFraming(
          HandshakeErrorKind.truncatedBody,
        ): 'HandshakeFraming(TruncatedBody)',
        const HandshakeFraming(
          HandshakeErrorKind.trailingData,
        ): 'HandshakeFraming(TrailingData)',
        const HandshakeFraming(
          HandshakeErrorKind.outputTooSmall,
        ): 'HandshakeFraming(OutputTooSmall)',
      };
      cases.forEach((kind, debug) {
        expect(
          '${ReassemblyError(kind)}',
          'TLS 1.3 handshake reassembly error $debug',
        );
      });
    });

    test('progress and errors compare by value', () {
      expect(
        const ReassemblyIncomplete(3),
        const ReassemblyIncomplete(3),
      );
      expect(
        const ReassemblyIncomplete(3).hashCode,
        const ReassemblyIncomplete(3).hashCode,
      );
      expect(
        const ReassemblyIncomplete(3) == const ReassemblyIncomplete(2),
        isFalse,
      );
      expect(
        const ReassemblyIncomplete(3) == 'not progress',
        isFalse,
      );

      final storage = Uint8List(16);
      final reassembler = Tls13HandshakeReassembler(_policy(12), storage);
      final wire = _encoded(Tls13HandshakeType.finished, [1, 2, 3]);
      final progressA = reassembler.pushAuthenticatedRecordContent(wire);
      final progressB = reassembler.pushAuthenticatedRecordContent(wire);
      expect(progressA, isA<ReassemblyComplete>());
      expect(progressA, progressB);
      expect(progressA.hashCode, progressB.hashCode);
      expect(
        progressA ==
            ReassemblyComplete(
              consumed: (progressA as ReassemblyComplete).consumed,
              message: decodeTls13Handshake(
                _policy(12),
                _encoded(Tls13HandshakeType.finished, [1, 2, 4]),
              ),
            ),
        isFalse,
      );
      expect(
        progressA == const ReassemblyIncomplete(7),
        isFalse,
      );

      const error = ReassemblyError(StorageTooSmall());
      expect(error, const ReassemblyError(StorageTooSmall()));
      expect(
        error.hashCode,
        const ReassemblyError(StorageTooSmall()).hashCode,
      );
      expect(
        error == const ReassemblyError(MessageTooLargeForStorage()),
        isFalse,
      );
      expect(
        const HandshakeFraming(HandshakeErrorKind.bodyTooLong) ==
            const HandshakeFraming(HandshakeErrorKind.truncatedBody),
        isFalse,
      );
      expect(error == 'not an error', isFalse);
    });

    test('push after complete clears the previous encoding', () {
      final first = _encoded(Tls13HandshakeType.finished, [1, 2, 3]);
      final storage = Uint8List.fromList(List<int>.filled(16, 0xcc));
      final reassembler = Tls13HandshakeReassembler(_policy(12), storage);
      expect(
        reassembler.pushAuthenticatedRecordContent(first).isComplete,
        isTrue,
      );
      // One byte of the next message: the previous 7-byte
      // encoding is cleared first, then the new byte lands.
      final progress = reassembler.pushAuthenticatedRecordContent(
        Uint8List.fromList([20]),
      );
      expect(progress, const ReassemblyIncomplete(1));
      expect(storage[0], 20);
      expect(storage.sublist(1, first.length), List<int>.filled(6, 0));
      expect(storage.sublist(first.length), List<int>.filled(9, 0xcc));
    });

    test('reset on an empty reassembler leaves storage untouched', () {
      final storage = Uint8List.fromList(List<int>.filled(12, 0xcc));
      final reassembler = Tls13HandshakeReassembler(_policy(8), storage);
      reassembler.reset();
      expect(storage, List<int>.filled(12, 0xcc));
      // Still usable afterwards.
      final wire = _encoded(Tls13HandshakeType.finished, [1]);
      expect(
        reassembler.pushAuthenticatedRecordContent(wire).isComplete,
        isTrue,
      );
    });

    test('split unknown header fails and zeroes the prefix', () {
      final storage = Uint8List.fromList(List<int>.filled(16, 0xcc));
      final reassembler = Tls13HandshakeReassembler(_policy(12), storage);
      expect(
        reassembler.pushAuthenticatedRecordContent(
          Uint8List.fromList([254]),
        ),
        const ReassemblyIncomplete(1),
      );
      try {
        reassembler.pushAuthenticatedRecordContent(
          Uint8List.fromList([0, 0, 0]),
        );
        fail('expected an error');
      } on ReassemblyError catch (error) {
        expect(
          error.kind,
          const HandshakeFraming(HandshakeErrorKind.unknownHandshakeType),
        );
      }
      expect(storage.sublist(0, 4), [0, 0, 0, 0]);
      expect(storage.sublist(4), List<int>.filled(12, 0xcc));
      // Clean state resumes with a valid message.
      final wire = _encoded(Tls13HandshakeType.finished, [1]);
      expect(
        reassembler.pushAuthenticatedRecordContent(wire).isComplete,
        isTrue,
      );
    });

    test('empty push on a complete reassembler clears and idles', () {
      final wire = _encoded(Tls13HandshakeType.finished, [1, 2, 3]);
      final storage = Uint8List.fromList(List<int>.filled(16, 0xcc));
      final reassembler = Tls13HandshakeReassembler(_policy(12), storage);
      expect(
        reassembler.pushAuthenticatedRecordContent(wire).isComplete,
        isTrue,
      );
      expect(
        reassembler.pushAuthenticatedRecordContent(Uint8List(0)),
        const ReassemblyIncomplete(0),
      );
      expect(storage.sublist(0, wire.length), List<int>.filled(7, 0));
      expect(storage.sublist(wire.length), List<int>.filled(9, 0xcc));
    });
  });
}
