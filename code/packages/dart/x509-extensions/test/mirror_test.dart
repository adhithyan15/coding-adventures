/// Mirror tests for `coding_adventures_x509_extensions`: every
/// reference test transcribed, plus rendering and equality
/// coverage for each kind, the error wrapper, and the value
/// (including its depth-sensitive equality).
library;

import 'dart:typed_data';

import 'package:coding_adventures_der_asn1/der_asn1.dart';
import 'package:coding_adventures_der_tlv/der_tlv.dart' show DerErrorKind;
import 'package:coding_adventures_x509_extension/x509_extension.dart';
import 'package:coding_adventures_x509_extensions/x509_extensions.dart';
import 'package:test/test.dart';

Uint8List _derLength(int length) {
  if (length < 128) {
    return Uint8List.fromList([length]);
  }
  final significant = <int>[];
  var n = length;
  while (n > 0) {
    significant.insert(0, n & 0xff);
    n >>= 8;
  }
  return Uint8List.fromList([0x80 | significant.length, ...significant]);
}

Uint8List _element(int tag, List<int> value) =>
    Uint8List.fromList([tag, ..._derLength(value.length), ...value]);

Uint8List _extension(int lastArc, bool critical, List<int> value) {
  final fields = <int>[
    ..._element(0x06, [0x55, 0x1d, lastArc])
  ];
  if (critical) {
    fields.addAll([0x01, 0x01, 0xff]);
  }
  fields.addAll(_element(0x04, value));
  return _element(0x30, fields);
}

Uint8List _extensions(List<Uint8List> values) =>
    _element(0x30, [for (final v in values) ...v]);

X509Extensions _decode(Uint8List encoded) {
  final decoder = Asn1Decoder();
  final root = decoder.decodeExact(encoded);
  return decodeX509Extensions(decoder, root);
}

X509ExtensionsError _fails(Uint8List encoded) {
  try {
    _decode(encoded);
  } on X509ExtensionsError catch (e) {
    return e;
  }
  fail('expected X509ExtensionsError');
}

List<int> _arcs(X509ExtensionValue value) =>
    [for (final arc in value.extensionId.arcs) arc.toInt()];

