/// Mirror tests for `coding_adventures_tls13_supported_groups`:
/// every reference test transcribed, plus equality and exact
/// rendering coverage for each error, the limits value, and both
/// `Debug` shapes.
library;

import 'dart:typed_data';

import 'package:coding_adventures_tls13_supported_groups/tls13_supported_groups.dart';
import 'package:test/test.dart';

NamedGroupListLimits _limits(int max) => NamedGroupListLimits(max);

List<int> _collect(NamedGroupList list) {
  final out = <int>[];
  final groups = list.iter();
  while (groups.moveNext()) {
    out.add(groups.current);
  }
  return out;
}

NamedGroupListError _fails(Uint8List data, int max) {
  try {
    decodeSupportedGroups(data, _limits(max));
  } on NamedGroupListError catch (e) {
    return e;
  }
  fail('expected NamedGroupListError');
}

void main() {
  group('reference mirrors', () {
    test('decodes known, unknown, and private-use identifiers in order', () {
      final encoded = Uint8List.fromList(
          [0, 8, 0x00, 0x1d, 0x7a, 0x7a, 0xfe, 0x00, 0x01, 0x00]);
      final list = decodeSupportedGroups(encoded, _limits(8));

      expect(list.extensionData, encoded);
      expect(identical(list.extensionData, encoded), isTrue);
      expect(list.length, 4);
      expect(list.isEmpty, isFalse);
      expect(list.get(0), 0x001d);
      expect(list.get(1), 0x7a7a);
      expect(list.get(2), 0xfe00);
      expect(list.get(3), 0x0100);
      expect(list.get(4), isNull);
      expect(list.contains(0x001d), isTrue);
      expect(list.contains(0x0017), isFalse);
      expect(_collect(list), [0x001d, 0x7a7a, 0xfe00, 0x0100]);
    });

    test('iterator is exact size, fused, and redacted', () {
      final encoded = Uint8List.fromList([0, 4, 0xaa, 0xbb, 0xcc, 0xdd]);
      final list = decodeSupportedGroups(encoded, _limits(2));
      final groups = list.iter();

      expect(groups.length, 2);
      final freshDebug = groups.toString();
      expect(freshDebug, contains('remaining_group_count: 2'));
      expect(freshDebug, contains('[OPAQUE]'));
      for (final disclosed in ['170', '187', '204', '221', '0xaa', '0xbb']) {
        expect(freshDebug, isNot(contains(disclosed)));
      }

      expect(groups.moveNext(), isTrue);
      expect(groups.current, 0xaabb);
      expect(groups.length, 1);
      final partialDebug = groups.toString();
      expect(partialDebug, contains('remaining_group_count: 1'));
      for (final disclosed in ['204', '221', '0xcc', '0xdd']) {
        expect(partialDebug, isNot(contains(disclosed)));
      }
      expect(groups.moveNext(), isTrue);
      expect(groups.current, 0xccdd);
      expect(groups.moveNext(), isFalse);
      expect(groups.moveNext(), isFalse);
      expect(groups.length, 0);
    });

    test('rejects malformed vectors and applies the count limit', () {
      expect(_fails(Uint8List(0), 4), const MissingListLength());
      expect(_fails(Uint8List.fromList([0]), 4), const MissingListLength());
      expect(_fails(Uint8List.fromList([0, 0]), 4), const EmptyList());
      expect(_fails(Uint8List.fromList([0, 3, 0x00, 0x1d, 0x00]), 4),
          const OddListLength());
      expect(_fails(Uint8List.fromList([0, 4, 0x00, 0x1d]), 4),
          const ListLengthMismatch());
      expect(_fails(Uint8List.fromList([0, 2, 0x00, 0x1d, 0]), 4),
          const ListLengthMismatch());
      expect(_fails(Uint8List.fromList([0, 4, 0x00, 0x1d, 0x00, 0x17]), 1),
          const TooManyGroups());
    });

    test('validates limits and retains repeated preferences for policy', () {
      expect(() => NamedGroupListLimits(0), throwsA(const InvalidLimit()));
      expect(() => NamedGroupListLimits(maxNamedGroupCount + 1),
          throwsA(const InvalidLimit()));
      expect(NamedGroupListLimits(maxNamedGroupCount).maxGroupCount,
          maxNamedGroupCount);

      final encoded = Uint8List.fromList([0, 4, 0x00, 0x1d, 0x00, 0x1d]);
      final list = decodeSupportedGroups(encoded, _limits(2));
      expect(_collect(list), [0x001d, 0x001d]);
    });

    test('list diagnostics do not disclose identifiers or input bytes', () {
      final encoded = Uint8List.fromList([0, 2, 0xaa, 0xbb]);
      final list = decodeSupportedGroups(encoded, _limits(1));
      final debug = list.toString();

      expect(debug, contains('group_count: 1'));
      expect(debug, contains('[OPAQUE]'));
      expect(debug, isNot(contains('43707')));
      expect(debug, isNot(contains('170')));
      expect(debug, isNot(contains('187')));
      expect(debug, isNot(contains('0xaa')));
      expect(debug, isNot(contains('0xbb')));
    });

    test('errors have stable payload-free messages', () {
      final cases = <NamedGroupListError, String>{
        const InvalidLimit(): 'invalid TLS named-group list limit',
        const MissingListLength(): 'missing TLS named-group list length',
        const EmptyList(): 'empty TLS named-group list',
        const OddListLength(): 'odd TLS named-group list length',
        const ListLengthMismatch(): 'TLS named-group list length mismatch',
        const TooManyGroups(): 'TLS named-group list exceeds the caller limit',
      };
      cases.forEach((error, message) {
        expect(error.toString(), message);
      });
    });
  });

  group('errors', () {
    test('equality and hash codes follow the variant', () {
      const all = [
        InvalidLimit(),
        MissingListLength(),
        EmptyList(),
        OddListLength(),
        ListLengthMismatch(),
        TooManyGroups(),
      ];
      for (var i = 0; i < all.length; i++) {
        for (var j = 0; j < all.length; j++) {
          expect(all[i] == all[j], i == j);
        }
        expect(all[i].hashCode, all[i].hashCode);
      }
      expect(const InvalidLimit() == 'x', isFalse);
      expect(const MissingListLength() == 'x', isFalse);
      expect(const EmptyList() == 'x', isFalse);
      expect(const OddListLength() == 'x', isFalse);
      expect(const ListLengthMismatch() == 'x', isFalse);
      expect(const TooManyGroups() == 'x', isFalse);
      expect(
          {
            const InvalidLimit().hashCode,
            const MissingListLength().hashCode,
            const EmptyList().hashCode,
            const OddListLength().hashCode,
            const ListLengthMismatch().hashCode,
            const TooManyGroups().hashCode,
          }.length,
          6);
    });
  });

  group('limits values', () {
    test('compare and render the ceiling', () {
      final a = NamedGroupListLimits(8);
      final b = NamedGroupListLimits(8);
      expect(a, b);
      expect(a.hashCode, b.hashCode);
      expect(a, isNot(NamedGroupListLimits(9)));
      expect(a == 'x', isFalse);
      expect(a.toString(), 'NamedGroupListLimits { max_group_count: 8 }');
    });
  });

  group('exact renderings', () {
    test('value and iterator shapes match the reference Debug', () {
      final encoded = Uint8List.fromList([0, 4, 0x00, 0x1d, 0x00, 0x17]);
      final list = decodeSupportedGroups(encoded, _limits(2));
      expect(list.toString(),
          'NamedGroupList { group_count: 2, extension_data: "[OPAQUE]", .. }');
      final iter = list.iter();
      expect(iter.toString(),
          'NamedGroupIter { remaining_group_count: 2, remaining: "[OPAQUE]", .. }');
      expect(iter.moveNext(), isTrue);
      expect(iter.toString(),
          'NamedGroupIter { remaining_group_count: 1, remaining: "[OPAQUE]", .. }');
    });

    test('constants carry the IANA and RFC values', () {
      expect(supportedGroupsExtensionType, 10);
      expect(maxNamedGroupCount, 32767);
    });
  });
}
