/// Mirror tests for `coding_adventures_x509_revocation_policy`:
/// every reference test transcribed, plus equality and exact
/// rendering coverage for each kind, the error wrapper, and
/// the observation value.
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

X509RevocationPolicyErrorKind _kind(
    X509RevocationObservation? observation, String observed) {
  try {
    evaluateX509RevocationObservation(observation, _utc(observed));
  } on X509RevocationPolicyError catch (e) {
    return e.kind;
  }
  fail('expected X509RevocationPolicyError');
}

void main() {
  group('reference mirrors', () {
    test('accepts good observations at inclusive freshness endpoints', () {
      final revocation = _observation(
        X509RevocationStatus.good,
        '241001000000Z',
        '241002000000Z',
      );

      for (final observed in ['241001000000Z', '241002000000Z']) {
        final accepted =
            evaluateX509RevocationObservation(revocation, _utc(observed));
        expect(identical(accepted.observation, revocation), isTrue);
        expect(accepted.observationTime, _utc(observed));
        expect(accepted.toString(), 'X509RevocationPolicyAcceptance');
        expect(accepted.observation.status, X509RevocationStatus.good);
        expect(accepted.observation.thisUpdate, isNotNull);
        expect(accepted.observation.nextUpdate, isNotNull);
      }
    });

    test('missing revoked and unknown observations fail closed', () {
      const observed = '241001120000Z';
      expect(_kind(null, observed), const MissingObservation());

      for (final entry in [
        (X509RevocationStatus.revoked, const PolicyRevoked()),
        (X509RevocationStatus.unknown, const PolicyUnknown()),
      ]) {
        final revocation = _observation(entry.$1);
        expect(_kind(revocation, observed), entry.$2);
      }
    });

    test('both freshness endpoints are mandatory', () {
      const observed = '241001120000Z';
      final missingThis =
          _observation(X509RevocationStatus.good, null, '241002000000Z');
      expect(_kind(missingThis, observed), const MissingThisUpdate());

      final missingNext =
          _observation(X509RevocationStatus.good, '241001000000Z', null);
      expect(_kind(missingNext, observed), const MissingNextUpdate());
    });

    test('inverted future and stale ranges fail closed', () {
      final inverted = _observation(
        X509RevocationStatus.good,
        '241002000000Z',
        '241001000000Z',
      );
      expect(_kind(inverted, '241001120000Z'), const InvertedUpdateRange());

      final bounded = _observation(
        X509RevocationStatus.good,
        '241001000000Z',
        '241002000000Z',
      );
      expect(_kind(bounded, '240930235959Z'), const FutureThisUpdate());
      expect(_kind(bounded, '241002000001Z'), const StaleNextUpdate());
    });

    test('errors are stable and payload free', () {
      final revocation = _observation(
        X509RevocationStatus.good,
        '241001000000Z',
        '241002000000Z',
      );
      try {
        evaluateX509RevocationObservation(revocation, _utc('241003123456Z'));
        fail('expected X509RevocationPolicyError');
      } on X509RevocationPolicyError catch (e) {
        expect(e.kind, const StaleNextUpdate());
        expect(e.toString(), 'X.509 revocation policy error StaleNextUpdate');
        expect(e.toString(), isNot(contains('241003123456')));
      }
    });
  });

  group('kinds', () {
    test('renderings carry the reference Display text', () {
      final cases = <X509RevocationPolicyErrorKind, String>{
        const MissingObservation(): 'MissingObservation',
        const PolicyRevoked(): 'Revoked',
        const PolicyUnknown(): 'Unknown',
        const MissingThisUpdate(): 'MissingThisUpdate',
        const MissingNextUpdate(): 'MissingNextUpdate',
        const InvertedUpdateRange(): 'InvertedUpdateRange',
        const FutureThisUpdate(): 'FutureThisUpdate',
        const StaleNextUpdate(): 'StaleNextUpdate',
      };
      cases.forEach((kind, name) {
        expect(X509RevocationPolicyError(kind).toString(),
            'X.509 revocation policy error $name');
      });
    });

    test('equality and hash codes follow the variant', () {
      const all = [
        MissingObservation(),
        PolicyRevoked(),
        PolicyUnknown(),
        MissingThisUpdate(),
        MissingNextUpdate(),
        InvertedUpdateRange(),
        FutureThisUpdate(),
        StaleNextUpdate(),
      ];
      for (var i = 0; i < all.length; i++) {
        for (var j = 0; j < all.length; j++) {
          expect(all[i] == all[j], i == j);
        }
        expect(all[i].hashCode, all[i].hashCode);
      }
      for (final kind in all) {
        expect(kind == 'x', isFalse);
      }
      expect({for (final kind in all) kind.hashCode}.length, 8);
      expect(
          X509RevocationPolicyError(const MissingObservation()) ==
              X509RevocationPolicyError(const MissingObservation()),
          isTrue);
      expect(X509RevocationPolicyError(const MissingObservation()).hashCode,
          X509RevocationPolicyError(const MissingObservation()).hashCode);
      expect(
          X509RevocationPolicyError(const MissingObservation()) ==
              X509RevocationPolicyError(const PolicyRevoked()),
          isFalse);
      expect(X509RevocationPolicyError(const MissingObservation()) == 'x',
          isFalse);
    });
  });

  group('values', () {
    test('rendering matches the reference derived Debug', () {
      final observation = _observation(
        X509RevocationStatus.good,
        '241001000000Z',
        null,
      );
      expect(observation.toString(),
          'X509RevocationObservation { status: Good, this_update: Some(X509Time { encoding: UtcTime, year: 2024, month: 10, day: 1, hour: 0, minute: 0, second: 0 }), next_update: None }');
      final revoked = _observation(X509RevocationStatus.revoked, null, null);
      expect(revoked.toString(),
          'X509RevocationObservation { status: Revoked, this_update: None, next_update: None }');
      final unknown = _observation(X509RevocationStatus.unknown, null, null);
      expect(unknown.toString(),
          'X509RevocationObservation { status: Unknown, this_update: None, next_update: None }');
    });

    test('equality follows status and endpoints', () {
      final base = _observation(
        X509RevocationStatus.good,
        '241001000000Z',
        '241002000000Z',
      );
      expect(
          base,
          _observation(
              X509RevocationStatus.good, '241001000000Z', '241002000000Z'));
      expect(
          base.hashCode,
          _observation(
                  X509RevocationStatus.good, '241001000000Z', '241002000000Z')
              .hashCode);
      expect(
          base,
          isNot(_observation(
              X509RevocationStatus.revoked, '241001000000Z', '241002000000Z')));
      expect(base, isNot(_observation(X509RevocationStatus.good)));
      expect(
          base,
          isNot(_observation(
              X509RevocationStatus.good, '241001000001Z', '241002000000Z')));
      expect(
          base,
          isNot(_observation(
              X509RevocationStatus.good, '241001000000Z', '241002000001Z')));
      expect(base == 'x', isFalse);
    });
  });
}
