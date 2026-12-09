/// Property tests for
/// `coding_adventures_tls13_server_hello_version_selection`
/// over the in-lane `pbt` package: an outcome model and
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

final List<int> _sessionId = 'version-session'.codeUnits;

CipherSuitePolicy _cipherPolicy() => CipherSuitePolicy([
      CipherSuitePolicyEntry(
        CipherSuite.tlsAes128GcmSha256,
        BigInt.from(1000),
      ),
    ]);

void _appendExtensions(
  List<int> body,
  List<(int, List<int>)> extensions,
) {
  var payloadLength = 0;
  for (final (_, data) in extensions) {
    payloadLength += 4 + data.length;
  }
  body.addAll([(payloadLength >> 8) & 0xff, payloadLength & 0xff]);
  for (final (type, data) in extensions) {
    body.addAll([(type >> 8) & 0xff, type & 0xff]);
    body.addAll([(data.length >> 8) & 0xff, data.length & 0xff]);
    body.addAll(data);
  }
}

Uint8List _clientBody(List<(int, List<int>)> extensions) {
  final body = <int>[
    0x03,
    0x03,
    ...List<int>.filled(32, 0x11),
    _sessionId.length,
    ..._sessionId,
    0,
    2,
    0x13,
    0x01,
    1,
    0,
  ];
  _appendExtensions(body, extensions);
  return Uint8List.fromList(body);
}

Uint8List _serverBody(List<(int, List<int>)> extensions) {
  final body = <int>[
    0x03,
    0x03,
    ...List<int>.filled(32, 0x22),
    _sessionId.length,
    ..._sessionId,
    0x13,
    0x01,
    0,
  ];
  _appendExtensions(body, extensions);
  return Uint8List.fromList(body);
}

BoundServerHelloSelection _priorSelection(
  Uint8List clientBytes,
  Uint8List serverBytes,
) {
  final client = decodeClientHello(
    clientBytes,
    ClientHelloLimits(8, ExtensionBlockLimits(128, 8)),
  );
  final server = decodeTls13ServerHello(
    serverBytes,
    Tls13ServerHelloLimits(256, 128, 8),
  );
  final offer = ClientCipherSuiteOffer([0x1301], _cipherPolicy());
  return bindServerHelloSelection(client, offer, server);
}

