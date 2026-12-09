/// Mirror tests for `coding_adventures_tls13_alpn`: every
/// reference test transcribed, plus equality and exact
/// rendering coverage for each error and value.
library;

import 'dart:typed_data';

import 'package:coding_adventures_tls13_alpn/tls13_alpn.dart';
import 'package:test/test.dart';

Uint8List _bytes(List<int> values) => Uint8List.fromList(values);

void main() {
  group('reference mirrors', () {
    test('rfc protocol ids round trip in preference order', () {
      final protocols = [_bytes('h2'.codeUnits), _bytes('http/1.1'.codeUnits)];
      final offer = ClientAlpnOffer(protocols);
      final output = Uint8List.fromList(List.filled(16, 0xa5));

      expect(alpnExtensionType, 16);
      expect(offer.length, 2);
      expect(offer.isEmpty, isFalse);
      expect(offer.get(0), [0x68, 0x32]);
      expect(offer.get(1), 'http/1.1'.codeUnits);
      expect(offer.get(2), isNull);
      expect(offer.encodedLength, 14);
      expect(offer.encode(output), 14);
      expect(output.sublist(0, 14),
          [0, 12, 2, 0x68, 0x32, 8, ...'http/1.1'.codeUnits]);
      expect(output.sublist(14), [0xa5, 0xa5]);

      final decoded = DecodedAlpnProtocolList.decode(output.sublist(0, 14), 2);
      expect(decoded.length, 2);
      expect(decoded.isEmpty, isFalse);
      expect(decoded.get(0), [0x68, 0x32]);
      expect(decoded.get(1), 'http/1.1'.codeUnits);
      expect(decoded.get(2), isNull);
      expect([
        for (final protocol in _iter(decoded)) protocol.toList()
      ], [
        [0x68, 0x32],
        'http/1.1'.codeUnits
      ]);
    });

    test('protocol names are opaque bytes', () {
      final first = _bytes([0x00, 0xff, 0x80]);
      final second = _bytes([0x01]);
      final offer = ClientAlpnOffer([first, second]);
      final encoded = Uint8List(8);

      final length = offer.encode(encoded);
      final decoded = DecodedAlpnProtocolList.decode(
          Uint8List.sublistView(encoded, 0, length), 2);

      expect([
        for (final protocol in _iter(decoded)) protocol.toList()
      ], [
        [0x00, 0xff, 0x80],
        [0x01]
      ]);
    });

    test('client offer rejects invalid names duplicates and counts', () {
      expect(() => ClientAlpnOffer([]), throwsA(const EmptyProtocolList()));

      expect(() => ClientAlpnOffer([Uint8List(0)]),
          throwsA(const EmptyProtocolName()));

      final long = Uint8List(maxAlpnProtocolNameLength + 1);
      expect(
          () => ClientAlpnOffer([long]), throwsA(const ProtocolNameTooLong()));

      expect(
          () =>
              ClientAlpnOffer([_bytes('h2'.codeUnits), _bytes('h2'.codeUnits)]),
          throwsA(const DuplicateProtocol()));

      final tooMany = [
        for (var value = 0; value <= maxAlpnProtocolCount; value++)
          _bytes([value])
      ];
      expect(() => ClientAlpnOffer(tooMany), throwsA(const TooManyProtocols()));
    });

    test('client encoding checks capacity before writing', () {
      final offer = ClientAlpnOffer([_bytes('http/1.1'.codeUnits)]);
      final output = Uint8List.fromList(List.filled(10, 0xa5));

      expect(offer.encodedLength, 11);
      expect(() => offer.encode(output), throwsA(const OutputTooSmall()));
      expect(output, List.filled(10, 0xa5));
    });

    test('decoder enforces exact framing and caller work bound', () {
      Uint8List wire(List<int> values) => _bytes(values);

      expect(
          () => DecodedAlpnProtocolList.decode(wire([0, 3, 2, 0x68, 0x32]), 0),
          throwsA(const InvalidProtocolCountLimit()));
      expect(
          () => DecodedAlpnProtocolList.decode(
              wire([0, 3, 2, 0x68, 0x32]), maxAlpnProtocolCount + 1),
          throwsA(const InvalidProtocolCountLimit()));
      expect(() => DecodedAlpnProtocolList.decode(_bytes([]), 1),
          throwsA(const MalformedProtocolList()));
      expect(() => DecodedAlpnProtocolList.decode(_bytes([0]), 1),
          throwsA(const MalformedProtocolList()));
      expect(() => DecodedAlpnProtocolList.decode(wire([0, 2, 1, 0x61, 0]), 2),
          throwsA(const MalformedProtocolList()));
      expect(() => DecodedAlpnProtocolList.decode(wire([0, 0]), 1),
          throwsA(const EmptyProtocolList()));
      expect(() => DecodedAlpnProtocolList.decode(wire([0, 1, 0]), 1),
          throwsA(const EmptyProtocolName()));
      expect(() => DecodedAlpnProtocolList.decode(wire([0, 2, 2, 0x61]), 1),
          throwsA(const MalformedProtocolList()));
      expect(
          () => DecodedAlpnProtocolList.decode(
              wire([0, 6, 1, 0x61, 1, 0x62, 1, 0x63]), 2),
          throwsA(const TooManyProtocols()));
      expect(
          () =>
              DecodedAlpnProtocolList.decode(wire([0, 4, 1, 0x61, 1, 0x61]), 2),
          throwsA(const DuplicateProtocol()));

      final oversized = Uint8List(maxAlpnExtensionDataLength + 1);
      expect(() => DecodedAlpnProtocolList.decode(oversized, 1),
          throwsA(const ExtensionDataTooLong()));
    });

    test('server selection must be exactly one offered protocol', () {
      final offer = ClientAlpnOffer(
          [_bytes('h2'.codeUnits), _bytes('http/1.1'.codeUnits)]);

      final selected =
          offer.validateServerSelection(_bytes([0, 3, 2, 0x68, 0x32]));
      expect(selected.asBytes, [0x68, 0x32]);

      expect(
          () => offer.validateServerSelection(
              _bytes([0, 9, 8, ...'http/1.0'.codeUnits])),
          throwsA(const UnofferedServerSelection()));
      expect(
          () => offer.validateServerSelection(
              _bytes([0, 12, 2, 0x68, 0x32, 8, ...'http/1.1'.codeUnits])),
          throwsA(const MalformedServerSelection()));
      expect(() => offer.validateServerSelection(_bytes([0, 0])),
          throwsA(const MalformedServerSelection()));
      expect(() => offer.validateServerSelection(_bytes([0, 3, 0, 0x68, 0x32])),
          throwsA(const MalformedServerSelection()));
    });

    test('package maximum count and name length round trip', () {
      final storage = [
        for (var index = 0; index < maxAlpnProtocolCount; index++)
          Uint8List.fromList(List.filled(maxAlpnProtocolNameLength, index))
      ];
      final offer = ClientAlpnOffer(storage);
      final encoded = Uint8List(offer.encodedLength);
      offer.encode(encoded);
      final decoded =
          DecodedAlpnProtocolList.decode(encoded, maxAlpnProtocolCount);

      expect(decoded.length, maxAlpnProtocolCount);
      expect(decoded.get(0), storage[0]);
      expect(decoded.get(maxAlpnProtocolCount - 1),
          storage[maxAlpnProtocolCount - 1]);
    });

    test('diagnostics do not expose protocol bytes or sizes', () {
      final offer = ClientAlpnOffer([_bytes('sensitive-protocol'.codeUnits)]);
      final decoded =
          DecodedAlpnProtocolList.decode(_bytes([0, 3, 2, 0x68, 0x32]), 1);
      final selection = offer.validateServerSelection(
          _bytes([0, 19, 18, ...'sensitive-protocol'.codeUnits]));

      expect(offer.toString(), isNot(contains('sensitive-protocol')));
      expect(decoded.toString(), isNot(contains('h2')));
      expect(decoded.iter().toString(), 'AlpnProtocolIter');
      expect(selection.toString(), isNot(contains('sensitive-protocol')));
      for (final error in [
        const InvalidProtocolCountLimit(),
        const EmptyProtocolList(),
        const TooManyProtocols(),
        const EmptyProtocolName(),
        const ProtocolNameTooLong(),
        const DuplicateProtocol(),
        const ExtensionDataTooLong(),
        const MalformedProtocolList(),
        const OutputTooSmall(),
        const MalformedServerSelection(),
        const UnofferedServerSelection(),
      ]) {
        expect(error.toString(), isNot(contains('sensitive')));
      }
    });
  });

  group('errors', () {
    test('messages carry the reference Display text', () {
      final cases = <AlpnError, String>{
        const InvalidProtocolCountLimit(): 'invalid ALPN protocol-count limit',
        const EmptyProtocolList(): 'empty ALPN protocol list',
        const TooManyProtocols(): 'ALPN protocol list exceeds its count limit',
        const EmptyProtocolName(): 'empty ALPN protocol name',
        const ProtocolNameTooLong(): 'ALPN protocol name exceeds 255 bytes',
        const DuplicateProtocol(): 'duplicate ALPN protocol name',
        const ExtensionDataTooLong():
            'ALPN extension data exceeds the TLS limit',
        const MalformedProtocolList(): 'malformed ALPN protocol list',
        const OutputTooSmall():
            'output is too small for the ALPN protocol list',
        const MalformedServerSelection(): 'malformed ALPN server selection',
        const UnofferedServerSelection():
            'server selected an unoffered ALPN protocol',
      };
      cases.forEach((error, message) {
        expect(error.toString(), message);
      });
    });

    test('equality and hash codes follow the variant', () {
      const all = [
        InvalidProtocolCountLimit(),
        EmptyProtocolList(),
        TooManyProtocols(),
        EmptyProtocolName(),
        ProtocolNameTooLong(),
        DuplicateProtocol(),
        ExtensionDataTooLong(),
        MalformedProtocolList(),
        OutputTooSmall(),
        MalformedServerSelection(),
        UnofferedServerSelection(),
      ];
      for (var i = 0; i < all.length; i++) {
        for (var j = 0; j < all.length; j++) {
          expect(all[i] == all[j], i == j);
        }
        expect(all[i].hashCode, all[i].hashCode);
      }
      for (final error in all) {
        expect(error == 'x', isFalse);
      }
      expect({for (final error in all) error.hashCode}.length, 11);
    });
  });

  group('values', () {
    test('renderings match the reference Debug shapes', () {
      final offer = ClientAlpnOffer([_bytes('h2'.codeUnits)]);
      expect(offer.toString(), 'ClientAlpnOffer { protocol_count: 1, .. }');
      final decoded =
          DecodedAlpnProtocolList.decode(_bytes([0, 3, 2, 0x68, 0x32]), 1);
      expect(decoded.toString(),
          'DecodedAlpnProtocolList { protocol_count: 1, .. }');
      final selection =
          offer.validateServerSelection(_bytes([0, 3, 2, 0x68, 0x32]));
      expect(selection.toString(), 'SelectedAlpnProtocol');
    });

    test('values compare by borrowed bytes', () {
      final offer = ClientAlpnOffer([_bytes('h2'.codeUnits)]);
      expect(offer, ClientAlpnOffer([_bytes('h2'.codeUnits)]));
      expect(
          offer.hashCode, ClientAlpnOffer([_bytes('h2'.codeUnits)]).hashCode);
      expect(offer, isNot(ClientAlpnOffer([_bytes('h3'.codeUnits)])));
      expect(
          offer,
          isNot(ClientAlpnOffer(
              [_bytes('h2'.codeUnits), _bytes('h3'.codeUnits)])));
      expect(offer == 'x', isFalse);

      final decoded =
          DecodedAlpnProtocolList.decode(_bytes([0, 3, 2, 0x68, 0x32]), 1);
      expect(decoded,
          DecodedAlpnProtocolList.decode(_bytes([0, 3, 2, 0x68, 0x32]), 2));
      expect(
          decoded.hashCode,
          DecodedAlpnProtocolList.decode(_bytes([0, 3, 2, 0x68, 0x32]), 1)
              .hashCode);
      expect(
          decoded,
          isNot(DecodedAlpnProtocolList.decode(
              _bytes([0, 3, 2, 0x68, 0x33]), 1)));
      expect(decoded == 'x', isFalse);

      final selection =
          offer.validateServerSelection(_bytes([0, 3, 2, 0x68, 0x32]));
      expect(selection,
          offer.validateServerSelection(_bytes([0, 3, 2, 0x68, 0x32])));
      expect(
          selection.hashCode,
          offer
              .validateServerSelection(_bytes([0, 3, 2, 0x68, 0x32]))
              .hashCode);
      expect(selection == 'x', isFalse);
    });

    test('constants carry the protocol values', () {
      expect(alpnExtensionType, 16);
      expect(maxAlpnProtocolNameLength, 255);
      expect(maxAlpnProtocolCount, 64);
      expect(maxAlpnExtensionDataLength, 65535);
    });
  });
}

Iterable<Uint8List> _iter(DecodedAlpnProtocolList list) sync* {
  final protocols = list.iter();
  while (protocols.moveNext()) {
    yield protocols.current;
  }
}
