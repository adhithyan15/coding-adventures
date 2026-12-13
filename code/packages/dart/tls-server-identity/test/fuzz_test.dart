/// Hostile-input fuzz campaign for `coding_adventures_tls_server_identity`,
/// using the in-lane `fuzz` package: raw bytes decode (malformed sequences
/// become U+FFFD, like any caller-supplied string) and drive
/// [verifyServerIdentity] with the first line as the reference and the rest
/// as presented candidates (each parsed as an IP first, else kept as a DNS
/// name). Only [IdentityError] may escape; every successful run must agree
/// with a second run. Fixed seed, so the campaign reproduces exactly.
library;

import 'dart:convert';
import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_tls_server_identity/tls_server_identity.dart';
import 'package:test/test.dart';

FuzzOutcome target(Uint8List input, CoverageBitmap cov) {
  final text = utf8.decode(input, allowMalformed: true);
  cov.recordEdge(input.length % 64);
  final lines = text.split('\n');
  final referenceText = lines.first;
  final candidates = lines.skip(1).take(8).toList();
  final dnsNames = <String>[];
  final ips = <IpAddress>[];
  for (final candidate in candidates) {
    final ip = IpAddress.tryParse(candidate);
    if (ip != null) {
      ips.add(ip);
    } else {
      dnsNames.add(candidate);
    }
  }

  String run() {
    final reference = ReferenceIdentity.parse(referenceText);
    final verified =
        verifyServerIdentity(reference, PresentedIdentities(dnsNames, ips));
    return '${verified.kind}:${verified.debugName}';
  }

  try {
    final first = run();
    cov.recordEdge(100 + (first.length % 16));
    if (run() != first) {
      return const OutcomeCrash('model-divergence', ['nondeterministic']);
    }
    return const OutcomePass();
  } on InvalidReference catch (e) {
    cov.recordEdge(200 + (e.reason.index % 16));
    return const OutcomePass();
  } on TooManyPresentedIdentifiers {
    cov.recordEdge(216);
    return const OutcomePass();
  } on Mismatch catch (e) {
    cov.recordEdge(220 + (e.invalidDnsIdentifiers % 16));
    return const OutcomePass();
  } catch (_) {
    return const OutcomeCrash('model-divergence', ['unexpected-throw']);
  }
}

void main() {
  test('fuzz hostile bytes fail closed and stay consistent', () {
    final seeds = [
      Uint8List(0),
      Uint8List.fromList([0]),
      Uint8List.fromList(utf8.encode('api.example.test\n*.example.test\n')),
      Uint8List.fromList(utf8.encode('192.0.2.10\n192.0.2.10\n::1\n')),
      Uint8List.fromList(utf8.encode('a..b\n*.*.x\n_underscore\n')),
      Uint8List.fromList(utf8.encode('2001:db8::1\n2001:0db8::0001\n')),
      Uint8List.fromList(List.filled(64, 0xFF)),
      Uint8List.fromList(List.generate(128, (i) => (i * 31 + 7) & 255)),
    ];
    final report = fuzzTarget(
      seeds,
      FuzzOptions(maxIterations: 2000, seed: BigInt.from(5210)),
      target,
    );
    expect(report.crashes, isEmpty,
        reason: report.crashes
            .map((c) => '${c.kind} ${c.frames.join(',')}')
            .join('\n'));
    expect(report.iterations, 2000);
  });
}
