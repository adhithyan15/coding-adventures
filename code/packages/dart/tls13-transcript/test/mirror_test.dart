/// Behavioral mirrors of the Rust `tls13_transcript` test
/// suite: each `test` below matches one `#[test]` in
/// `tests/tls13_transcript.rs`, plus a source-hygiene guard
/// proving the port retains only hash states.
library;

import 'dart:io';
import 'dart:typed_data';

import 'package:coding_adventures_sha256/coding_adventures_sha256.dart'
    as sha256;
import 'package:coding_adventures_sha384/sha384.dart' as sha384;
import 'package:coding_adventures_tls13_cipher_suite_policy/tls13_cipher_suite_policy.dart';
import 'package:coding_adventures_tls13_transcript/tls13_transcript.dart';
import 'package:test/test.dart';

SelectedCipherSuite _selectedSuite(CipherSuite suite) {
  final entry = CipherSuitePolicyEntry(suite, BigInt.from(1024));
  return CipherSuitePolicy([entry]).select(suite.wireId);
}

PendingTls13Transcript _transcript(int limit) =>
    PendingTls13Transcript(TranscriptPolicy(limit));

String _hex(Uint8List bytes) =>
    bytes.map((b) => b.toRadixString(16).padLeft(2, '0')).join();

void main() {
  group('mirrors', () {
    test('policy requires a nonzero sha256 bounded limit', () {
      for (final limit in [0, tls13MaxTranscriptBytes + 1]) {
        try {
          TranscriptPolicy(limit);
          fail('expected an error');
        } on TranscriptError catch (error) {
          expect(
            error.kind,
            TranscriptErrorKind.transcriptLimitOutOfRange,
          );
        }
      }

      final maximum = TranscriptPolicy(tls13MaxTranscriptBytes);
      expect(maximum.maximumObservedBytes, tls13MaxTranscriptBytes);
    });

    test(
        'preselection hashes both algorithms and selection keeps the suite binding',
        () {
      final segments = [
        Uint8List.fromList('client'.codeUnits),
        Uint8List.fromList('-'.codeUnits),
        Uint8List.fromList('hello'.codeUnits),
      ];
      final whole = Uint8List.fromList('client-hello'.codeUnits);

      final cases = [
        (
          CipherSuite.tlsAes128GcmSha256,
          HkdfHash.sha256,
          sha256.sha256(whole),
        ),
        (
          CipherSuite.tlsAes256GcmSha384,
          HkdfHash.sha384,
          sha384.sha384(whole),
        ),
        (
          CipherSuite.tlsChacha20Poly1305Sha256,
          HkdfHash.sha256,
          sha256.sha256(whole),
        ),
      ];

      for (final (suite, algorithm, expected) in cases) {
        final pending = _transcript(64);
        for (final segment in segments) {
          pending.update(segment);
        }
        expect(pending.observedBytes, whole.length);

        final selectedSuite = _selectedSuite(suite);
        final selected = pending.select(selectedSuite);
        expect(selected.selectedSuite, selectedSuite);
        expect(selected.snapshot().algorithm, algorithm);
        expect(selected.snapshot().asBytes(), expected);
        expect(selected.observedBytes, whole.length);
      }
    });

    test('snapshots are non destructive and updates continue the same history',
        () {
      final pending = _transcript(64);
      pending.update(Uint8List.fromList('ab'.codeUnits));
      final selected = pending.select(
        _selectedSuite(CipherSuite.tlsAes128GcmSha256),
      );

      final prefix = selected.snapshot();
      expect(
        prefix.asBytes(),
        sha256.sha256(Uint8List.fromList('ab'.codeUnits)),
      );
      expect(selected.snapshot(), prefix);

      selected.update(Uint8List.fromList('c'.codeUnits));
      expect(
        selected.snapshot().asBytes(),
        sha256.sha256(Uint8List.fromList('abc'.codeUnits)),
      );
    });

    test('cumulative limit failure is atomic before and after selection', () {
      final pending = _transcript(3);
      pending.update(Uint8List.fromList('ab'.codeUnits));
      try {
        pending.update(Uint8List.fromList('cd'.codeUnits));
        fail('expected an error');
      } on TranscriptError catch (error) {
        expect(error.kind, TranscriptErrorKind.transcriptLimitExceeded);
      }
      expect(pending.observedBytes, 2);

      final selected = pending.select(
        _selectedSuite(CipherSuite.tlsAes128GcmSha256),
      );
      final before = selected.snapshot();
      try {
        selected.update(Uint8List.fromList('cd'.codeUnits));
        fail('expected an error');
      } on TranscriptError catch (error) {
        expect(error.kind, TranscriptErrorKind.transcriptLimitExceeded);
      }
      expect(selected.snapshot(), before);
      expect(selected.observedBytes, 2);
    });

    test('hello retry request rewrite matches independent sha vectors', () {
      final clientHello = Uint8List.fromList([1, 0, 0, 3, 1, 2, 3]);
      final cases = [
        (
          CipherSuite.tlsAes128GcmSha256,
          '64459fff8d1913bf676ed64a76e05832aa8827658cbe7c1bcdccda9d30b9c5bc',
        ),
        (
          CipherSuite.tlsAes256GcmSha384,
          '1587f968180088b7fb76e813ab672a832160566f09240cfc79078d0438256d3de3f2c1df89863e76edfc88190c00a43f',
        ),
      ];

      for (final (suite, expected) in cases) {
        final pending = _transcript(128);
        pending.update(clientHello);
        final selected = pending.select(_selectedSuite(suite));
        selected.applyHelloRetryRequest();

        expect(_hex(selected.snapshot().asBytes()), expected);
        expect(selected.helloRetryRequestApplied, isTrue);
        expect(selected.observedBytes, clientHello.length);
      }
    });

    test('hello retry request is one shot and rejection preserves state', () {
      final pending = _transcript(64);
      pending.update(Uint8List.fromList([1, 0, 0, 0]));
      final selected = pending.select(
        _selectedSuite(CipherSuite.tlsAes128GcmSha256),
      );
      selected.applyHelloRetryRequest();
      final before = selected.snapshot();

      try {
        selected.applyHelloRetryRequest();
        fail('expected an error');
      } on TranscriptError catch (error) {
        expect(
          error.kind,
          TranscriptErrorKind.helloRetryRequestAlreadyApplied,
        );
      }
      expect(selected.snapshot(), before);
    });

    test('caller accepted bytes after retry extend the synthetic history', () {
      final clientHello = Uint8List.fromList([1, 0, 0, 0]);
      final helloRetryRequest = Uint8List.fromList([2, 0, 0, 1, 0xaa]);
      final clientHelloHash = sha256.sha256(clientHello);
      final synthetic = Uint8List.fromList([
        254,
        0,
        0,
        32,
        ...clientHelloHash,
        ...helloRetryRequest,
      ]);

      final pending = _transcript(64);
      pending.update(clientHello);
      final selected = pending.select(
        _selectedSuite(CipherSuite.tlsAes128GcmSha256),
      );
      selected.applyHelloRetryRequest();
      selected.update(helloRetryRequest);

      expect(selected.snapshot().asBytes(), sha256.sha256(synthetic));
      expect(
        selected.observedBytes,
        clientHello.length + helloRetryRequest.length,
      );
    });

    test('errors are payload free stable categories', () {
      // The reference pins `size_of` equality (the error holds
      // only the kind); the behavioral mirror pins that the
      // rendering retains no caller lengths.
      late final TranscriptError error;
      try {
        TranscriptPolicy(0);
        fail('expected an error');
      } on TranscriptError catch (e) {
        error = e;
      }
      expect(error.kind, TranscriptErrorKind.transcriptLimitOutOfRange);
      expect(
        '$error',
        'TLS 1.3 transcript error TranscriptLimitOutOfRange',
      );
      expect('$error'.contains('2305843009213693952'), isFalse);
    });

    test('source retains only hash states', () {
      final source = File(
        'lib/src/tls13_transcript.dart',
      ).readAsStringSync();
      expect(source.contains('Sha256Hasher'), isTrue);
      expect(source.contains('Sha384Hasher'), isTrue);
      for (final forbidden in [
        'transcript(',
        'selectSuite(',
        'parseHandshake',
        'x509',
        'certificate(',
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
