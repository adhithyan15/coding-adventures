/// Mirror tests for `coding_adventures_tls13_signature_scheme_list`:
/// every reference test transcribed, plus equality and exact
/// rendering coverage for each error, the limits value, and both
/// `Debug` shapes.
library;

import 'dart:typed_data';

import 'package:coding_adventures_tls13_signature_scheme_list/tls13_signature_scheme_list.dart';
import 'package:test/test.dart';

SignatureSchemeListLimits _limits(int max) => SignatureSchemeListLimits(max);

List<int> _collect(SignatureSchemeList list) {
  final out = <int>[];
  final schemes = list.iter();
  while (schemes.moveNext()) {
    out.add(schemes.current);
  }
  return out;
}

SignatureSchemeListError _fails(Uint8List data, int max) {
  try {
    decodeSignatureSchemeList(data, _limits(max));
  } on SignatureSchemeListError catch (e) {
    return e;
  }
  fail('expected SignatureSchemeListError');
}

void main() {
  group('reference mirrors', () {
    test('decodes known, unknown, and private-use identifiers in order', () {
      final encoded = Uint8List.fromList(
          [0, 8, 0x08, 0x04, 0x7a, 0x7a, 0xfe, 0x00, 0x08, 0x07]);
      final list = decodeSignatureSchemeList(encoded, _limits(8));

      expect(list.extensionData, encoded);
      expect(identical(list.extensionData, encoded), isTrue);
      expect(list.length, 4);
      expect(list.isEmpty, isFalse);
      expect(list.get(0), 0x0804);
      expect(list.get(1), 0x7a7a);
      expect(list.get(2), 0xfe00);
      expect(list.get(3), 0x0807);
      expect(list.get(4), isNull);
      expect(list.contains(0x7a7a), isTrue);
      expect(list.contains(0x0805), isFalse);
      expect(_collect(list), [0x0804, 0x7a7a, 0xfe00, 0x0807]);
    });

    test('iterator is exact size and fused', () {
      final encoded = Uint8List.fromList([0, 4, 0x08, 0x04, 0x08, 0x05]);
      final list = decodeSignatureSchemeList(encoded, _limits(2));
      final schemes = list.iter();

      expect(schemes.length, 2);
      expect(schemes.moveNext(), isTrue);
      expect(schemes.current, 0x0804);
      expect(schemes.length, 1);
      expect(schemes.moveNext(), isTrue);
      expect(schemes.current, 0x0805);
      expect(schemes.moveNext(), isFalse);
      expect(schemes.moveNext(), isFalse);
      expect(schemes.length, 0);
    });

    test('rejects malformed vectors and applies the count limit', () {
      expect(_fails(Uint8List(0), 4), const MissingListLength());
      expect(_fails(Uint8List.fromList([0]), 4), const MissingListLength());
      expect(_fails(Uint8List.fromList([0, 0]), 4), const EmptyList());
      expect(_fails(Uint8List.fromList([0, 3, 0x08, 0x04, 0x08]), 4),
          const OddListLength());
      expect(_fails(Uint8List.fromList([0, 4, 0x08, 0x04]), 4),
          const ListLengthMismatch());
      expect(_fails(Uint8List.fromList([0, 2, 0x08, 0x04, 0]), 4),
          const ListLengthMismatch());
      expect(_fails(Uint8List.fromList([0, 4, 0x08, 0x04, 0x08, 0x05]), 1),
          const TooManySchemes());
    });

    test('validates limits and retains repeated preferences for policy', () {
      expect(() => SignatureSchemeListLimits(0), throwsA(const InvalidLimit()));
      expect(() => SignatureSchemeListLimits(maxSignatureSchemeCount + 1),
          throwsA(const InvalidLimit()));
      expect(SignatureSchemeListLimits(maxSignatureSchemeCount).maxSchemeCount,
          maxSignatureSchemeCount);

      final encoded = Uint8List.fromList([0, 4, 0x08, 0x04, 0x08, 0x04]);
      final list = decodeSignatureSchemeList(encoded, _limits(2));
      expect(_collect(list), [0x0804, 0x0804]);
    });

    test('diagnostics do not disclose identifiers or input bytes', () {
      final encoded = Uint8List.fromList([0, 4, 0xaa, 0xbb, 0xcc, 0xdd]);
      final list = decodeSignatureSchemeList(encoded, _limits(2));
      final debug = list.toString();

      expect(debug, contains('scheme_count: 2'));
      expect(debug, contains('[OPAQUE]'));
      expect(debug, isNot(contains('43690')));
      expect(debug, isNot(contains('48042')));
      expect(debug, isNot(contains('52445')));
      expect(debug, isNot(contains('0xaa')));
      expect(debug, isNot(contains('0xbb')));

      final iter = list.iter();
      final freshDebug = iter.toString();
      expect(freshDebug, contains('remaining_scheme_count: 2'));
      expect(freshDebug, contains('[OPAQUE]'));
      expect(freshDebug, isNot(contains('170')));
      expect(freshDebug, isNot(contains('187')));
      expect(freshDebug, isNot(contains('204')));
      expect(freshDebug, isNot(contains('221')));
      expect(freshDebug, isNot(contains('0xaa')));
      expect(iter.moveNext(), isTrue);
      expect(iter.current, 0xaabb);

      final partialDebug = iter.toString();
      expect(partialDebug, contains('remaining_scheme_count: 1'));
      expect(partialDebug, contains('[OPAQUE]'));
      expect(partialDebug, isNot(contains('204')));
      expect(partialDebug, isNot(contains('221')));
      expect(partialDebug, isNot(contains('0xcc')));
      expect(partialDebug, isNot(contains('0xdd')));
    });

    test('errors have stable payload-free messages', () {
      final cases = <SignatureSchemeListError, String>{
        const InvalidLimit(): 'invalid TLS signature-scheme list limit',
        const MissingListLength(): 'missing TLS signature-scheme list length',
        const EmptyList(): 'empty TLS signature-scheme list',
        const OddListLength(): 'odd TLS signature-scheme list length',
        const ListLengthMismatch(): 'TLS signature-scheme list length mismatch',
        const TooManySchemes():
            'TLS signature-scheme list exceeds the caller limit',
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
        TooManySchemes(),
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
      expect(const TooManySchemes() == 'x', isFalse);
      expect(
          {
            const InvalidLimit().hashCode,
            const MissingListLength().hashCode,
            const EmptyList().hashCode,
            const OddListLength().hashCode,
            const ListLengthMismatch().hashCode,
            const TooManySchemes().hashCode,
          }.length,
          6);
    });
  });

  group('limits values', () {
    test('compare and render the ceiling', () {
      final a = SignatureSchemeListLimits(8);
      final b = SignatureSchemeListLimits(8);
      expect(a, b);
      expect(a.hashCode, b.hashCode);
      expect(a, isNot(SignatureSchemeListLimits(9)));
      expect(a == 'x', isFalse);
      expect(a.toString(), 'SignatureSchemeListLimits { max_scheme_count: 8 }');
    });
  });

  group('exact renderings', () {
    test('value and iterator shapes match the reference Debug', () {
      final encoded = Uint8List.fromList([0, 4, 0x08, 0x04, 0x08, 0x05]);
      final list = decodeSignatureSchemeList(encoded, _limits(2));
      expect(list.toString(),
          'SignatureSchemeList { scheme_count: 2, extension_data: "[OPAQUE]", .. }');
      final iter = list.iter();
      expect(iter.toString(),
          'SignatureSchemeIter { remaining_scheme_count: 2, remaining: "[OPAQUE]", .. }');
      expect(iter.moveNext(), isTrue);
      expect(iter.toString(),
          'SignatureSchemeIter { remaining_scheme_count: 1, remaining: "[OPAQUE]", .. }');
    });

    test('constants carry the IANA and RFC values', () {
      expect(signatureAlgorithmsExtensionType, 13);
      expect(signatureAlgorithmsCertExtensionType, 50);
      expect(maxSignatureSchemeCount, 32767);
    });
  });
}
