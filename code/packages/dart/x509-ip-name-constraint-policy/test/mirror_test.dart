/// Mirror tests for `coding_adventures_x509_ip_name_constraint_policy`:
/// every reference test transcribed, plus equality and exact
/// rendering coverage for each kind, the error wrapper, and
/// the evidence value.
library;

import 'dart:typed_data';

import 'package:coding_adventures_x509_ip_name_constraint_policy/x509_ip_name_constraint_policy.dart';
import 'package:test/test.dart';

Uint8List _v4(List<int> address, List<int> mask) =>
    Uint8List.fromList([...address, ...mask]);

Uint8List _v6(List<int> address, List<int> mask) =>
    Uint8List.fromList([...address, ...mask]);

Uint8List _prefixMask(int bytes, int prefixBits) {
  final mask = List.filled(bytes, 0);
  for (var bit = 0; bit < prefixBits; bit++) {
    mask[bit ~/ 8] |= 0x80 >> (bit % 8);
  }
  return Uint8List.fromList(mask);
}

void main() {
  group('reference mirrors', () {
    test('evaluates ipv4 exact and subnet constraints', () {
      final exact = _v4([192, 0, 2, 7], [255, 255, 255, 255]);
      final subnet = _v4([198, 51, 100, 0], [255, 255, 255, 0]);
      final addresses = [
        Uint8List.fromList([192, 0, 2, 7]),
        Uint8List.fromList([198, 51, 100, 42]),
      ];

      final evidence =
          evaluateIpNameConstraints([exact, subnet], [], addresses);
      expect(evidence.count, 2);
      expect(evidence.isEmpty, isFalse);

      try {
        evaluateIpNameConstraints([
          exact
        ], [], [
          Uint8List.fromList([192, 0, 2, 8])
        ]);
        fail('expected IpNameConstraintError');
      } on IpNameConstraintError catch (e) {
        expect(e.kind, const PresentedAddressNotPermitted());
      }
    });

    test('evaluates ipv6 constraints and separates address families', () {
      final base = [0x20, 0x01, 0x0d, 0xb8, ...List.filled(12, 0)];
      final constraint = _v6(base, _prefixMask(16, 32).toList());
      final inside = [...base]..[15] = 1;
      final ipv4 = [32, 1, 13, 184];

      expect(
          evaluateIpNameConstraints(
              [constraint], [], [Uint8List.fromList(inside)]),
          isA<ConstrainedIpAddresses>());
      try {
        evaluateIpNameConstraints([constraint], [], [Uint8List.fromList(ipv4)]);
        fail('expected IpNameConstraintError');
      } on IpNameConstraintError catch (e) {
        expect(e.kind, const PresentedAddressNotPermitted());
      }
    });

    test('excluded constraints take precedence', () {
      final permitted = _v4([192, 0, 2, 0], [255, 255, 255, 0]);
      final excluded = _v4([192, 0, 2, 128], [255, 255, 255, 128]);

      expect(
          evaluateIpNameConstraints([
            permitted
          ], [
            excluded
          ], [
            Uint8List.fromList([192, 0, 2, 42])
          ]),
          isA<ConstrainedIpAddresses>());
      try {
        evaluateIpNameConstraints([
          permitted
        ], [
          excluded
        ], [
          Uint8List.fromList([192, 0, 2, 200])
        ]);
        fail('expected IpNameConstraintError');
      } on IpNameConstraintError catch (e) {
        expect(e.kind, const PresentedAddressExcluded());
      }
    });

    test('absent permitted set accepts any nonexcluded family', () {
      final excluded = _v4([10, 0, 0, 0], [255, 0, 0, 0]);
      final evidence = evaluateIpNameConstraints([], [
        excluded
      ], [
        Uint8List.fromList([203, 0, 113, 9])
      ]);
      expect(evidence.count, 1);
      expect(evaluateIpNameConstraints([], [], []).isEmpty, isTrue);
    });

    test('accepts every ipv4 and ipv6 cidr prefix', () {
      for (var prefix = 0; prefix <= 32; prefix++) {
        final constraint =
            _v4([192, 0, 2, 129], _prefixMask(4, prefix).toList());
        expect(
            evaluateIpNameConstraints([
              constraint
            ], [], [
              Uint8List.fromList([192, 0, 2, 129])
            ]),
            isA<ConstrainedIpAddresses>());
      }
      for (var prefix = 0; prefix <= 128; prefix++) {
        final constraint =
            _v6(List.filled(16, 0x20), _prefixMask(16, prefix).toList());
        expect(
            evaluateIpNameConstraints(
                [constraint], [], [Uint8List.fromList(List.filled(16, 0x20))]),
            isA<ConstrainedIpAddresses>());
      }
    });

    test('rejects noncontiguous masks in either collection', () {
      final invalidV4 = _v4([192, 0, 2, 0], [255, 0, 255, 0]);
      final invalidV6Mask = _prefixMask(16, 64).toList()..[15] = 1;
      final invalidV6 = _v6(List.filled(16, 0), invalidV6Mask);

      try {
        evaluateIpNameConstraints([invalidV4], [], []);
        fail('expected IpNameConstraintError');
      } on IpNameConstraintError catch (e) {
        expect(e.kind, const InvalidPermittedConstraint(NonContiguousMask()));
        expect(e.itemIndex, 0);
      }

      try {
        evaluateIpNameConstraints([], [invalidV6], []);
        fail('expected IpNameConstraintError');
      } on IpNameConstraintError catch (e) {
        expect(e.kind, const InvalidExcludedConstraint(NonContiguousMask()));
      }
    });

    test('rejects invalid constraint and presented lengths', () {
      for (var length = 0; length <= 33; length++) {
        if (length == 8 || length == 32) {
          continue;
        }
        final value = Uint8List(length);
        try {
          evaluateIpNameConstraints([value], [], []);
          fail('expected IpNameConstraintError for length $length');
        } on IpNameConstraintError catch (e) {
          expect(e.kind,
              const InvalidPermittedConstraint(ConstraintInvalidLength()));
        }
      }

      for (var length = 0; length <= 17; length++) {
        if (length == 4 || length == 16) {
          continue;
        }
        final value = Uint8List(length);
        try {
          evaluateIpNameConstraints([], [], [value]);
          fail('expected IpNameConstraintError for length $length');
        } on IpNameConstraintError catch (e) {
          expect(
              e.kind, const InvalidPresentedAddress(PresentedInvalidLength()));
        }
      }
    });

    test('validates all constraints before accepting an address', () {
      final valid = _v4([192, 0, 2, 0], [255, 255, 255, 0]);
      final invalid = _v4([198, 51, 100, 0], [255, 0, 255, 0]);
      try {
        evaluateIpNameConstraints([
          valid,
          invalid
        ], [], [
          Uint8List.fromList([192, 0, 2, 42])
        ]);
        fail('expected IpNameConstraintError');
      } on IpNameConstraintError catch (e) {
        expect(e.kind, const InvalidPermittedConstraint(NonContiguousMask()));
        expect(e.itemIndex, 1);
      }
    });

    test('collection ceilings are exact and checked before evaluation', () {
      final constraint = _v4([0, 0, 0, 0], [0, 0, 0, 0]);
      final permitted = List.filled(maxPermittedIpConstraints, constraint);
      final presented = List.filled(
          maxPresentedIpAddresses, Uint8List.fromList([192, 0, 2, 1]));
      expect(evaluateIpNameConstraints(permitted, [], presented).count,
          maxPresentedIpAddresses);

      final cases = <(
        List<Uint8List>,
        List<Uint8List>,
        List<Uint8List>,
        IpNameConstraintErrorKind
      )>[
        (
          [...permitted, constraint],
          [],
          <Uint8List>[],
          const TooManyPermittedConstraints(),
        ),
        (
          <Uint8List>[],
          [for (var i = 0; i <= maxExcludedIpConstraints; i++) constraint],
          <Uint8List>[],
          const TooManyExcludedConstraints(),
        ),
        (
          <Uint8List>[],
          <Uint8List>[],
          [
            for (var i = 0; i <= maxPresentedIpAddresses; i++)
              Uint8List.fromList([192, 0, 2, 1])
          ],
          const TooManyPresentedAddresses(),
        ),
      ];
      for (final entry in cases) {
        try {
          evaluateIpNameConstraints(entry.$1, entry.$2, entry.$3);
          fail('expected IpNameConstraintError');
        } on IpNameConstraintError catch (e) {
          expect(e.kind, entry.$4);
          expect(e.itemIndex, 256);
        }
      }
    });

    test('errors are stable and redacted', () {
      final invalid = _v4([203, 0, 113, 77], [255, 0, 255, 0]);
      try {
        evaluateIpNameConstraints([invalid], [], []);
        fail('expected IpNameConstraintError');
      } on IpNameConstraintError catch (e) {
        expect(e.toString(),
            'X.509 IP name constraint error InvalidPermittedConstraint(NonContiguousMask) at item 0');
        expect(e.toString(), isNot(contains('203')));
        expect(e.toString(), isNot(contains('113')));
      }
    });
  });

  group('kinds', () {
    test('renderings carry the reference Display text', () {
      final cases = <IpNameConstraintErrorKind, String>{
        const TooManyPermittedConstraints():
            'X.509 IP name constraint error TooManyPermittedConstraints at item 256',
        const TooManyExcludedConstraints():
            'X.509 IP name constraint error TooManyExcludedConstraints at item 256',
        const TooManyPresentedAddresses():
            'X.509 IP name constraint error TooManyPresentedAddresses at item 256',
        const InvalidPermittedConstraint(ConstraintInvalidLength()):
            'X.509 IP name constraint error InvalidPermittedConstraint(InvalidLength) at item 1',
        const InvalidPermittedConstraint(NonContiguousMask()):
            'X.509 IP name constraint error InvalidPermittedConstraint(NonContiguousMask) at item 1',
        const InvalidExcludedConstraint(ConstraintInvalidLength()):
            'X.509 IP name constraint error InvalidExcludedConstraint(InvalidLength) at item 1',
        const InvalidExcludedConstraint(NonContiguousMask()):
            'X.509 IP name constraint error InvalidExcludedConstraint(NonContiguousMask) at item 1',
        const InvalidPresentedAddress(PresentedInvalidLength()):
            'X.509 IP name constraint error InvalidPresentedAddress(InvalidLength) at item 1',
        const PresentedAddressExcluded():
            'X.509 IP name constraint error PresentedAddressExcluded at item 1',
        const PresentedAddressNotPermitted():
            'X.509 IP name constraint error PresentedAddressNotPermitted at item 1',
      };
      cases.forEach((kind, rendering) {
        final index = rendering.endsWith('item 256') ? 256 : 1;
        expect(IpNameConstraintError(kind, index).toString(), rendering);
      });
    });

    test('equality and hash codes follow the payload', () {
      const units = [
        TooManyPermittedConstraints(),
        TooManyExcludedConstraints(),
        TooManyPresentedAddresses(),
        PresentedAddressExcluded(),
        PresentedAddressNotPermitted(),
      ];
      for (var i = 0; i < units.length; i++) {
        for (var j = 0; j < units.length; j++) {
          expect(units[i] == units[j], i == j);
        }
        expect(units[i].hashCode, units[i].hashCode);
        expect(units[i] == 'x', isFalse);
      }
      expect(const InvalidPermittedConstraint(ConstraintInvalidLength()),
          const InvalidPermittedConstraint(ConstraintInvalidLength()));
      expect(
          const InvalidPermittedConstraint(ConstraintInvalidLength()).hashCode,
          const InvalidPermittedConstraint(ConstraintInvalidLength()).hashCode);
      expect(const InvalidPermittedConstraint(ConstraintInvalidLength()),
          isNot(const InvalidPermittedConstraint(NonContiguousMask())));
      expect(const InvalidPermittedConstraint(ConstraintInvalidLength()),
          isNot(const TooManyPermittedConstraints()));
      expect(const InvalidExcludedConstraint(NonContiguousMask()),
          const InvalidExcludedConstraint(NonContiguousMask()));
      expect(const InvalidExcludedConstraint(NonContiguousMask()).hashCode,
          const InvalidExcludedConstraint(NonContiguousMask()).hashCode);
      expect(const InvalidExcludedConstraint(NonContiguousMask()),
          isNot(const InvalidExcludedConstraint(ConstraintInvalidLength())));
      expect(const InvalidExcludedConstraint(NonContiguousMask()),
          isNot(const TooManyExcludedConstraints()));
      expect(const InvalidPresentedAddress(PresentedInvalidLength()),
          const InvalidPresentedAddress(PresentedInvalidLength()));
      expect(const InvalidPresentedAddress(PresentedInvalidLength()),
          isNot(const TooManyPresentedAddresses()));
      expect(const InvalidPresentedAddress(PresentedInvalidLength()).hashCode,
          const InvalidPresentedAddress(PresentedInvalidLength()).hashCode);
      expect(const ConstraintInvalidLength(), const ConstraintInvalidLength());
      expect(const ConstraintInvalidLength().hashCode,
          const ConstraintInvalidLength().hashCode);
      expect(const ConstraintInvalidLength(), isNot(const NonContiguousMask()));
      expect(const NonContiguousMask(), const NonContiguousMask());
      expect(const NonContiguousMask().hashCode,
          const NonContiguousMask().hashCode);
      expect(const PresentedInvalidLength(), const PresentedInvalidLength());
      expect(const PresentedInvalidLength().hashCode,
          const PresentedInvalidLength().hashCode);
      expect(const ConstraintInvalidLength() == 'x', isFalse);
      expect(const NonContiguousMask() == 'x', isFalse);
      expect(const PresentedInvalidLength() == 'x', isFalse);
      expect(
          IpNameConstraintError(const PresentedAddressExcluded(), 2) ==
              IpNameConstraintError(const PresentedAddressExcluded(), 2),
          isTrue);
      expect(
          IpNameConstraintError(const PresentedAddressExcluded(), 2).hashCode,
          IpNameConstraintError(const PresentedAddressExcluded(), 2).hashCode);
      expect(
          IpNameConstraintError(const PresentedAddressExcluded(), 2) ==
              IpNameConstraintError(const PresentedAddressExcluded(), 3),
          isFalse);
      expect(
          IpNameConstraintError(const PresentedAddressExcluded(), 2) ==
              IpNameConstraintError(const PresentedAddressNotPermitted(), 2),
          isFalse);
      expect(IpNameConstraintError(const PresentedAddressExcluded(), 2) == 'x',
          isFalse);
    });
  });

  group('values', () {
    test('evidence compares and renders counts', () {
      const evidence = ConstrainedIpAddresses(2);
      expect(evidence, const ConstrainedIpAddresses(2));
      expect(evidence.hashCode, const ConstrainedIpAddresses(2).hashCode);
      expect(evidence, isNot(const ConstrainedIpAddresses(3)));
      expect(evidence.isEmpty, isFalse);
      expect(const ConstrainedIpAddresses(0).isEmpty, isTrue);
      expect(evidence.toString(), 'ConstrainedIpAddresses { count: 2 }');
      expect(evidence == 'x', isFalse);
    });

    test('constants carry the work bounds', () {
      expect(maxPermittedIpConstraints, 256);
      expect(maxExcludedIpConstraints, 256);
      expect(maxPresentedIpAddresses, 256);
    });
  });
}