void main() {
  group('reference mirrors', () {
    test('decodes non-empty extensions in wire order', () {
      final encoded = _extensions([
        _extension(15, true, [0x03, 0x02, 0x05, 0xa0]),
        _extension(17, false, [0x30, 0x00]),
      ]);
      final decoded = _decode(encoded);
      expect(decoded.length, 2);
      expect(decoded.isEmpty, isFalse);

      final values = decoded.iter().toList();
      expect(_arcs(values[0]), [2, 5, 29, 15]);
      expect(values[0].critical, isTrue);
      expect(values[0].extensionValue, [0x03, 0x02, 0x05, 0xa0]);
      expect(_arcs(values[1]), [2, 5, 29, 17]);
      expect(values[1].critical, isFalse);
      expect(values[1].extensionValue, [0x30, 0x00]);
      expect(decoded.get(2), isNull);
    });

    test('accepts exact capacity', () {
      final values = [
        for (var index = 0; index < maxX509Extensions; index++)
          _extension(index, false, [])
      ];
      final decoded = _decode(_extensions(values));
      expect(decoded.length, maxX509Extensions);
      expect(_arcs(decoded.get(maxX509Extensions - 1)!),
          [2, 5, 29, maxX509Extensions - 1]);
    });

    test('rejects empty sequence', () {
      final error = _fails(_extensions([]));
      expect(error.kind, const ExtensionsEmpty());
      expect(error.offset, 2);
    });

    test('root must be a constructed universal sequence', () {
      for (final encoded in [
        Uint8List.fromList([0x10, 0]),
        Uint8List.fromList([0x31, 0])
      ]) {
        expect(
            _fails(encoded).kind, const Structure(Asn1ErrorKind.unexpectedTag));
      }
    });

    test('rejects more than the fixed capacity', () {
      final values = [
        for (var index = 0; index <= maxX509Extensions; index++)
          _extension(index, false, [])
      ];
      final encoded = _extensions(values);
      final lastOffset = encoded.length - values.last.length;
      final error = _fails(encoded);
      expect(error.kind, const TooManyExtensions());
      expect(error.offset, lastOffset);
    });

    test('rejects duplicate extension identifiers', () {
      final first = _extension(17, false, [0x30, 0x00]);
      final second = _extension(17, true, [0x30, 0x01, 0x00]);
      final secondOffset = 2 + first.length;
      final error = _fails(_extensions([first, second]));
      expect(error.kind, const DuplicateExtensionId());
      expect(error.offset, secondOffset);
    });

    test('nested extension failures are translated to list offsets', () {
      final first = _extension(15, false, []);
      final invalid = _element(0x30, _element(0x05, []).toList());
      final invalidIdOffset = 2 + first.length + 2;
      final error = _fails(_extensions([first, invalid]));
      expect(
          error.kind,
          const InvalidExtension(
            X509ExtensionErrorKind.invalidExtensionId,
            Asn1ErrorKind.unexpectedTag,
          ));
      expect(error.offset, invalidIdOffset);
    });

    test('malformed child reports whole list offset', () {
      final first = _extension(15, false, []);
      final contents = [...first, 0x30, 0x02, 0x06];
      final encoded = _element(0x30, contents);
      final error = _fails(encoded);
      final kind = error.kind;
      expect(kind is Structure, isTrue);
      expect((kind as Structure).kind, Asn1ErrorKind.framing);
      expect(error.offset, encoded.length);
    });

    test('shared depth and element limits are enforced', () {
      final encoded = _extensions([_extension(17, false, [])]);

      X509ExtensionsError failsWith(Asn1Limits limits) {
        final decoder = Asn1Decoder(limits);
        final root = decoder.decodeExact(encoded);
        try {
          decodeX509Extensions(decoder, root);
        } on X509ExtensionsError catch (e) {
          return e;
        }
        fail('expected X509ExtensionsError');
      }

      final depthError = failsWith(Asn1Limits(maxDepth: 2));
      expect(
          depthError.kind,
          const InvalidExtension(
            X509ExtensionErrorKind.structure,
            Asn1ErrorKind.depthLimitExceeded,
          ));

      final elementError = failsWith(Asn1Limits(maxTotalElements: 3));
      expect(
          elementError.kind,
          const InvalidExtension(
            X509ExtensionErrorKind.structure,
            Asn1ErrorKind.elementLimitExceeded,
          ));
      expect(elementError.offset, 9);

      final outerError = failsWith(Asn1Limits(maxTotalElements: 1));
      expect(
          outerError.kind, const Structure(Asn1ErrorKind.elementLimitExceeded));
      expect(outerError.offset, 2);
    });

    test('errors are redacted', () {
      final encoded = _extensions([
        _extension(17, false, [0xde, 0xad]),
        _extension(17, false, []),
      ]);
      final error = _fails(encoded);
      expect(error.toString(), isNot(contains('dead')));
      expect(error.toString(), isNot(contains('551d11')));
      expect(error.toString(), contains('byte'));
    });
  });

  group('kinds', () {
    test('renderings carry the reference Display text', () {
      final cases = <X509ExtensionsErrorKind, String>{
        const Structure(Asn1ErrorKind.unexpectedTag):
            'X.509 extensions error Structure(UnexpectedTag) at byte 7',
        Structure(Asn1ErrorKind.framing, DerErrorKind.trailingData):
            'X.509 extensions error Structure(Framing(TrailingData)) at byte 7',
        // A framing kind without its companion renders bare.
        const Structure(Asn1ErrorKind.framing):
            'X.509 extensions error Structure(Framing) at byte 7',
        const ExtensionsEmpty(): 'X.509 extensions error Empty at byte 7',
        const TooManyExtensions():
            'X.509 extensions error TooManyExtensions at byte 7',
        const InvalidExtension(X509ExtensionErrorKind.missingExtensionId):
            'X.509 extensions error InvalidExtension(MissingExtensionId) '
                'at byte 7',
        const InvalidExtension(
          X509ExtensionErrorKind.invalidExtensionValue,
          Asn1ErrorKind.unexpectedTag,
        ): 'X.509 extensions error '
            'InvalidExtension(InvalidExtensionValue(UnexpectedTag)) at byte 7',
        const InvalidExtension(
          X509ExtensionErrorKind.structure,
          Asn1ErrorKind.framing,
          DerErrorKind.trailingData,
        ): 'X.509 extensions error '
            'InvalidExtension(Structure(Framing(TrailingData))) at byte 7',
        const DuplicateExtensionId():
            'X.509 extensions error DuplicateExtensionId at byte 7',
      };
      cases.forEach((kind, rendering) {
        expect(X509ExtensionsError(kind, 7).toString(), rendering);
      });
    });

    test('equality and hash codes follow the payload', () {
      expect(const Structure(Asn1ErrorKind.unexpectedTag),
          const Structure(Asn1ErrorKind.unexpectedTag));
      expect(const Structure(Asn1ErrorKind.unexpectedTag).hashCode,
          const Structure(Asn1ErrorKind.unexpectedTag).hashCode);
      expect(const Structure(Asn1ErrorKind.unexpectedTag),
          isNot(const Structure(Asn1ErrorKind.nonEmptyNull)));
      expect(
          Structure(Asn1ErrorKind.framing, DerErrorKind.trailingData),
          isNot(Structure(
              Asn1ErrorKind.framing, DerErrorKind.inputLimitExceeded)));
      expect(const ExtensionsEmpty(), const ExtensionsEmpty());
      expect(
          const ExtensionsEmpty().hashCode, const ExtensionsEmpty().hashCode);
      expect(const TooManyExtensions(), const TooManyExtensions());
      expect(const TooManyExtensions().hashCode,
          const TooManyExtensions().hashCode);
      expect(const InvalidExtension(X509ExtensionErrorKind.missingExtensionId),
          const InvalidExtension(X509ExtensionErrorKind.missingExtensionId));
      expect(
          const InvalidExtension(X509ExtensionErrorKind.missingExtensionId)
              .hashCode,
          const InvalidExtension(X509ExtensionErrorKind.missingExtensionId)
              .hashCode);
      expect(
          const InvalidExtension(X509ExtensionErrorKind.invalidExtensionId,
              Asn1ErrorKind.unexpectedTag),
          isNot(const InvalidExtension(
              X509ExtensionErrorKind.invalidExtensionId,
              Asn1ErrorKind.nonEmptyNull)));
      expect(
          const InvalidExtension(
            X509ExtensionErrorKind.structure,
            Asn1ErrorKind.framing,
            DerErrorKind.trailingData,
          ),
          isNot(const InvalidExtension(
            X509ExtensionErrorKind.structure,
            Asn1ErrorKind.framing,
            DerErrorKind.inputLimitExceeded,
          )));
      expect(const DuplicateExtensionId(), const DuplicateExtensionId());
      expect(const DuplicateExtensionId().hashCode,
          const DuplicateExtensionId().hashCode);
      expect(const ExtensionsEmpty(), isNot(const TooManyExtensions()));
      expect(const TooManyExtensions(), isNot(const ExtensionsEmpty()));
      expect(const DuplicateExtensionId(), isNot(const ExtensionsEmpty()));
      expect(const Structure(Asn1ErrorKind.unexpectedTag),
          isNot(const ExtensionsEmpty()));
      expect(const InvalidExtension(X509ExtensionErrorKind.missingExtensionId),
          isNot(const ExtensionsEmpty()));
      expect(
          const InvalidExtension(X509ExtensionErrorKind.missingExtensionId),
          isNot(const InvalidExtension(
            X509ExtensionErrorKind.invalidExtensionId,
            Asn1ErrorKind.unexpectedTag,
          )));
      expect(const ExtensionsEmpty(), isNot('x'));
      expect(
          X509ExtensionsError(const ExtensionsEmpty(), 2) ==
              X509ExtensionsError(const ExtensionsEmpty(), 2),
          isTrue);
      expect(X509ExtensionsError(const ExtensionsEmpty(), 2).hashCode,
          X509ExtensionsError(const ExtensionsEmpty(), 2).hashCode);
      expect(
          X509ExtensionsError(const ExtensionsEmpty(), 2) ==
              X509ExtensionsError(const ExtensionsEmpty(), 3),
          isFalse);
      expect(
          X509ExtensionsError(const ExtensionsEmpty(), 2) ==
              X509ExtensionsError(const TooManyExtensions(), 2),
          isFalse);
      expect(X509ExtensionsError(const ExtensionsEmpty(), 2) == 'x', isFalse);
    });
  });

  group('values', () {
    test('equality follows entries and depths', () {
      final encoded = _extensions([
        _extension(15, true, [0x03, 0x02, 0x05, 0xa0]),
        _extension(17, false, [0x30, 0x00]),
      ]);
      final first = _decode(encoded);
      final second = _decode(encoded);
      expect(first, second);
      expect(first.hashCode, second.hashCode);
      expect(first.get(-1), isNull);
      expect(first.get(2), isNull);

      final shorter = _decode(_extensions([_extension(15, true, [])]));
      expect(first, isNot(shorter));

      final different = _decode(_extensions([
        _extension(15, true, [0x03, 0x02, 0x05, 0xa0]),
        _extension(17, true, [0x30, 0x00]),
      ]));
      expect(first, isNot(different));

      final differentId = _decode(_extensions([
        _extension(15, true, [0x03, 0x02, 0x05, 0xa0]),
        _extension(18, false, [0x30, 0x00]),
      ]));
      expect(first, isNot(differentId));

      final differentValue = _decode(_extensions([
        _extension(15, true, [0x03, 0x02, 0x05, 0xa0]),
        _extension(17, false, [0x30, 0x01]),
      ]));
      expect(first, isNot(differentValue));

      final differentValueLength = _decode(_extensions([
        _extension(15, true, [0x03, 0x02, 0x05, 0xa0]),
        _extension(17, false, [0x30, 0x00, 0x00]),
      ]));
      expect(first, isNot(differentValueLength));

      // Same bytes at a deeper nesting level carry a different
      // value-element depth, so the reference's derived equality
      // (which includes `Asn1ContainerContext { depth }`)
      // distinguishes them.
      final outer = _element(0x30, encoded.toList());
      final outerDecoder = Asn1Decoder();
      final outerRoot = outerDecoder.decodeExact(outer);
      final nested = decodeX509Extensions(
          outerDecoder, outerDecoder.sequence(outerRoot).read(outerDecoder)!);
      expect(nested.length, 2);
      expect(first, isNot(nested));

      expect(first == 'x', isFalse);
    });
  });
}
