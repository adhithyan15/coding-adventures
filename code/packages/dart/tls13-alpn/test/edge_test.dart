/// Edge tests for `coding_adventures_tls13_alpn`: negative
/// ceilings and indices, iterator contract edges, borrow
/// backing, boundary lengths, and selection edges.
library;

import 'dart:typed_data';

import 'package:coding_adventures_tls13_alpn/tls13_alpn.dart';
import 'package:test/test.dart';

Uint8List _bytes(List<int> values) => Uint8List.fromList(values);

void main() {
  group('ceilings', () {
    test('negative ceilings join the invalid-limit channel', () {
      for (final max in [-1, -64, -9223372036854775808]) {
        expect(
            () => DecodedAlpnProtocolList.decode(
                _bytes([0, 3, 2, 0x68, 0x32]), max),
            throwsA(const InvalidProtocolCountLimit()));
      }
    });

    test('ceiling 1 accepts exactly one protocol', () {
      final one =
          DecodedAlpnProtocolList.decode(_bytes([0, 3, 2, 0x68, 0x32]), 1);
      expect(one.length, 1);
      expect(
          () => DecodedAlpnProtocolList.decode(
              _bytes([0, 6, 2, 0x68, 0x32, 2, 0x68, 0x33]), 1),
          throwsA(const TooManyProtocols()));
    });
  });

  group('indexed access', () {
    test('out-of-domain indices miss without throwing', () {
      final offer = ClientAlpnOffer([_bytes('h2'.codeUnits)]);
      expect(offer.get(-1), isNull);
      expect(offer.get(1), isNull);
      expect(offer.get(64), isNull);
      expect(offer.contains(_bytes('h3'.codeUnits)), isFalse);

      final decoded =
          DecodedAlpnProtocolList.decode(_bytes([0, 3, 2, 0x68, 0x32]), 1);
      expect(decoded.get(-1), isNull);
      expect(decoded.get(1), isNull);
      expect(decoded.get(9223372036854775807), isNull);
    });
  });

  group('iterator contract', () {
    test('current without a yielded element throws StateError', () {
      final decoded =
          DecodedAlpnProtocolList.decode(_bytes([0, 3, 2, 0x68, 0x32]), 1);
      final protocols = decoded.iter();
      expect(() => protocols.current, throwsStateError);
      expect(protocols.moveNext(), isTrue);
      expect(protocols.current, [0x68, 0x32]);
      expect(protocols.moveNext(), isFalse);
      expect(() => protocols.current, throwsStateError);
      expect(protocols.moveNext(), isFalse);
    });

    test('iterators are independent', () {
      final decoded = DecodedAlpnProtocolList.decode(
          _bytes([0, 6, 2, 0x68, 0x32, 2, 0x68, 0x33]), 2);
      final first = decoded.iter();
      final second = decoded.iter();
      expect(first.moveNext(), isTrue);
      expect(first.current, [0x68, 0x32]);
      expect(second.moveNext(), isTrue);
      expect(second.current, [0x68, 0x32]);
      expect(first.moveNext(), isTrue);
      expect(first.current, [0x68, 0x33]);
    });
  });

  group('borrowing', () {
    test('offers borrow the caller protocol bytes', () {
      final protocol = _bytes('h2'.codeUnits);
      final offer = ClientAlpnOffer([protocol]);
      // Mutation visibility pins the borrow (Dart has no
      // immutable byte views, so the reference's shared borrow
      // maps to a shared mutable array).
      protocol[1] = 0x33;
      expect(offer.get(0), [0x68, 0x33]);
      expect(offer.contains(_bytes([0x68, 0x33])), isTrue);
    });

    test('offers copy the caller list structure', () {
      final protocols = [_bytes('h2'.codeUnits)];
      final offer = ClientAlpnOffer(protocols);
      protocols.add(_bytes('h3'.codeUnits));
      expect(offer.length, 1);
    });

    test('decoded bytes view the input buffer', () {
      final encoded = _bytes([0, 3, 2, 0x68, 0x32]);
      final decoded = DecodedAlpnProtocolList.decode(encoded, 1);
      encoded[4] = 0x33;
      expect(decoded.get(0), [0x68, 0x33]);
    });
  });

  group('lengths', () {
    test('255 byte names round trip at the boundary', () {
      final name = Uint8List.fromList(List.filled(255, 0x41));
      final offer = ClientAlpnOffer([name]);
      final output = Uint8List(offer.encodedLength);
      expect(offer.encode(output), 258);
      final decoded = DecodedAlpnProtocolList.decode(output, 1);
      expect(decoded.get(0), name);
    });

    test('exact size output leaves no slack', () {
      final offer = ClientAlpnOffer([_bytes('h2'.codeUnits)]);
      final output = Uint8List(offer.encodedLength);
      expect(offer.encode(output), 5);
      expect(output, [0, 3, 2, 0x68, 0x32]);
    });
  });

  group('selection', () {
    test('distinct selections compare unequal', () {
      final offer =
          ClientAlpnOffer([_bytes('h2'.codeUnits), _bytes('h3'.codeUnits)]);
      final first =
          offer.validateServerSelection(_bytes([0, 3, 2, 0x68, 0x32]));
      final second =
          offer.validateServerSelection(_bytes([0, 3, 2, 0x68, 0x33]));
      expect(first, isNot(second));
      expect(first.asBytes, [0x68, 0x32]);
    });

    test('opaque server bytes validate against opaque offers', () {
      final offer = ClientAlpnOffer([
        _bytes([0x00, 0xff])
      ]);
      final selection =
          offer.validateServerSelection(_bytes([0, 3, 2, 0x00, 0xff]));
      expect(selection.asBytes, [0x00, 0xff]);
    });
  });
}
