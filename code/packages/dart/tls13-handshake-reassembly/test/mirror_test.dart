/// Behavioral mirrors of the Rust `tls13_handshake_reassembly`
/// test suite: each `test` below matches one `#[test]` in
/// `tests/tls13_handshake_reassembly.rs`, plus a source-hygiene
/// guard proving the port retains only message bytes.
///
/// The reference `drop_clears_a_completed_message_from_caller_storage`
/// test has no Dart equivalent: Dart has no destructors, so
/// [Tls13HandshakeReassembler.reset] is the explicit clearing API
/// (mirrored by `explicit reset clears only the initialized storage
/// prefix`).
library;

import 'dart:io';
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
  group('mirrors', () {
    test('every header split retains an incomplete prefix', () {
      final wire = _encoded(
        Tls13HandshakeType.certificate,
        [1, 2, 3, 4],
      );

      for (var split = 1; split < 4; split++) {
        final storage = Uint8List(16);
        final reassembler = Tls13HandshakeReassembler(_policy(12), storage);
        expect(
          reassembler.pushAuthenticatedRecordContent(
            Uint8List.sublistView(wire, 0, split),
          ),
          ReassemblyIncomplete(split),
        );
        final progress = reassembler.pushAuthenticatedRecordContent(
          Uint8List.sublistView(wire, split),
        );
        if (progress is ReassemblyComplete) {
          expect(progress.consumed, wire.length - split);
          expect(progress.message.encoded, wire);
        } else {
          fail('message should be complete');
        }
      }
    });

    test('body can span multiple authenticated fragments', () {
      final wire = _encoded(
        Tls13HandshakeType.certificate,
        [10, 20, 30, 40, 50],
      );
      final storage = Uint8List(16);
      final reassembler = Tls13HandshakeReassembler(_policy(12), storage);

      for (final fragment in [
        Uint8List.sublistView(wire, 0, 5),
        Uint8List.sublistView(wire, 5, 7),
      ]) {
        expect(
          reassembler.pushAuthenticatedRecordContent(fragment).consumed,
          fragment.length,
        );
      }
      final progress = reassembler.pushAuthenticatedRecordContent(
        Uint8List.sublistView(wire, 7),
      );
      if (progress is ReassemblyComplete) {
        expect(progress.consumed, 2);
        expect(progress.message.body, [10, 20, 30, 40, 50]);
      } else {
        fail('message should be complete');
      }
    });

    test('coalesced tail remains with caller for next message', () {
      final first = _encoded(Tls13HandshakeType.encryptedExtensions, [1, 2]);
      final second = _encoded(Tls13HandshakeType.finished, [3, 4, 5]);
      final coalesced = Uint8List.fromList([...first, ...second]);
      final storage = Uint8List(16);
      final reassembler = Tls13HandshakeReassembler(_policy(12), storage);

      final firstProgress = reassembler.pushAuthenticatedRecordContent(
        coalesced,
      );
      if (firstProgress is! ReassemblyComplete) {
        fail('first message should be complete');
      }
      expect(firstProgress.message.encoded, first);
      expect(firstProgress.consumed, first.length);

      final secondProgress = reassembler.pushAuthenticatedRecordContent(
        Uint8List.sublistView(coalesced, firstProgress.consumed),
      );
      if (secondProgress is! ReassemblyComplete) {
        fail('second message should be complete');
      }
      expect(secondProgress.consumed, second.length);
      expect(secondProgress.message.encoded, second);
    });

    test('progress debug is redacted for incomplete and complete messages', () {
      final wire = _encoded(
        Tls13HandshakeType.certificate,
        [0xa5, 0x5a],
      );
      final storage = Uint8List(16);
      final reassembler = Tls13HandshakeReassembler(_policy(12), storage);

      final incomplete = reassembler.pushAuthenticatedRecordContent(
        Uint8List.sublistView(wire, 0, 2),
      );
      expect('$incomplete', 'ReassemblyProgress::Incomplete');

      final complete = reassembler.pushAuthenticatedRecordContent(
        Uint8List.sublistView(wire, 2),
      );
      expect('$complete', 'ReassemblyProgress::Complete');
    });

    test('caller can replay a partial coalesced tail in order', () {
      final first = _encoded(Tls13HandshakeType.encryptedExtensions, []);
      final second = _encoded(Tls13HandshakeType.finished, [9, 8]);
      final recordOne = Uint8List.fromList([
        ...first,
        ...Uint8List.sublistView(second, 0, 2),
      ]);
      final storage = Uint8List(16);
      final reassembler = Tls13HandshakeReassembler(_policy(12), storage);

      final firstProgress = reassembler.pushAuthenticatedRecordContent(
        recordOne,
      );
      if (firstProgress is! ReassemblyComplete) {
        fail('first message should be complete');
      }
      final firstConsumed = firstProgress.consumed;
      expect(firstConsumed, first.length);
      expect(
        reassembler.pushAuthenticatedRecordContent(
          Uint8List.sublistView(recordOne, firstConsumed),
        ),
        const ReassemblyIncomplete(2),
      );
      final secondProgress = reassembler.pushAuthenticatedRecordContent(
        Uint8List.sublistView(second, 2),
      );
      if (secondProgress is! ReassemblyComplete) {
        fail('second message should be complete');
      }
      expect(secondProgress.consumed, second.length - 2);
      expect(secondProgress.message.encoded, second);
    });

    test('exact storage capacity and empty body are supported', () {
      final wire = _encoded(
        Tls13HandshakeType.finished,
        [1, 2, 3, 4],
      );
      final storage = Uint8List(8);
      final reassembler = Tls13HandshakeReassembler(_policy(4), storage);
      expect(
        reassembler.pushAuthenticatedRecordContent(wire).isComplete,
        isTrue,
      );

      final empty = _encoded(Tls13HandshakeType.encryptedExtensions, []);
      final headerStorage = Uint8List(4);
      final emptyReassembler = Tls13HandshakeReassembler(
        _policy(4),
        headerStorage,
      );
      expect(
        emptyReassembler.pushAuthenticatedRecordContent(empty).isComplete,
        isTrue,
      );
    });

    test('constructor and declared capacity fail with payload free categories',
        () {
      final short = Uint8List(3);
      try {
        Tls13HandshakeReassembler(_policy(8), short);
        fail('expected an error');
      } on ReassemblyError catch (error) {
        expect(error.kind, const StorageTooSmall());
      }

      final wire = _encoded(
        Tls13HandshakeType.certificate,
        List<int>.filled(5, 0xa5),
      );
      final storage = Uint8List(8);
      final reassembler = Tls13HandshakeReassembler(_policy(8), storage);
      try {
        reassembler.pushAuthenticatedRecordContent(wire);
        fail('expected an error');
      } on ReassemblyError catch (error) {
        expect(error.kind, const MessageTooLargeForStorage());
        // Dart carries the `Display` text (single rendering
        // channel); the struct-`Debug` form is pinned by the
        // differential's driver-side reconstruction instead.
        expect('$error'.contains('165'), isFalse);
        expect('$error'.contains('a5'), isFalse);
      }
    });

    test('header policy failures clear state and retain only a category', () {
      final storage = Uint8List(16);
      final restricted = Tls13HandshakePolicy(
        [Tls13HandshakeType.finished],
        4,
      );
      final reassembler = Tls13HandshakeReassembler(restricted, storage);

      final disallowed = _encoded(Tls13HandshakeType.certificate, [1]);
      try {
        reassembler.pushAuthenticatedRecordContent(disallowed);
        fail('expected an error');
      } on ReassemblyError catch (error) {
        expect(
          error.kind,
          const HandshakeFraming(HandshakeErrorKind.disallowedHandshakeType),
        );
      }

      final allowed = _encoded(Tls13HandshakeType.finished, [2]);
      expect(
        reassembler.pushAuthenticatedRecordContent(allowed).isComplete,
        isTrue,
      );
    });

    test('over policy length fails when header becomes complete', () {
      final storage = Uint8List(16);
      final reassembler = Tls13HandshakeReassembler(_policy(2), storage);
      final header = Uint8List.fromList(
        [Tls13HandshakeType.certificate.wireValue, 0, 0, 3],
      );
      try {
        reassembler.pushAuthenticatedRecordContent(header);
        fail('expected an error');
      } on ReassemblyError catch (error) {
        expect(
          error.kind,
          const HandshakeFraming(HandshakeErrorKind.bodyTooLong),
        );
      }
    });

    test('explicit reset clears only the initialized storage prefix', () {
      final storage = Uint8List.fromList(List<int>.filled(12, 0xcc));
      final reassembler = Tls13HandshakeReassembler(_policy(8), storage);
      expect(
        reassembler.pushAuthenticatedRecordContent(
          Uint8List.fromList([11, 0, 0]),
        ),
        const ReassemblyIncomplete(3),
      );
      reassembler.reset();
      expect(storage.sublist(0, 3), [0, 0, 0]);
      expect(storage.sublist(3), List<int>.filled(9, 0xcc));
    });

    test('empty push is a bounded no op', () {
      final storage = Uint8List(8);
      final reassembler = Tls13HandshakeReassembler(_policy(4), storage);
      expect(
        reassembler.pushAuthenticatedRecordContent(Uint8List(0)),
        const ReassemblyIncomplete(0),
      );
    });

    test('source retains only message bytes', () {
      final source = File(
        'lib/src/tls13_handshake_reassembly.dart',
      ).readAsStringSync();
      expect(
        source.contains('pushAuthenticatedRecordContent'),
        isTrue,
      );
      for (final forbidden in [
        'transcript(',
        'Transcript(',
        'verify(',
        'decrypt(',
        'sign(',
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
