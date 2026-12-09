/// Edge tests for `tls13_aes128_gcm_record`: byte-exact
/// renderings (the differential re-verifies the full spellings
/// against the reference binary), kind equality, length
/// boundaries, policy-vs-framing failures, and open-path error
/// channels.
library;

import 'dart:typed_data';

import 'package:coding_adventures_hkdf/hkdf.dart';
import 'package:coding_adventures_tls13_aes128_gcm_record/tls13_aes128_gcm_record.dart';
import 'package:coding_adventures_tls13_cipher_suite_policy/tls13_cipher_suite_policy.dart';
import 'package:coding_adventures_tls13_inner_plaintext/tls13_inner_plaintext.dart';
import 'package:coding_adventures_tls13_record/tls13_record.dart';
import 'package:coding_adventures_tls13_record_protection_state/tls13_record_protection_state.dart';
import 'package:coding_adventures_tls13_traffic_key_material/tls13_traffic_key_material.dart';
import 'package:test/test.dart';

SelectedCipherSuite _selected(CipherSuite suite, int limit) {
  final entry = CipherSuitePolicyEntry(suite, BigInt.from(limit));
  return CipherSuitePolicy([entry]).select(suite.wireId);
}

class _Endpoint {
  _Endpoint(this.storage, this.material, this.state);

  final TrafficKeyMaterialStorage storage;
  final TrafficKeyMaterial material;
  final RecordProtectionState state;
}

_Endpoint _endpoint(
  SelectedCipherSuite suite,
  FixedHkdfHash hash,
  int fill,
) {
  final prk = HkdfPrk.importExact(
    hash,
    Uint8List.fromList(List<int>.filled(hash.hashLen, fill)),
  );
  final storage = TrafficKeyMaterialStorage(suite);
  final material = deriveTrafficKeyMaterial(prk, storage);
  return _Endpoint(storage, material, RecordProtectionState(material));
}

(Tls13CiphertextPolicy, Tls13InnerPlaintextPolicy) _policies() => (
      Tls13CiphertextPolicy(1024),
      Tls13InnerPlaintextPolicy(
        [TlsContentType.handshake, TlsContentType.applicationData],
        1008,
      ),
    );

int _seal(
  _Endpoint endpoint,
  Tls13CiphertextPolicy ciphertextPolicy,
  Tls13InnerPlaintextPolicy innerPolicy,
  TlsContentType type,
  List<int> content,
  int padding,
  Uint8List scratch,
  Uint8List output,
) =>
    sealTls13Aes128GcmRecord(
      endpoint.state,
      ciphertextPolicy,
      innerPolicy,
      Tls13Plaintext(type, Uint8List.fromList(content), padding),
      scratch,
      output,
    );

