/// Documentation tests for
/// `coding_adventures_tls13_chacha20_poly1305_record`: the README
/// snippet, exactly as written.
library;

import 'dart:typed_data';

import 'package:coding_adventures_hkdf/hkdf.dart';
import 'package:coding_adventures_tls13_chacha20_poly1305_record/tls13_chacha20_poly1305_record.dart';
import 'package:coding_adventures_tls13_cipher_suite_policy/tls13_cipher_suite_policy.dart';
import 'package:coding_adventures_tls13_inner_plaintext/tls13_inner_plaintext.dart';
import 'package:coding_adventures_tls13_record/tls13_record.dart';
import 'package:coding_adventures_tls13_record_protection_state/tls13_record_protection_state.dart';
import 'package:coding_adventures_tls13_traffic_key_material/tls13_traffic_key_material.dart';
import 'package:test/test.dart';

RecordProtectionState _state(int fill) {
  final entry = CipherSuitePolicyEntry(
    CipherSuite.tlsChacha20Poly1305Sha256,
    BigInt.from(8),
  );
  final selected = CipherSuitePolicy([entry]).select(0x1303);
  final prk = HkdfPrk.importExact(
    FixedHkdfHash.sha256,
    Uint8List.fromList(List<int>.filled(32, fill)),
  );
  final storage = TrafficKeyMaterialStorage(selected);
  return RecordProtectionState(
    deriveTrafficKeyMaterial(prk, storage),
  );
}

void main() {
  group('docs', () {
    test('readme snippet', () {
      final writeState = _state(0x42);
      final readState = _state(0x42);
      final ciphertextPolicy = Tls13CiphertextPolicy(1024);
      final innerPolicy = Tls13InnerPlaintextPolicy(
        [TlsContentType.handshake, TlsContentType.applicationData],
        1008,
      );
      final plaintext = Tls13Plaintext(
        TlsContentType.applicationData,
        Uint8List.fromList([1, 2, 3]),
        0,
      );
      final scratch = Uint8List(64);
      final wire = Uint8List(96);
      final output = Uint8List(64);

      final used = sealTls13Chacha20Record(
        writeState,
        ciphertextPolicy,
        innerPolicy,
        plaintext,
        scratch,
        wire,
      );
      final record = Uint8List.sublistView(wire, 0, used);
      final opened = openTls13Chacha20Record(
        readState,
        ciphertextPolicy,
        innerPolicy,
        record,
        output,
      );
      expect(opened.content, [1, 2, 3]);
      opened.dispose();
    });
  });
}
