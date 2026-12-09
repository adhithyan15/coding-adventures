/// Fuzz campaign for
/// `coding_adventures_tls13_server_hello_version_selection`
/// over the in-lane `fuzz` package: hostile extensions and
/// offers must only fail in declared channels and must be
/// deterministic.
library;

import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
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

int _at(Uint8List input, int k) => input[k % input.length];

FuzzOutcome _target(Uint8List input, CoverageBitmap cov) {
  if (input.isEmpty) {
    return const OutcomePass();
  }
  cov.recordEdge(input[0] % 32);
  var j = 0;
  int b() {
    final v = _at(input, j);
    j++;
    return v;
  }

  try {
    const types = [43, 51, 10, 0, 44];
    List<(int, List<int>)> exts() {
      final count = b() % 4;
      final picked = <int>{};
      final out = <(int, List<int>)>[];
      for (var i = 0; i < count; i++) {
        final type = types[b() % types.length];
        if (!picked.add(type)) continue;
        final dataLen = b() % 8;
        out.add((type, [for (var k = 0; k < dataLen; k++) b()]));
      }
      return out;
    }

    Uint8List frame(bool client, List<(int, List<int>)> exts) {
      final body = <int>[
        0x03,
        0x03,
        ...List<int>.filled(32, client ? 0x11 : 0x22),
        3,
        1,
        2,
        3,
        if (client) ...[0, 2, 0x13, 0x01, 1, 0] else ...[0x13, 0x01, 0],
      ];
      var payloadLength = 0;
      for (final (_, data) in exts) {
        payloadLength += 4 + data.length;
      }
      body.addAll([(payloadLength >> 8) & 0xff, payloadLength & 0xff]);
      for (final (type, data) in exts) {
        body.addAll([(type >> 8) & 0xff, type & 0xff]);
        body.addAll([(data.length >> 8) & 0xff, data.length & 0xff]);
        body.addAll(data);
      }
      return Uint8List.fromList(body);
    }

    final clientExts = exts();
    final serverExts = exts();
    final versionCount = b() % 5;
    const universe = [0x0303, 0x0304, 0x0305, 0x7a7a];
    final versionOffer = {
      for (var i = 0; i < versionCount; i++) universe[b() % universe.length],
    }.toList();
    final policy = CipherSuitePolicy([
      CipherSuitePolicyEntry(
        CipherSuite.tlsAes128GcmSha256,
        BigInt.from(1000),
      ),
    ]);

    String run() {
      try {
        final client = decodeClientHello(
          frame(true, clientExts),
          ClientHelloLimits(8, ExtensionBlockLimits(128, 8)),
        );
        final server = decodeTls13ServerHello(
          frame(false, serverExts),
          Tls13ServerHelloLimits(256, 128, 8),
        );
        final suiteOffer = ClientCipherSuiteOffer([0x1301], policy);
        final selection = bindServerHelloSelection(client, suiteOffer, server);
        final bound = bindServerHelloVersionSelection(
          selection,
          ClientVersionOffer(versionOffer),
          ExtensionContextPolicy(standardTls13ExtensionRules),
        );
        // Touch every accessor so retention bugs crash
        // loudly instead of hiding.
        var checksum = bound.selection.clientHello.cipherSuiteCount;
        checksum += bound.versionOffer.length;
        checksum += bound.extensionPolicy.length;
        checksum += bound.version.wireId;
        checksum += bound.kind.index;
        return 'ok:$checksum';
      } on ServerHelloVersionSelectionError catch (e) {
        return 'version:${e.debugName}';
      } on ServerHelloSelectionError {
        return 'selection';
      } on CipherSuiteOfferError {
        return 'offer-construction';
      } on ClientHelloError catch (e) {
        return 'client:${e.debugName}';
      } on Tls13ServerHelloError catch (e) {
        return 'server:${e.debugName}';
      } on VersionError catch (e) {
        return 'versions:${e.debugName}';
      } on ExtensionContextPolicyError catch (e) {
        return 'policy:${e.debugName}';
      }
    }

    final a = run();
    cov.recordEdge(a.startsWith('ok:') ? 128 : 129);
    cov.recordEdge(140 + (a.hashCode & 7));
    final c = run();
    if (a != c) {
      return OutcomeCrash('flaky-bind', ['determinism']);
    }
    return const OutcomePass();
  } catch (e) {
    return OutcomeCrash(e.runtimeType.toString(), ['fuzz-target']);
  }
}

List<Uint8List> get _corpus => [
      Uint8List(0),
      Uint8List.fromList([43, 4, 3, 4]),
      Uint8List.fromList(List<int>.filled(20, 0xff)),
      Uint8List.fromList(List<int>.generate(32, (i) => i * 5)),
    ];

/// Runs the campaign over [_corpus] with [_target].
///
/// The committed test uses the defaults (2,000 iterations, seed
/// 1646); longer ad-hoc runs import this file and pass bigger budgets.
FuzzReport runCampaign({int maxIterations = 2000, BigInt? seed}) => fuzzTarget(
      _corpus,
      FuzzOptions(
          maxIterations: maxIterations,
          maxInputLen: 96,
          seed: seed ?? BigInt.from(1646)),
      _target,
    );

void main() {
  group('fuzz campaign', () {
    test('bounded run: total, deterministic, well-formed', () {
      final report = runCampaign();
      expect(report.crashes, isEmpty,
          reason: report.crashes
              .map((c) =>
                  '${c.signature} ${c.kind} ${c.frames} input=${c.minimalInput}')
              .join('; '));
      expect(report.iterations, greaterThan(100));
      expect(report.totalEdges, greaterThan(5));
    });
  });
}
