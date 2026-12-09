/// Edge tests for `coding_adventures_x509_revocation_policy`:
/// failure-order shadowing, single-instant intervals, the
/// status shape, and acceptance retention.
library;

import 'dart:typed_data';

import 'package:coding_adventures_der_asn1/der_asn1.dart';
import 'package:coding_adventures_x509_revocation_policy/x509_revocation_policy.dart';
import 'package:coding_adventures_x509_time/x509_time.dart';
import 'package:test/test.dart';

X509Time _utc(String contents) {
  final decoder = Asn1Decoder();
  final root = decoder
      .decodeExact(Uint8List.fromList([0x17, 13, ...contents.codeUnits]));
  return decodeX509Time(root);
}

X509RevocationObservation _observation(
  X509RevocationStatus status, [
  String? thisUpdate,
  String? nextUpdate,
]) =>
    X509RevocationObservation(
      status,
      thisUpdate == null ? null : _utc(thisUpdate),
      nextUpdate == null ? null : _utc(nextUpdate),
    );

X509RevocationPolicyError _fails(
    X509RevocationObservation? observation, String observed) {
  try {
    evaluateX509RevocationObservation(observation, _utc(observed));
  } on X509RevocationPolicyError catch (e) {
    return e;
  }
  fail('expected X509RevocationPolicyError');
}

void main() {
  group('failure order', () {
    test('earlier checks shadow later ones', () {
      // Revoked with missing endpoints: status wins.
      expect(
          _fails(_observation(X509RevocationStatus.revoked), '241001000000Z')
              .kind,
          const PolicyRevoked());
      // Missing thisUpdate with an inverted would-be range:
      // presence wins over ordering.
      expect(
          _fails(_observation(X509RevocationStatus.good, null, '241001000000Z'),
                  '241001000000Z')
              .kind,
          const MissingThisUpdate());
      // Inverted range with a future time: ordering wins.
      expect(
          _fails(
                  _observation(X509RevocationStatus.good, '241002000000Z',
                      '241001000000Z'),
                  '240901000000Z')
              .kind,
          const InvertedUpdateRange());
      // Future time shadows staleness (a time cannot be both
      // unless inverted, which fails first).
      expect(
          _fails(
                  _observation(X509RevocationStatus.good, '241001000000Z',
                      '241002000000Z'),
                  '240901000000Z')
              .kind,
          const FutureThisUpdate());
    });

    test('single instant intervals accept exactly that instant', () {
      final observation = _observation(
          X509RevocationStatus.good, '241001120000Z', '241001120000Z');
      final accepted =
          evaluateX509RevocationObservation(observation, _utc('241001120000Z'));
      expect(accepted.observationTime, _utc('241001120000Z'));
      expect(
          _fails(observation, '241001115959Z').kind, const FutureThisUpdate());
      expect(
          _fails(observation, '241001120001Z').kind, const StaleNextUpdate());
    });
  });

  group('status shape', () {
    test('exactly three statuses in documented order', () {
      expect(X509RevocationStatus.values.length, 3);
      expect(X509RevocationStatus.values[0], X509RevocationStatus.good);
      expect(X509RevocationStatus.values[1], X509RevocationStatus.revoked);
      expect(X509RevocationStatus.values[2], X509RevocationStatus.unknown);
    });
  });

  group('acceptance', () {
    test('retains the exact caller objects', () {
      final observation = _observation(
        X509RevocationStatus.good,
        '241001000000Z',
        '241002000000Z',
      );
      final time = _utc('241001120000Z');
      final accepted = evaluateX509RevocationObservation(observation, time);
      expect(identical(accepted.observation, observation), isTrue);
      expect(identical(accepted.observationTime, time), isTrue);
    });
  });
}
