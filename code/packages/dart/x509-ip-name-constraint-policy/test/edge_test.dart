/// Edge tests for `coding_adventures_x509_ip_name_constraint_policy`:
/// mask shapes, family separation, check ordering, index
/// attribution, and boundary capacities.
library;

import 'dart:typed_data';

import 'package:coding_adventures_x509_ip_name_constraint_policy/x509_ip_name_constraint_policy.dart';
import 'package:test/test.dart';

Uint8List _v4(List<int> address, List<int> mask) =>
    Uint8List.fromList([...address, ...mask]);

Uint8List _v6(List<int> address, List<int> mask) =>
    Uint8List.fromList([...address, ...mask]);

void main() {
  group('masks', () {
    test('zero masks accept every address of their family', () {
      final v4 = _v4([0, 0, 0, 0], [0, 0, 0, 0]);
      final evidence = evaluateIpNameConstraints([
        v4
      ], [], [
        Uint8List.fromList([1, 2, 3, 4])
      ]);
      expect(evidence.count, 1);

      final v6 = _v6(List.filled(16, 0), List.filled(16, 0));
      final evidence6 = evaluateIpNameConstraints(
          [v6], [], [Uint8List.fromList(List.filled(16, 0x20))]);
      expect(evidence6.count, 1);
    });

    test('host masks match exactly one address', () {
      final exact = _v4([192, 0, 2, 7], [255, 255, 255, 255]);
      expect(
          evaluateIpNameConstraints([
            exact
          ], [], [
            Uint8List.fromList([192, 0, 2, 7])
          ]).count,
          1);
      try {
        evaluateIpNameConstraints([
          exact
        ], [], [
          Uint8List.fromList([192, 0, 2, 8])
        ]);
        fail('expected IpNameConstraintError');
      } on IpNameConstraintError catch (e) {
        expect(e.kind, const PresentedAddressNotPermitted());
        expect(e.itemIndex, 0);
      }
    });

    test('non-byte-aligned masks compare partial octets', () {
      // /25: 192.0.2.0 and 192.0.2.127 match, 192.0.2.128 does not.
      final slash25 = _v4([192, 0, 2, 0], [255, 255, 255, 128]);
      for (final last in [0, 127]) {
        expect(
            evaluateIpNameConstraints([
              slash25
            ], [], [
              Uint8List.fromList([192, 0, 2, last])
            ]).count,
            1);
      }
      try {
        evaluateIpNameConstraints([
          slash25
        ], [], [
          Uint8List.fromList([192, 0, 2, 128])
        ]);
        fail('expected IpNameConstraintError');
      } on IpNameConstraintError catch (e) {
        expect(e.kind, const PresentedAddressNotPermitted());
      }
    });

    test('interior zero bits reject the mask', () {
      for (final mask in [
        [255, 255, 254, 255],
        [255, 127, 255, 255],
        [0, 255, 255, 255],
      ]) {
        try {
          evaluateIpNameConstraints([
            _v4([192, 0, 2, 0], mask)
          ], [], []);
          fail('expected IpNameConstraintError for $mask');
        } on IpNameConstraintError catch (e) {
          expect(e.kind, const InvalidPermittedConstraint(NonContiguousMask()));
        }
      }
    });
  });

  group('ordering', () {
    test('excluded validation precedes presented validation', () {
      final invalidExcluded = _v4([10, 0, 0, 0], [255, 0, 255, 0]);
      try {
        evaluateIpNameConstraints([], [
          invalidExcluded
        ], [
          Uint8List.fromList([1, 2, 3])
        ]);
        fail('expected IpNameConstraintError');
      } on IpNameConstraintError catch (e) {
        expect(e.kind, const InvalidExcludedConstraint(NonContiguousMask()));
        expect(e.itemIndex, 0);
      }
    });

    test('presented validation precedes exclusion verdicts', () {
      final excluded = _v4([10, 0, 0, 0], [255, 0, 0, 0]);
      try {
        evaluateIpNameConstraints([], [
          excluded
        ], [
          Uint8List.fromList([1, 2, 3])
        ]);
        fail('expected IpNameConstraintError');
      } on IpNameConstraintError catch (e) {
        expect(e.kind, const InvalidPresentedAddress(PresentedInvalidLength()));
        expect(e.itemIndex, 0);
      }
    });

    test('first failing presented index is reported', () {
      final permitted = _v4([192, 0, 2, 0], [255, 255, 255, 0]);
      try {
        evaluateIpNameConstraints([
          permitted
        ], [], [
          Uint8List.fromList([192, 0, 2, 1]),
          Uint8List.fromList([192, 0, 2, 2]),
          Uint8List.fromList([10, 0, 0, 1]),
        ]);
        fail('expected IpNameConstraintError');
      } on IpNameConstraintError catch (e) {
        expect(e.kind, const PresentedAddressNotPermitted());
        expect(e.itemIndex, 2);
      }
    });

    test('capacity order is permitted excluded presented', () {
      final big = List.filled(maxPermittedIpConstraints + 1, Uint8List(8));
      try {
        evaluateIpNameConstraints(big, big, big);
        fail('expected IpNameConstraintError');
      } on IpNameConstraintError catch (e) {
        expect(e.kind, const TooManyPermittedConstraints());
        expect(e.itemIndex, maxPermittedIpConstraints);
      }
    });
  });

  group('families', () {
    test('ipv6 exclusion does not touch ipv4 addresses', () {
      final excluded = _v6(List.filled(16, 0), List.filled(16, 0));
      final evidence = evaluateIpNameConstraints([], [
        excluded
      ], [
        Uint8List.fromList([192, 0, 2, 1])
      ]);
      expect(evidence.count, 1);
    });
  });
}
