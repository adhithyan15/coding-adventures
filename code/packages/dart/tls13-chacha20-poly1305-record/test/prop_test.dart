/// Property tests for `coding_adventures_tls13_chacha20_poly1305_record`
/// over the in-lane `pbt` package: twin seal determinism with
/// round-trip integrity, and single-bit fragment tamper always
/// failing authentication. Fixed seeds.
library;

import 'dart:typed_data';

import 'package:coding_adventures_hkdf/hkdf.dart';
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:coding_adventures_tls13_chacha20_poly1305_record/tls13_chacha20_poly1305_record.dart';
import 'package:coding_adventures_tls13_cipher_suite_policy/tls13_cipher_suite_policy.dart';
import 'package:coding_adventures_tls13_inner_plaintext/tls13_inner_plaintext.dart';
import 'package:coding_adventures_tls13_record/tls13_record.dart';
import 'package:coding_adventures_tls13_record_protection_state/tls13_record_protection_state.dart';
import 'package:coding_adventures_tls13_traffic_key_material/tls13_traffic_key_material.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

BigInt _b(int v) => BigInt.from(v);

class _Endpoint {
  _Endpoint(this.storage, this.material, this.state);

  final TrafficKeyMaterialStorage storage;
  final TrafficKeyMaterial material;
  final RecordProtectionState state;
}

_Endpoint _endpoint(Uint8List secret) {
  final entry = CipherSuitePolicyEntry(
    CipherSuite.tlsChacha20Poly1305Sha256,
    BigInt.from(16),
  );
  final selected = CipherSuitePolicy([entry]).select(0x1303);
  final prk = HkdfPrk.importExact(FixedHkdfHash.sha256, secret);
  final storage = TrafficKeyMaterialStorage(selected);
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

int _next(List<int> state) {
  state[0] = (state[0] * 1103515245 + 12345) & 0x7fffffff;
  return state[0];
}

void main() {
  group('properties', () {
    test('twin seals agree and round-trip', () {
      // ((typeIdx, contentLen, padLen), seed).
      final gen = Gen.tuple2(
        Gen.tuple2(
          Gen.tuple2(
            Gen.integer(_b(0), _b(1)),
            Gen.integer(_b(0), _b(64)),
          ),
          Gen.integer(_b(0), _b(32)),
        ),
        Gen.integer(_b(0), _b(999)),
      );
      _check(
        'seal determinism',
        checkProperty<(((BigInt, BigInt), BigInt), BigInt)>(
          _b(17801),
          PbtOptions(numTests: 200, seed: _b(17801)),
          (rng) => gen.sample(rng),
          (t) {
            final type = t.$1.$1.$1.toInt() == 0
                ? TlsContentType.handshake
                : TlsContentType.applicationData;
            var contentLength = t.$1.$1.$2.toInt();
            if (type == TlsContentType.handshake && contentLength == 0) {
              // Control types require non-empty content.
              contentLength = 1;
            }
            final padLength = t.$1.$2.toInt();
            final state = [t.$2.toInt() + 1];
            final secret = Uint8List.fromList([
              for (var i = 0; i < 32; i++) _next(state) % 256,
            ]);
            final content = Uint8List.fromList([
              for (var i = 0; i < contentLength; i++) _next(state) % 256,
            ]);
            final (ciphertextPolicy, innerPolicy) = _policies();

            int sealInto(_Endpoint endpoint, Uint8List wire) {
              final scratch = Uint8List(256);
              return sealTls13Chacha20Record(
                endpoint.state,
                ciphertextPolicy,
                innerPolicy,
                Tls13Plaintext(type, content, padLength),
                scratch,
                wire,
              );
            }

            final first = _endpoint(secret);
            final second = _endpoint(Uint8List.fromList(secret));
            final wireA = Uint8List(256);
            final wireB = Uint8List(256);
            final usedA = sealInto(first, wireA);
            final usedB = sealInto(second, wireB);
            if (usedA != usedB) return false;
            if (wireA.join(',') != wireB.join(',')) return false;

            // Both twins open on a third state with the same key.
            final read = _endpoint(Uint8List.fromList(secret));
            final output = Uint8List(256);
            final opened = openTls13Chacha20Record(
              read.state,
              ciphertextPolicy,
              innerPolicy,
              Uint8List.sublistView(wireA, 0, usedA),
              output,
            );
            if (opened.contentType != type) return false;
            if (opened.content.join(',') != content.join(',')) return false;
            if (opened.paddingLength != padLength) return false;
            opened.dispose();
            return true;
          },
        ),
      );
    });

    test('single-bit fragment tamper always fails authentication', () {
      // ((contentLen, padLen, bit), seed).
      final gen = Gen.tuple2(
        Gen.tuple2(
          Gen.tuple2(
            Gen.integer(_b(0), _b(48)),
            Gen.integer(_b(0), _b(16)),
          ),
          Gen.integer(_b(0), _b(1)),
        ),
        Gen.integer(_b(0), _b(999)),
      );
      _check(
        'tamper fails closed',
        checkProperty<(((BigInt, BigInt), BigInt), BigInt)>(
          _b(17802),
          PbtOptions(numTests: 200, seed: _b(17802)),
          (rng) => gen.sample(rng),
          (t) {
            final contentLength = t.$1.$1.$1.toInt();
            final padLength = t.$1.$1.$2.toInt();
            final flipFirst = t.$1.$2.toInt() == 0;
            final state = [t.$2.toInt() + 1];
            final secret = Uint8List.fromList([
              for (var i = 0; i < 32; i++) _next(state) % 256,
            ]);
            final content = Uint8List.fromList([
              for (var i = 0; i < contentLength; i++) _next(state) % 256,
            ]);
            final (ciphertextPolicy, innerPolicy) = _policies();
            final write = _endpoint(secret);
            final scratch = Uint8List(256);
            final wire = Uint8List(256);
            final used = sealTls13Chacha20Record(
              write.state,
              ciphertextPolicy,
              innerPolicy,
              Tls13Plaintext(
                TlsContentType.applicationData,
                content,
                padLength,
              ),
              scratch,
              wire,
            );
            // Flip one fragment bit: first ciphertext byte or
            // last tag byte. GHASH linearity makes the tag
            // mismatch deterministic.
            final position = flipFirst ? 5 : used - 1;
            wire[position] ^= 0x01;

            final read = _endpoint(Uint8List.fromList(secret));
            final output = Uint8List.fromList(
              List<int>.filled(256, 0xa5),
            );
            try {
              openTls13Chacha20Record(
                read.state,
                ciphertextPolicy,
                innerPolicy,
                Uint8List.sublistView(wire, 0, used),
                output,
              );
              return false;
            } on RecordProtectionError catch (error) {
              if (error.kind != const AuthenticationFailed()) return false;
            }
            if (read.state.recordsUsed != 1) return false;
            return output.every((byte) => byte == 0xa5);
          },
        ),
      );
    });
  });
}