void main() {
  group('properties', () {
    test('outcome model over extension presence and data', () {
      // ((client43, server43, server51), (offerAlt, serverData)).
      // Extension universes stay inside {43, 51} so the
      // standard policy model is exact.
      final gen = Gen.tuple2(
        Gen.tuple3(
          Gen.integer(_b(0), _b(1)),
          Gen.integer(_b(0), _b(1)),
          Gen.integer(_b(0), _b(1)),
        ),
        Gen.tuple2(
          Gen.integer(_b(0), _b(2)),
          Gen.integer(_b(0), _b(3)),
        ),
      );
      const clientData = [4, 0x03, 0x04, 0x03, 0x03];
      const offers = [
        [0x0304, 0x0303],
        [0x0304],
        [0x0303, 0x0304],
      ];
      const serverDatas = [
        [0x03, 0x04],
        [0x03, 0x03],
        [0x03],
        [0x03, 0x05],
      ];
      _check(
        'outcome model',
        checkProperty<((BigInt, BigInt, BigInt), (BigInt, BigInt))>(
          _b(16401),
          PbtOptions(numTests: 400, seed: _b(16401)),
          (rng) => gen.sample(rng),
          (t) {
            final client43 = t.$1.$1.toInt() == 1;
            final server43 = t.$1.$2.toInt() == 1;
            final server51 = t.$1.$3.toInt() == 1;
            final offerVersions = offers[t.$2.$1.toInt() % offers.length];
            final serverData =
                serverDatas[t.$2.$2.toInt() % serverDatas.length];

            final clientExts = <(int, List<int>)>[
              if (client43) (43, clientData),
              // Padding keeps short blocks above the
              // seven-byte client minimum.
              if (!client43) (51, [0, 0, 0, 0]),
            ];
            final serverExts = <(int, List<int>)>[
              if (server43) (43, serverData),
              if (server51) (51, [0, 0]),
            ];

            // Independent model in reference order.
            String expected;
            // The server block must clear its own six-byte
            // minimum before any binding runs.
            final serverPayload = (server43 ? 4 + serverData.length : 0) +
                (server51 ? 6 : 0);
            if (serverPayload < 6) {
              expected = 'server:ExtensionsTooShort';
            } else {
              expected = '';
            }
            // Standard-table placement over {43, 51} plus
            // ServerHello offer binding (no psk/cookie here).
            final clientOffered = {
              if (client43) 43,
              if (!client43) 51,
            };
            var policyError = '';
            // Server entries iterate in order (43 before 51).
            if (server43 && !clientOffered.contains(43)) {
              policyError = 'ExtensionPolicy(UnsolicitedExtension)';
            } else if (server51 && !clientOffered.contains(51)) {
              policyError = 'ExtensionPolicy(UnsolicitedExtension)';
            }
            if (expected.isEmpty) {
              if (policyError.isNotEmpty) {
                expected = policyError;
              } else if (!client43) {
                expected = 'MissingClientSupportedVersions';
              } else if (!server43) {
                expected = 'MissingServerSupportedVersions';
              } else if (!_matches(offerVersions, clientData)) {
                expected = 'ClientVersionOfferMismatch';
              } else {
                expected = _select(offerVersions, serverData);
              }
            }

            String outcome;
            try {
              final selection = _priorSelection(
                _clientBody(clientExts),
                _serverBody(serverExts),
              );
              try {
                bindServerHelloVersionSelection(
                  selection,
                  ClientVersionOffer(offerVersions),
                  ExtensionContextPolicy(standardTls13ExtensionRules),
                );
                outcome = 'ok';
              } on ServerHelloVersionSelectionError catch (error) {
                outcome = error.debugName;
              }
            } on Tls13ServerHelloError catch (error) {
              outcome = 'server:${error.kind.debugName}';
            }
            return outcome == expected;
          },
        ),
      );
    });

    test('retention agreement on valid binds', () {
      // (offerAlt, serverDataIdx).
      final gen = Gen.tuple2(
        Gen.integer(_b(0), _b(2)),
        Gen.integer(_b(0), _b(0)),
      );
      const offers = [
        [0x0304],
        [0x0304, 0x0303],
        [0x0305, 0x0304, 0x0303],
      ];
      _check(
        'retention',
        checkProperty<(BigInt, BigInt)>(
          _b(16402),
          PbtOptions(numTests: 200, seed: _b(16402)),
          (rng) => gen.sample(rng),
          (t) {
            final offerVersions = offers[t.$1.toInt() % offers.length];
            final clientData = [
              offerVersions.length * 2,
              for (final v in offerVersions) ...[(v >> 8) & 0xff, v & 0xff],
            ];
            final selection = _priorSelection(
              _clientBody([(43, clientData)]),
              _serverBody([
                (43, [0x03, 0x04])
              ]),
            );
            final offer = ClientVersionOffer(offerVersions);
            final policy = ExtensionContextPolicy(
              standardTls13ExtensionRules,
            );
            final bound = bindServerHelloVersionSelection(
              selection,
              offer,
              policy,
            );
            if (!identical(bound.selection, selection)) return false;
            if (!identical(bound.versionOffer, offer)) return false;
            if (!identical(bound.extensionPolicy, policy)) return false;
            if (bound.version.wireId != 0x0304) return false;
            if (bound.kind != Tls13ServerHelloKind.serverHello) return false;
            return true;
          },
        ),
      );
    });
  });
}

/// Model of the detached-offer comparison.
bool _matches(List<int> offer, List<int> data) {
  if (data.length != 1 + offer.length * 2) return false;
  if (data[0] != offer.length * 2) return false;
  for (var i = 0; i < offer.length; i++) {
    if (offer[i] != (data[1 + 2 * i] << 8) | data[2 + 2 * i]) return false;
  }
  return true;
}

/// Model of the server selection step.
String _select(List<int> offer, List<int> data) {
  if (data.length != 2) return 'VersionSelection(MalformedServerSelection)';
  final selected = (data[0] << 8) | data[1];
  if (!offer.contains(selected)) {
    return 'VersionSelection(UnofferedServerSelection)';
  }
  if (selected < 0x0304) {
    return 'VersionSelection(ServerSelectedPriorVersion)';
  }
  if (selected != 0x0304) {
    return 'VersionSelection(UnsupportedServerSelection)';
  }
  return 'ok';
}
