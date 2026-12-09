/// Property tests for
/// `coding_adventures_tls13_server_hello_retry_selection`
/// over the in-lane `pbt` package: a continuity model and
/// retention agreement. Fixed seeds.
library;

import 'dart:typed_data';

import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:coding_adventures_tls13_cipher_suite_offer/tls13_cipher_suite_offer.dart';
import 'package:coding_adventures_tls13_cipher_suite_policy/tls13_cipher_suite_policy.dart';
import 'package:coding_adventures_tls13_client_hello_message/tls13_client_hello_message.dart';
import 'package:coding_adventures_tls13_extension_block/tls13_extension_block.dart';
import 'package:coding_adventures_tls13_extension_context_policy/tls13_extension_context_policy.dart';
import 'package:coding_adventures_tls13_server_hello_message/tls13_server_hello_message.dart';
import 'package:coding_adventures_tls13_server_hello_retry_selection/tls13_server_hello_retry_selection.dart';
import 'package:coding_adventures_tls13_server_hello_selection/tls13_server_hello_selection.dart';
import 'package:coding_adventures_tls13_server_hello_version_selection/tls13_server_hello_version_selection.dart';
import 'package:coding_adventures_tls13_supported_versions/tls13_supported_versions.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

BigInt _b(int v) => BigInt.from(v);

Uint8List _clientBody(
  List<int> random,
  List<int> sessionId,
  List<int> suites,
  List<int> versions,
) {
  final body = <int>[
    0x03,
    0x03,
    ...random,
    sessionId.length,
    ...sessionId,
    ((suites.length * 2) >> 8) & 0xff,
    (suites.length * 2) & 0xff,
    for (final suite in suites) ...[(suite >> 8) & 0xff, suite & 0xff],
    1,
    0,
    0,
    5 + versions.length * 2,
    0,
    43,
    0,
    1 + versions.length * 2,
    versions.length * 2,
    for (final version in versions) ...[(version >> 8) & 0xff, version & 0xff],
  ];
  return Uint8List.fromList(body);
}

