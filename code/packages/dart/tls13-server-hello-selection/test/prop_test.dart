/// Property tests for
/// `coding_adventures_tls13_server_hello_selection` over the
/// in-lane `pbt` package: a binding-outcome model and
/// retention agreement. Fixed seeds.
library;

import 'dart:typed_data';

import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:coding_adventures_tls13_cipher_suite_offer/tls13_cipher_suite_offer.dart';
import 'package:coding_adventures_tls13_cipher_suite_policy/tls13_cipher_suite_policy.dart';
import 'package:coding_adventures_tls13_client_hello_message/tls13_client_hello_message.dart';
import 'package:coding_adventures_tls13_extension_block/tls13_extension_block.dart';
import 'package:coding_adventures_tls13_server_hello_message/tls13_server_hello_message.dart';
import 'package:coding_adventures_tls13_server_hello_selection/tls13_server_hello_selection.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

BigInt _b(int v) => BigInt.from(v);

CipherSuitePolicy _policy() => CipherSuitePolicy([
      CipherSuitePolicyEntry(
        CipherSuite.tlsAes128GcmSha256,
        BigInt.from(1000),
      ),
      CipherSuitePolicyEntry(
        CipherSuite.tlsAes256GcmSha384,
        BigInt.from(1000),
      ),
    ]);

Uint8List _clientBody(List<int> sessionId, List<int> suites) =>
    Uint8List.fromList([
      0x03,
      0x03,
      ...List<int>.filled(32, 0x11),
      sessionId.length,
      ...sessionId,
      ((suites.length * 2) >> 8) & 0xff,
      (suites.length * 2) & 0xff,
      for (final suite in suites) ...[(suite >> 8) & 0xff, suite & 0xff],
      1,
      0,
      0,
      8,
      0,
      43,
      0,
      4,
      0x03,
      0x04,
      0x03,
      0x03,
    ]);

Uint8List _serverBody(List<int> sessionId, int suite) => Uint8List.fromList([
      0x03,
      0x03,
      ...List<int>.filled(32, 0x22),
      sessionId.length,
      ...sessionId,
      (suite >> 8) & 0xff,
      suite & 0xff,
      0,
      0,
      6,
      0,
      43,
      0,
      2,
      0x03,
      0x04,
    ]);