void main() {
  group('edges', () {
    test('debug renderings are byte-exact', () {
      final plaintext = Tls13Plaintext(
        TlsContentType.handshake,
        Uint8List.fromList([1, 2, 3]),
        7,
      );
      // Exhaustive rendering: no trailing `..`.
      expect(
        '$plaintext',
        'Tls13Plaintext { content_type: Handshake, '
            'content: "[REDACTED]", padding_length: 7 }',
      );
      for (final entry in {
        TlsContentType.alert: 'Alert',
        TlsContentType.applicationData: 'ApplicationData',
        TlsContentType.changeCipherSpec: 'ChangeCipherSpec',
      }.entries) {
        final probe = Tls13Plaintext(entry.key, Uint8List(0), 0);
        expect(
          '$probe',
          'Tls13Plaintext { content_type: ${entry.value}, '
              'content: "[REDACTED]", padding_length: 0 }',
        );
      }

      final suite = _selected(CipherSuite.tlsAes128GcmSha256, 1);
      final write = _endpoint(suite, FixedHkdfHash.sha256, 0x42);
      final read = _endpoint(suite, FixedHkdfHash.sha256, 0x42);
      final (ciphertextPolicy, innerPolicy) = _policies();
      final scratch = Uint8List(64);
      final wire = Uint8List(96);
      final used = _seal(
        write,
        ciphertextPolicy,
        innerPolicy,
        TlsContentType.handshake,
        [9],
        0,
        scratch,
        wire,
      );
      final output = Uint8List(64);
      final opened = openTls13Aes128GcmRecord(
        read.state,
        ciphertextPolicy,
        innerPolicy,
        Uint8List.sublistView(wire, 0, used),
        output,
      );
      expect(
        '$opened',
        'OpenedTls13Record { content_type: Handshake, '
            'content: "[REDACTED]", .. }',
      );
      opened.dispose();
    });

    test('kinds and errors carry reference spellings', () {
      final kinds = <RecordProtectionErrorKind, String>{
        const UnsupportedCipherSuite(): 'UnsupportedCipherSuite',
        const ProtectionInvariantViolation(): 'InvariantViolation',
        const RecordFailure(RecordErrorKind.fragmentTooLong):
            'Record(FragmentTooLong)',
        const RecordFailure(RecordErrorKind.truncatedHeader):
            'Record(TruncatedHeader)',
        const InnerPlaintextFailure(
          InnerPlaintextErrorKind.disallowedContentType,
        ): 'InnerPlaintext(DisallowedContentType)',
        const InnerPlaintextFailure(
          InnerPlaintextErrorKind.innerPlaintextTooLong,
        ): 'InnerPlaintext(InnerPlaintextTooLong)',
        const StateFailure(
          RecordProtectionStateError.sequenceExhausted,
        ): 'State(SequenceExhausted)',
        const StateFailure(
          RecordProtectionStateError.unsupportedSuiteParameters,
        ): 'State(UnsupportedSuiteParameters)',
        const CiphertextTooShort(): 'CiphertextTooShort',
        const ProtectionOutputTooSmall(): 'OutputTooSmall',
        const ProtectionLengthOverflow(): 'LengthOverflow',
        const AuthenticationFailed(): 'AuthenticationFailed',
        const AeadFailure(): 'AeadFailure',
      };
      for (final entry in kinds.entries) {
        expect(entry.key.debugName, entry.value);
        final error = RecordProtectionError(entry.key);
        expect(
          error.debugName,
          'RecordProtectionError { kind: ${entry.value} }',
        );
        expect(
          '$error',
          'TLS 1.3 AES-128-GCM record error ${entry.value}',
        );
      }
    });

    test('kinds and errors compare by category and payload', () {
      expect(
        const UnsupportedCipherSuite(),
        const UnsupportedCipherSuite(),
      );
      expect(
        const UnsupportedCipherSuite() == const AeadFailure(),
        isFalse,
      );
      expect(
        const ProtectionInvariantViolation(),
        const ProtectionInvariantViolation(),
      );
      expect(
        const ProtectionInvariantViolation() == const AeadFailure(),
        isFalse,
      );
      const recordLeft = RecordFailure(RecordErrorKind.fragmentTooLong);
      const recordRight = RecordFailure(RecordErrorKind.fragmentTooLong);
      const recordOther = RecordFailure(RecordErrorKind.truncatedHeader);
      expect(recordLeft, recordRight);
      expect(recordLeft.hashCode, recordRight.hashCode);
      expect(recordLeft == recordOther, isFalse);
      expect(recordLeft == const AeadFailure(), isFalse);
      expect(recordLeft == 'Record', isFalse);
      const innerLeft = InnerPlaintextFailure(
        InnerPlaintextErrorKind.disallowedContentType,
      );
      const innerRight = InnerPlaintextFailure(
        InnerPlaintextErrorKind.disallowedContentType,
      );
      const innerOther = InnerPlaintextFailure(
        InnerPlaintextErrorKind.innerPlaintextTooLong,
      );
      expect(innerLeft, innerRight);
      expect(innerLeft.hashCode, innerRight.hashCode);
      expect(innerLeft == innerOther, isFalse);
      expect(innerLeft == const AeadFailure(), isFalse);
      const stateLeft = StateFailure(
        RecordProtectionStateError.sequenceExhausted,
      );
      const stateRight = StateFailure(
        RecordProtectionStateError.sequenceExhausted,
      );
      const stateOther = StateFailure(
        RecordProtectionStateError.invariantViolation,
      );
      expect(stateLeft, stateRight);
      expect(stateLeft.hashCode, stateRight.hashCode);
      expect(stateLeft == stateOther, isFalse);
      expect(stateLeft == const AeadFailure(), isFalse);
      for (final kind in [
        const CiphertextTooShort(),
        const ProtectionOutputTooSmall(),
        const ProtectionLengthOverflow(),
        const AuthenticationFailed(),
        const AeadFailure(),
      ]) {
        expect(kind == kind, isTrue);
        expect(kind.hashCode, kind.hashCode);
        expect(kind == const UnsupportedCipherSuite(), isFalse);
      }
      const errorLeft = RecordProtectionError(AuthenticationFailed());
      const errorRight = RecordProtectionError(AuthenticationFailed());
      const errorOther = RecordProtectionError(AeadFailure());
      expect(errorLeft, errorRight);
      expect(errorLeft.hashCode, errorRight.hashCode);
      expect(errorLeft == errorOther, isFalse);
      expect(errorLeft == const AuthenticationFailed(), isFalse);
      expect(
        const UnsupportedCipherSuite().hashCode,
        const UnsupportedCipherSuite().hashCode,
      );
      expect(
        const ProtectionInvariantViolation().hashCode,
        const ProtectionInvariantViolation().hashCode,
      );
    });

    test('fragment length boundaries decide openability', () {
      final suite = _selected(CipherSuite.tlsAes128GcmSha256, 4);
      final write = _endpoint(suite, FixedHkdfHash.sha256, 0x42);
      final read = _endpoint(suite, FixedHkdfHash.sha256, 0x42);
      final (ciphertextPolicy, innerPolicy) = _policies();

      // Minimum record: empty content, empty padding.
      final scratch = Uint8List(64);
      final wire = Uint8List(96);
      final used = _seal(
        write,
        ciphertextPolicy,
        innerPolicy,
        TlsContentType.applicationData,
        [],
        0,
        scratch,
        wire,
      );
      // 5 header + 1 cleartext + 16 tag.
      expect(used, 22);
      final output = Uint8List(64);
      final opened = openTls13Aes128GcmRecord(
        read.state,
        ciphertextPolicy,
        innerPolicy,
        Uint8List.sublistView(wire, 0, used),
        output,
      );
      expect(opened.content, isEmpty);
      expect(opened.paddingLength, 0);
      opened.dispose();

      // A 16-byte fragment holds only a tag: too short.
      final short = Uint8List.fromList([
        23,
        3,
        3,
        0,
        16,
        ...List<int>.filled(16, 0),
      ]);
      try {
        openTls13Aes128GcmRecord(
          read.state,
          ciphertextPolicy,
          innerPolicy,
          short,
          output,
        );
        fail('expected an error');
      } on RecordProtectionError catch (error) {
        expect(error.kind, const CiphertextTooShort());
      }
      expect(read.state.recordsUsed, 1);
    });

    test('policy ceilings route to record vs inner failures', () {
      final suite = _selected(CipherSuite.tlsAes128GcmSha256, 4);
      final endpoint = _endpoint(suite, FixedHkdfHash.sha256, 0x42);
      final tightCiphertext = Tls13CiphertextPolicy(64);
      final (_, innerPolicy) = _policies();
      final scratch = Uint8List(256);
      final output = Uint8List(256);

      // Fragment 117 exceeds the tight 64-byte ceiling while
      // the inner policy admits it: a Record failure.
      try {
        _seal(
          endpoint,
          tightCiphertext,
          innerPolicy,
          TlsContentType.applicationData,
          List<int>.filled(100, 0xaa),
          0,
          scratch,
          output,
        );
        fail('expected an error');
      } on RecordProtectionError catch (error) {
        expect(
          error.kind,
          const RecordFailure(RecordErrorKind.fragmentTooLong),
        );
      }
      expect(endpoint.state.recordsUsed, 0);
      // The 101-byte cleartext prefix was still cleared.
      expect(scratch.sublist(0, 101), List<int>.filled(101, 0));

      // Content over the inner ceiling fails inside the inner
      // policy instead: an InnerPlaintext failure.
      try {
        _seal(
          endpoint,
          tightCiphertext,
          innerPolicy,
          TlsContentType.applicationData,
          List<int>.filled(1008, 0xaa),
          0,
          scratch,
          output,
        );
        fail('expected an error');
      } on RecordProtectionError catch (error) {
        expect(error.kind, isA<InnerPlaintextFailure>());
      }
      expect(endpoint.state.recordsUsed, 0);
    });

    test('exact-size outputs sit on the capacity boundary', () {
      final suite = _selected(CipherSuite.tlsAes128GcmSha256, 8);
      final write = _endpoint(suite, FixedHkdfHash.sha256, 0x42);
      final read = _endpoint(suite, FixedHkdfHash.sha256, 0x42);
      final (ciphertextPolicy, innerPolicy) = _policies();
      final scratch = Uint8List(64);

      // Seal needs exactly 5 + 4 + 16 = 25 bytes here.
      final exact = Uint8List(25);
      final used = _seal(
        write,
        ciphertextPolicy,
        innerPolicy,
        TlsContentType.applicationData,
        [1, 2, 3],
        0,
        scratch,
        exact,
      );
      expect(used, 25);
      try {
        _seal(
          write,
          ciphertextPolicy,
          innerPolicy,
          TlsContentType.applicationData,
          [1, 2, 3],
          0,
          scratch,
          Uint8List(24),
        );
        fail('expected an error');
      } on RecordProtectionError catch (error) {
        expect(error.kind, const ProtectionOutputTooSmall());
      }

      // Open needs exactly 4 cleartext bytes here.
      final opened = openTls13Aes128GcmRecord(
        read.state,
        ciphertextPolicy,
        innerPolicy,
        Uint8List.sublistView(exact, 0, used),
        Uint8List(4),
      );
      expect(opened.content, [1, 2, 3]);
      opened.dispose();
      try {
        openTls13Aes128GcmRecord(
          read.state,
          ciphertextPolicy,
          innerPolicy,
          Uint8List.sublistView(exact, 0, used),
          Uint8List(3),
        );
        fail('expected an error');
      } on RecordProtectionError catch (error) {
        expect(error.kind, const ProtectionOutputTooSmall());
      }
      // Neither capacity failure consumed a sequence.
      expect(write.state.recordsUsed, 1);
      expect(read.state.recordsUsed, 1);
    });

    test('seal encode failures precede scratch clearing', () {
      final suite = _selected(CipherSuite.tlsAes128GcmSha256, 2);
      final endpoint = _endpoint(suite, FixedHkdfHash.sha256, 0x42);
      final (ciphertextPolicy, innerPolicy) = _policies();
      final output = Uint8List.fromList(List<int>.filled(64, 0x44));

      // Disallowed content type: the inner policy rejects.
      final scratch = Uint8List.fromList(List<int>.filled(64, 0xa5));
      try {
        _seal(
          endpoint,
          ciphertextPolicy,
          innerPolicy,
          TlsContentType.alert,
          [1],
          0,
          scratch,
          output,
        );
        fail('expected an error');
      } on RecordProtectionError catch (error) {
        expect(
          error.kind,
          const InnerPlaintextFailure(
            InnerPlaintextErrorKind.disallowedContentType,
          ),
        );
      }
      expect(endpoint.state.recordsUsed, 0);
      expect(output, List<int>.filled(64, 0x44));

      // Negative padding is unrepresentable as the reference
      // `usize` and joins the inner arithmetic channel.
      try {
        _seal(
          endpoint,
          ciphertextPolicy,
          innerPolicy,
          TlsContentType.applicationData,
          [1],
          -1,
          scratch,
          output,
        );
        fail('expected an error');
      } on RecordProtectionError catch (error) {
        expect(error.kind, isA<InnerPlaintextFailure>());
      }
      expect(endpoint.state.recordsUsed, 0);
    });

    test('open path reaches state and route failures', () {
      // Open-side exhaustion.
      final suite = _selected(CipherSuite.tlsAes128GcmSha256, 1);
      final write = _endpoint(suite, FixedHkdfHash.sha256, 0x42);
      final read = _endpoint(suite, FixedHkdfHash.sha256, 0x42);
      final (ciphertextPolicy, innerPolicy) = _policies();
      final scratch = Uint8List(64);
      final wire = Uint8List(96);
      final used = _seal(
        write,
        ciphertextPolicy,
        innerPolicy,
        TlsContentType.applicationData,
        [7, 7, 7],
        0,
        scratch,
        wire,
      );
      final output = Uint8List(64);
      openTls13Aes128GcmRecord(
        read.state,
        ciphertextPolicy,
        innerPolicy,
        Uint8List.sublistView(wire, 0, used),
        output,
      ).dispose();
      final pristine = Uint8List.fromList(List<int>.filled(64, 0xa5));
      try {
        openTls13Aes128GcmRecord(
          read.state,
          ciphertextPolicy,
          innerPolicy,
          Uint8List.sublistView(wire, 0, used),
          pristine,
        );
        fail('expected an error');
      } on RecordProtectionError catch (error) {
        expect(
          error.kind,
          const StateFailure(RecordProtectionStateError.sequenceExhausted),
        );
      }
      expect(pristine, List<int>.filled(64, 0xa5));

      // Open-side route rejection leaves everything untouched.
      final chacha = _selected(
        CipherSuite.tlsChacha20Poly1305Sha256,
        1,
      );
      final foreign = _endpoint(chacha, FixedHkdfHash.sha256, 0x42);
      final untouched = Uint8List.fromList(List<int>.filled(64, 0xa5));
      try {
        openTls13Aes128GcmRecord(
          foreign.state,
          ciphertextPolicy,
          innerPolicy,
          Uint8List.sublistView(wire, 0, used),
          untouched,
        );
        fail('expected an error');
      } on RecordProtectionError catch (error) {
        expect(error.kind, const UnsupportedCipherSuite());
      }
      expect(untouched, List<int>.filled(64, 0xa5));
      expect(foreign.state.recordsUsed, 0);
    });

    test('outer framing failures stay pre-consumption', () {
      final suite = _selected(CipherSuite.tlsAes128GcmSha256, 2);
      final endpoint = _endpoint(suite, FixedHkdfHash.sha256, 0x42);
      final (ciphertextPolicy, innerPolicy) = _policies();
      final output = Uint8List.fromList(List<int>.filled(32, 0x77));

      // Truncated header.
      try {
        openTls13Aes128GcmRecord(
          endpoint.state,
          ciphertextPolicy,
          innerPolicy,
          Uint8List.fromList([23, 3, 3, 0]),
          output,
        );
        fail('expected an error');
      } on RecordProtectionError catch (error) {
        expect(
          error.kind,
          const RecordFailure(RecordErrorKind.truncatedHeader),
        );
      }
      // Trailing data after one exact record.
      final scratch = Uint8List(64);
      final wire = Uint8List.fromList(List<int>.filled(96, 0xbb));
      final used = _seal(
        endpoint,
        ciphertextPolicy,
        innerPolicy,
        TlsContentType.applicationData,
        [1],
        0,
        scratch,
        wire,
      );
      try {
        openTls13Aes128GcmRecord(
          endpoint.state,
          ciphertextPolicy,
          innerPolicy,
          Uint8List.sublistView(wire, 0, used + 1),
          output,
        );
        fail('expected an error');
      } on RecordProtectionError catch (error) {
        expect(
          error.kind,
          const RecordFailure(RecordErrorKind.trailingData),
        );
      }
      // Only the seal consumed a sequence.
      expect(endpoint.state.recordsUsed, 1);
      expect(output, List<int>.filled(32, 0x77));
    });

    test('first-byte tamper authenticates like tag tamper', () {
      final suite = _selected(CipherSuite.tlsAes128GcmSha256, 2);
      final write = _endpoint(suite, FixedHkdfHash.sha256, 0x42);
      final read = _endpoint(suite, FixedHkdfHash.sha256, 0x42);
      final (ciphertextPolicy, innerPolicy) = _policies();
      final scratch = Uint8List(64);
      final wire = Uint8List(96);
      final used = _seal(
        write,
        ciphertextPolicy,
        innerPolicy,
        TlsContentType.applicationData,
        [1, 2, 3, 4],
        0,
        scratch,
        wire,
      );
      wire[5] ^= 0x80;
      final output = Uint8List.fromList(List<int>.filled(64, 0xa5));
      try {
        openTls13Aes128GcmRecord(
          read.state,
          ciphertextPolicy,
          innerPolicy,
          Uint8List.sublistView(wire, 0, used),
          output,
        );
        fail('expected an error');
      } on RecordProtectionError catch (error) {
        expect(error.kind, const AuthenticationFailed());
      }
      expect(output, List<int>.filled(64, 0xa5));
      expect(read.state.recordsUsed, 1);
    });

    test('dispose clears the exact written prefix', () {
      final suite = _selected(CipherSuite.tlsAes128GcmSha256, 2);
      final write = _endpoint(suite, FixedHkdfHash.sha256, 0x42);
      final read = _endpoint(suite, FixedHkdfHash.sha256, 0x42);
      final (ciphertextPolicy, innerPolicy) = _policies();
      final scratch = Uint8List(64);
      final wire = Uint8List(96);
      final used = _seal(
        write,
        ciphertextPolicy,
        innerPolicy,
        TlsContentType.handshake,
        [5, 6],
        3,
        scratch,
        wire,
      );
      final output = Uint8List.fromList(List<int>.filled(64, 0x5a));
      final opened = openTls13Aes128GcmRecord(
        read.state,
        ciphertextPolicy,
        innerPolicy,
        Uint8List.sublistView(wire, 0, used),
        output,
      );
      // 2 content + 1 type + 3 padding.
      expect(opened.content, [5, 6]);
      opened.dispose();
      expect(opened.content, [0, 0]);
      expect(output.sublist(0, 6), List<int>.filled(6, 0));
      expect(
        output.sublist(6).every((byte) => byte == 0x5a),
        isTrue,
      );
      // Disposal is idempotent.
      opened.dispose();
      expect(output.sublist(0, 6), List<int>.filled(6, 0));
    });
  });
}