Uint8List _serverBody(
  List<int> random,
  List<int> sessionId,
  int selectedSuite,
) =>
    Uint8List.fromList([
      0x03,
      0x03,
      ...random,
      sessionId.length,
      ...sessionId,
      (selectedSuite >> 8) & 0xff,
      selectedSuite & 0xff,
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

BoundServerHelloVersionSelection _proof(
  Uint8List clientBytes,
  List<int> suites,
  Uint8List serverBytes,
  List<int> versions,
  ExtensionContextPolicy policy,
) {
  final client = decodeClientHello(
    clientBytes,
    ClientHelloLimits(8, ExtensionBlockLimits(128, 8)),
  );
  final server = decodeTls13ServerHello(
    serverBytes,
    Tls13ServerHelloLimits(256, 128, 8),
  );
  final cipherPolicy = CipherSuitePolicy([
    for (final suite in CipherSuite.values)
      CipherSuitePolicyEntry(suite, BigInt.from(1000)),
  ]);
  final selection = bindServerHelloSelection(
    client,
    ClientCipherSuiteOffer(suites, cipherPolicy),
    server,
  );
  return bindServerHelloVersionSelection(
    selection,
    ClientVersionOffer(versions),
    policy,
  );
}

void main() {
  group('properties', () {
    test('continuity model over single field changes', () {
      // ((field, altBit), (retryKind, finalKind)).
      final gen = Gen.tuple2(
        Gen.tuple2(
          Gen.integer(_b(0), _b(7)),
          Gen.integer(_b(0), _b(1)),
        ),
        Gen.tuple2(
          Gen.integer(_b(0), _b(1)),
          Gen.integer(_b(0), _b(1)),
        ),
      );
      _check(
        'continuity model',
        checkProperty<((BigInt, BigInt), (BigInt, BigInt))>(
          _b(16801),
          PbtOptions(numTests: 400, seed: _b(16801)),
          (rng) => gen.sample(rng),
          (t) {
            final field = t.$1.$1.toInt();
            final alt = t.$1.$2.toInt() == 1;
            final retryOrdinary = t.$2.$1.toInt() == 1;
            final finalRetry = t.$2.$2.toInt() == 1;

            final session = [1, 2, 3];
            final suites = [0x1301, 0x1302];
            final versions = [0x0304, 0x0303];
            final retryRandom = retryOrdinary
                ? List<int>.filled(32, 0x22)
                : List<int>.of(tls13HelloRetryRequestRandom);
            final finalRandom = finalRetry
                ? List<int>.of(tls13HelloRetryRequestRandom)
                : List<int>.filled(32, 0x22);
            var finalSuites = suites;
            var finalVersions = versions;
            var finalRandomBytes = List<int>.filled(32, 0x11);
            var finalSession = session;
            var finalSelected = 0x1301;
            var reorderPolicy = false;
            if (alt) {
              switch (field) {
                case 0:
                  finalRandomBytes = List<int>.filled(32, 0x99);
                case 1:
                  finalSession = [9, 9];
                case 2:
                  finalSuites = [0x1301, 0x1303];
                case 3:
                  finalVersions = [0x0304, 0x0302];
                case 4:
                  reorderPolicy = true;
                case 5:
                  finalSelected = 0x1302;
                case _:
                  break;
              }
            }
            // Field 6+7: no change (ok path when kinds agree).

            String expected;
            if (retryOrdinary) {
              expected = 'ExpectedHelloRetryRequest';
            } else if (finalRetry) {
              expected = 'ExpectedServerHello';
            } else if (!alt || field > 5) {
              expected = 'ok';
            } else {
              expected = [
                'ClientRandomChanged',
                'LegacySessionIdChanged',
                'CipherSuiteOfferChanged',
                'VersionOfferChanged',
                'ExtensionPolicyChanged',
                'CipherSuiteSelectionChanged',
              ][field];
            }

            final retryProof = _proof(
              _clientBody(
                List<int>.filled(32, 0x11),
                session,
                suites,
                versions,
              ),
              suites,
              _serverBody(retryRandom, session, 0x1301),
              versions,
              ExtensionContextPolicy(standardTls13ExtensionRules),
            );
            // A changed session needs an echoing server proof.
            final finalServer = _serverBody(
              finalRandom,
              field == 1 && alt ? finalSession : session,
              finalSelected,
            );
            final rules = reorderPolicy
                ? (() {
                    final copy = List<ExtensionContextRule>.of(
                      standardTls13ExtensionRules,
                    );
                    final first = copy[0];
                    copy[0] = copy[1];
                    copy[1] = first;
                    return ExtensionContextPolicy(copy);
                  })()
                : ExtensionContextPolicy(standardTls13ExtensionRules);
            // Suites must match the client body.
            final finalProof = _proof(
              _clientBody(
                finalRandomBytes,
                field == 1 && alt ? finalSession : session,
                // Field 1 changes the session everywhere;
                // field 2 changes the offered suites.
                field == 2 && alt ? finalSuites : suites,
                field == 3 && alt ? finalVersions : versions,
              ),
              field == 2 && alt ? finalSuites : suites,
              finalServer,
              field == 3 && alt ? finalVersions : versions,
              rules,
            );

            String outcome;
            try {
              bindServerHelloRetrySelection(retryProof, finalProof);
              outcome = 'ok';
            } on ServerHelloRetrySelectionError catch (error) {
              outcome = error.debugName;
            }
            return outcome == expected;
          },
        ),
      );
    });

    test('retention agreement on valid binds', () {
      // (mask, seed).
      final gen = Gen.tuple2(
        Gen.integer(_b(1), _b(3)),
        Gen.integer(_b(0), _b(999)),
      );
      _check(
        'retention',
        checkProperty<(BigInt, BigInt)>(
          _b(16802),
          PbtOptions(numTests: 200, seed: _b(16802)),
          (rng) => gen.sample(rng),
          (t) {
            final bits = t.$1.toInt();
            final suites = [
              if (bits & 1 == 1) 0x1301,
              if (bits & 2 == 2) 0x1302,
            ];
            final versions = [0x0304];
            var state = t.$2.toInt() + 1;
            int next() {
              state = (state * 1103515245 + 12345) & 0x7fffffff;
              return state;
            }

            final session = [for (var i = 0; i < 4; i++) next() % 256];
            final random = [for (var i = 0; i < 32; i++) next() % 256];
            final client = _clientBody(random, session, suites, versions);
            final retryProof = _proof(
              client,
              suites,
              _serverBody(
                List<int>.of(tls13HelloRetryRequestRandom),
                session,
                suites[0],
              ),
              versions,
              ExtensionContextPolicy(standardTls13ExtensionRules),
            );
            final finalProof = _proof(
              client,
              suites,
              _serverBody(
                List<int>.filled(32, 0x22),
                session,
                suites[0],
              ),
              versions,
              ExtensionContextPolicy(standardTls13ExtensionRules),
            );
            final bound = bindServerHelloRetrySelection(
              retryProof,
              finalProof,
            );
            if (!identical(bound.retry, retryProof)) return false;
            if (!identical(bound.serverHello, finalProof)) return false;
            return true;
          },
        ),
      );
    });
  });
}