void main() {
  group('properties', () {
    test('binding outcome model over small universes', () {
      // ((clientMask, offerMask, reverse), (serverIdx, sidMode)).
      // Suite universe: 0x1301, 0x1302, 0x1303 (the last is
      // policy-disallowed under the fixed policy).
      final gen = Gen.tuple2(
        Gen.tuple3(
          Gen.integer(_b(1), _b(7)),
          Gen.integer(_b(1), _b(7)),
          Gen.integer(_b(0), _b(1)),
        ),
        Gen.tuple2(
          Gen.integer(_b(0), _b(2)),
          Gen.integer(_b(0), _b(2)),
        ),
      );
      const universe = [0x1301, 0x1302, 0x1303];
      _check(
        'binding model',
        checkProperty<((BigInt, BigInt, BigInt), (BigInt, BigInt))>(
          _b(16201),
          PbtOptions(numTests: 400, seed: _b(16201)),
          (rng) => gen.sample(rng),
          (t) {
            List<int> mask(int bits) => [
                  for (var i = 0; i < 3; i++)
                    if ((bits >> i) & 1 == 1) universe[i],
                ];
            var clientSuites = mask(t.$1.$1.toInt());
            var offerSuites = mask(t.$1.$2.toInt());
            if (t.$1.$3.toInt() == 1) {
              offerSuites = offerSuites.reversed.toList();
            }
            final serverSuite = universe[t.$2.$1.toInt()];
            final sidMode = t.$2.$2.toInt();
            final clientSid = [1, 2, 3];
            final serverSid =
                sidMode == 0 ? [1, 2, 3] : (sidMode == 1 ? [1, 2] : [9]);

            // Model first: construction can fail before binding.
            String? construction;
            ClientCipherSuiteOffer? offer;
            try {
              offer = ClientCipherSuiteOffer(offerSuites, _policy());
            } on CipherSuiteOfferError catch (e) {
              construction = e.runtimeType.toString();
            }
            if (construction != null || offer == null) {
              // Only the no-authorized-suite channel is
              // reachable (masks are non-empty, distinct, and
              // in range by construction).
              return construction == 'NoPolicyAuthorizedCipherSuite' &&
                  offer == null;
            }
            String expected;
            if (offerSuites.join(',') != clientSuites.join(',')) {
              expected = 'ClientOfferMismatch';
            } else if (serverSid.join(',') != clientSid.join(',')) {
              expected = 'LegacySessionIdEchoMismatch';
            } else if (!offerSuites.contains(serverSuite)) {
              expected = 'CipherSuiteSelection(UnofferedServerSelection)';
            } else if (serverSuite == 0x1303) {
              expected =
                  'CipherSuiteSelection(PolicyRejectedServerSelection(DisallowedCipherSuite))';
            } else {
              expected = 'ok';
            }

            final client = decodeClientHello(
              _clientBody(clientSid, clientSuites),
              ClientHelloLimits(8, ExtensionBlockLimits(64, 8)),
            );
            final server = decodeTls13ServerHello(
              _serverBody(serverSid, serverSuite),
              Tls13ServerHelloLimits(256, 64, 8),
            );
            String outcome;
            try {
              bindServerHelloSelection(client, offer, server);
              outcome = 'ok';
            } on ServerHelloSelectionError catch (error) {
              outcome = error.debugName;
            }
            return outcome == expected;
          },
        ),
      );
    });

    test('retention agreement on valid binds', () {
      // ((mask, sidLen), (serverIdx, recordLimit)).
      final gen = Gen.tuple2(
        Gen.tuple2(
          Gen.integer(_b(1), _b(3)),
          Gen.integer(_b(0), _b(8)),
        ),
        Gen.tuple2(
          Gen.integer(_b(0), _b(1)),
          Gen.integer(_b(1), _b(5000)),
        ),
      );
      const universe = [0x1301, 0x1302];
      _check(
        'retention',
        checkProperty<((BigInt, BigInt), (BigInt, BigInt))>(
          _b(16202),
          PbtOptions(numTests: 200, seed: _b(16202)),
          (rng) => gen.sample(rng),
          (t) {
            final bits = t.$1.$1.toInt();
            final suites = [
              for (var i = 0; i < 2; i++)
                if ((bits >> i) & 1 == 1) universe[i],
            ];
            final sidLength = t.$1.$2.toInt();
            final sid = [for (var i = 0; i < sidLength; i++) (i * 7) % 256];
            final serverSuite = suites[t.$2.$1.toInt() % suites.length];
            final recordLimit = BigInt.from(t.$2.$2.toInt());
            final policy = CipherSuitePolicy([
              for (final suite in [
                CipherSuite.tlsAes128GcmSha256,
                CipherSuite.tlsAes256GcmSha384,
              ])
                CipherSuitePolicyEntry(suite, recordLimit),
            ]);

            final client = decodeClientHello(
              _clientBody(sid, suites),
              ClientHelloLimits(8, ExtensionBlockLimits(64, 8)),
            );
            final server = decodeTls13ServerHello(
              _serverBody(sid, serverSuite),
              Tls13ServerHelloLimits(256, 64, 8),
            );
            final offer = ClientCipherSuiteOffer(suites, policy);
            final bound = bindServerHelloSelection(client, offer, server);
            if (!identical(bound.clientHello, client)) return false;
            if (!identical(bound.clientOffer, offer)) return false;
            if (!identical(bound.serverHello, server)) return false;
            if (bound.kind != server.kind) return false;
            if (bound.cipherSuite.recordLimit != recordLimit) return false;
            final expectedParams = (serverSuite == 0x1301
                    ? CipherSuite.tlsAes128GcmSha256
                    : CipherSuite.tlsAes256GcmSha384)
                .parameters;
            if (bound.cipherSuite.parameters != expectedParams) return false;
            return true;
          },
        ),
      );
    });
  });
}
