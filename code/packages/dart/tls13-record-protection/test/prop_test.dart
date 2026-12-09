/// Property tests for `coding_adventures_tls13_record_protection`
/// over the in-lane `pbt` package: routed round-trip
/// determinism on both admitted suites, tamper wrapping per
/// route, and unconditional 384 rejection. Fixed seeds.
library;

import 'dart:typed_data';

import 'package:coding_adventures_hkdf/hkdf.dart';
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:coding_adventures_tls13_cipher_suite_policy/tls13_cipher_suite_policy.dart';
import 'package:coding_adventures_tls13_inner_plaintext/tls13_inner_plaintext.dart';
import 'package:coding_adventures_tls13_record/tls13_record.dart';
import 'package:coding_adventures_tls13_record_protection/tls13_record_protection.dart';
import 'package:coding_adventures_tls13_record_protection_state/tls13_record_protection_state.dart';
import 'package:coding_adventures_tls13_traffic_key_material/tls13_traffic_key_material.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

BigInt _b(int v) => BigInt.from(v);

const _suites = [
  CipherSuite.tlsAes128GcmSha256,
  CipherSuite.tlsChacha20Poly1305Sha256,
];

class _Endpoint {
  _Endpoint(this.storage, this.material, this.state);

  final TrafficKeyMaterialStorage storage;
  final TrafficKeyMaterial material;
  final RecordProtectionState state;
}

_Endpoint _endpoint(CipherSuite suite, Uint8List secret) {
  final entry = CipherSuitePolicyEntry(suite, BigInt.from(8));
  final selected = CipherSuitePolicy([entry]).select(suite.wireId);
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
    test('routed twins agree and round-trip', () {
      // ((suiteIdx, typeIdx, contentLen, padLen), seed).
      final gen = Gen.tuple2(
        Gen.tuple2(
          Gen.tuple2(
            Gen.integer(_b(0), _b(1)),
            Gen.integer(_b(0), _b(1)),
          ),
          Gen.tuple2(
            Gen.integer(_b(0), _b(64)),
            Gen.integer(_b(0), _b(32)),
          ),
        ),
        Gen.integer(_b(0), _b(999)),
      );
      _check(
        'route determinism',
        checkProperty<(((BigInt, BigInt), (BigInt, BigInt)), BigInt)>(
          _b(17901),
          PbtOptions(numTests: 200, seed: _b(17901)),
          (rng) => gen.sample(rng),
          (t) {
            final suite = _suites[t.$1.$1.$1.toInt() % _suites.length];
            final type = t.$1.$1.$2.toInt() == 0
                ? TlsContentType.handshake
                : TlsContentType.applicationData;
            var contentLength = t.$1.$2.$1.toInt();
            if (type == TlsContentType.handshake && contentLength == 0) {
              contentLength = 1;
            }
            final padLength = t.$1.$2.$2.toInt();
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
              return sealTls13Record(
                endpoint.state,
                ciphertextPolicy,
                innerPolicy,
                Tls13Plaintext(type, content, padLength),
                scratch,
                wire,
              );
            }

            final first = _endpoint(suite, secret);
            final second = _endpoint(suite, Uint8List.fromList(secret));
            final wireA = Uint8List(256);
            final wireB = Uint8List(256);
            final usedA = sealInto(first, wireA);
            final usedB = sealInto(second, wireB);
            if (usedA != usedB) return false;
            if (wireA.join(',') != wireB.join(',')) return false;

            final read = _endpoint(suite, Uint8List.fromList(secret));
            final output = Uint8List(256);
            final opened = openTls13Record(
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

    test('tamper wraps per route and 384 always rejects', () {
      // ((suiteIdx, contentLen), seed).
      final gen = Gen.tuple2(
        Gen.tuple2(
          Gen.integer(_b(0), _b(1)),
          Gen.integer(_b(1), _b(48)),
        ),
        Gen.integer(_b(0), _b(999)),
      );
      _check(
        'route error wrapping',
        checkProperty<((BigInt, BigInt), BigInt)>(
          _b(17902),
          PbtOptions(numTests: 200, seed: _b(17902)),
          (rng) => gen.sample(rng),
          (t) {
            final suite = _suites[t.$1.$1.toInt() % _suites.length];
            final contentLength = t.$1.$2.toInt();
            final state = [t.$2.toInt() + 1];
            final secret = Uint8List.fromList([
              for (var i = 0; i < 32; i++) _next(state) % 256,
            ]);
            final content = Uint8List.fromList([
              for (var i = 0; i < contentLength; i++) _next(state) % 256,
            ]);
            final (ciphertextPolicy, innerPolicy) = _policies();
            final write = _endpoint(suite, secret);
            final scratch = Uint8List(256);
            final wire = Uint8List(256);
            final used = sealTls13Record(
              write.state,
              ciphertextPolicy,
              innerPolicy,
              Tls13Plaintext(
                TlsContentType.applicationData,
                content,
                0,
              ),
              scratch,
              wire,
            );
            wire[used - 1] ^= 0x01;

            final read = _endpoint(suite, Uint8List.fromList(secret));
            final output = Uint8List(256);
            try {
              openTls13Record(
                read.state,
                ciphertextPolicy,
                innerPolicy,
                Uint8List.sublistView(wire, 0, used),
                output,
              );
              return false;
            } on RecordProtectionError catch (error) {
              // The wrapper names the route; the payload is
              // the route's authentication failure.
              final name = error.kind.debugName;
              final wantPrefix = suite == CipherSuite.tlsAes128GcmSha256
                  ? 'Aes128Gcm('
                  : 'Chacha20Poly1305(';
              if (!name.startsWith(wantPrefix)) return false;
              if (!name.endsWith('(AuthenticationFailed)')) return false;
            }
            if (read.state.recordsUsed != 1) return false;

            // 384 rejects on both entry points without touching
            // scratch, output, or sequence state.
            final entry384 = CipherSuitePolicyEntry(
              CipherSuite.tlsAes256GcmSha384,
              BigInt.from(4),
            );
            final selected384 = CipherSuitePolicy([entry384]).select(0x1302);
            final prk384 = HkdfPrk.importExact(
              FixedHkdfHash.sha384,
              Uint8List.fromList(
                [for (var i = 0; i < 48; i++) _next(state) % 256],
              ),
            );
            final storage384 = TrafficKeyMaterialStorage(selected384);
            final state384 = RecordProtectionState(
              deriveTrafficKeyMaterial(prk384, storage384),
            );
            final scratch384 = Uint8List.fromList(List<int>.filled(32, 0xa5));
            final output384 = Uint8List.fromList(List<int>.filled(64, 0x44));
            try {
              sealTls13Record(
                state384,
                ciphertextPolicy,
                innerPolicy,
                Tls13Plaintext(
                  TlsContentType.applicationData,
                  content,
                  0,
                ),
                scratch384,
                output384,
              );
              return false;
            } on RecordProtectionError catch (error) {
              if (error.kind != const UnsupportedCipherSuite()) {
                return false;
              }
            }
            try {
              openTls13Record(
                state384,
                ciphertextPolicy,
                innerPolicy,
                Uint8List.sublistView(wire, 0, used),
                output384,
              );
              return false;
            } on RecordProtectionError catch (error) {
              if (error.kind != const UnsupportedCipherSuite()) {
                return false;
              }
            }
            if (state384.recordsUsed != 0) return false;
            if (!scratch384.every((byte) => byte == 0xa5)) return false;
            return output384.every((byte) => byte == 0x44);
          },
        ),
      );
    });
  });
}
