/// Edge tests: exact diagnostics, value semantics, UTF-8/BOM
/// edges, literal edges, and framing edges.
library;

import 'dart:typed_data';

import 'package:coding_adventures_tls13_server_name/tls13_server_name.dart';
import 'package:test/test.dart';

Uint8List _bytes(List<int> values) => Uint8List.fromList(values);

Uint8List _framed(List<int> nameBytes) => _bytes([
      ...[(nameBytes.length + 3) >> 8, (nameBytes.length + 3) & 0xff],
      0x00,
      ...[(nameBytes.length >> 8) & 0xff, nameBytes.length & 0xff],
      ...nameBytes,
    ]);

void main() {
  test('error_message_text', () {
    expect(const InvalidDnsName(InvalidDnsNameKind.empty).toString(),
        'invalid TLS server DNS name');
    expect(const MalformedClientExtension().toString(),
        'malformed TLS client server-name extension');
    expect(const UnsupportedNameType().toString(),
        'unsupported TLS server-name type');
    expect(const OutputTooSmall().toString(),
        'output is too small for the TLS server-name extension');
    expect(const MalformedServerAcknowledgement().toString(),
        'malformed TLS server-name acknowledgement');
  });

  test('name_and_error_value_semantics', () {
    final first = TlsServerName('api.example');
    final second = TlsServerName('api.example');
    expect(first, second);
    expect(first.hashCode, second.hashCode);
    expect(first, isNot(TlsServerName('api.examplf')));
    expect(first == 'api.example', isFalse);
    expect(first.asString, 'api.example');

    expect(const InvalidDnsName(InvalidDnsNameKind.empty),
        const InvalidDnsName(InvalidDnsNameKind.empty));
    expect(const InvalidDnsName(InvalidDnsNameKind.empty).hashCode,
        const InvalidDnsName(InvalidDnsNameKind.empty).hashCode);
    expect(const InvalidDnsName(InvalidDnsNameKind.empty),
        isNot(const InvalidDnsName(InvalidDnsNameKind.tooLong)));
    expect(const InvalidDnsName(InvalidDnsNameKind.empty),
        isNot(const MalformedClientExtension()));
    expect(const MalformedClientExtension(), const MalformedClientExtension());
    expect(const UnsupportedNameType(), const UnsupportedNameType());
    expect(const OutputTooSmall(), const OutputTooSmall());
    expect(const MalformedServerAcknowledgement(),
        const MalformedServerAcknowledgement());
    expect(
        const MalformedClientExtension(), isNot(const UnsupportedNameType()));
    expect(const MalformedClientExtension().hashCode,
        const MalformedClientExtension().hashCode);
    expect(const UnsupportedNameType().hashCode,
        const UnsupportedNameType().hashCode);
    expect(const OutputTooSmall().hashCode, const OutputTooSmall().hashCode);
    expect(const MalformedServerAcknowledgement().hashCode,
        const MalformedServerAcknowledgement().hashCode);
  });

  test('rendering_is_exact', () {
    expect(TlsServerName('private.example').toString(),
        'TlsServerName { length: 15, label_count: 2, .. }');
    expect(TlsServerName('localhost').toString(),
        'TlsServerName { length: 9, label_count: 1, .. }');
  });

  test('bom_bytes_are_preserved_then_rejected_as_non_ascii', () {
    // A leading BOM is valid UTF-8, so decoding succeeds and the
    // name fails as non-ASCII (like the reference, which never
    // strips it).
    expect(
        () =>
            TlsServerName.decodeClientHello(_framed([0xef, 0xbb, 0xbf, 0x61])),
        throwsA(const InvalidDnsName(InvalidDnsNameKind.nonAscii)));
    // A doubled BOM keeps its second mark and still rejects.
    expect(
        () => TlsServerName.decodeClientHello(
            _framed([0xef, 0xbb, 0xbf, 0xef, 0xbb, 0xbf, 0x61])),
        throwsA(const InvalidDnsName(InvalidDnsNameKind.nonAscii)));
    // A BOM-prefixed overlong name reports length first: UTF-8
    // validity precedes the ceiling, exactly like the reference.
    expect(
        () => TlsServerName.decodeClientHello(
            _framed([0xef, 0xbb, 0xbf, ...List<int>.filled(260, 0x61)])),
        throwsA(const InvalidDnsName(InvalidDnsNameKind.tooLong)));
    // A partial BOM prefix is malformed UTF-8, not a mark.
    expect(() => TlsServerName.decodeClientHello(_framed([0xef, 0xbf, 0xbf])),
        throwsA(const InvalidDnsName(InvalidDnsNameKind.nonAscii)));
  });

  test('malformed_utf8_rejects_as_non_ascii', () {
    for (final nameBytes in [
      [0x80],
      [0xe2, 0x82],
      [0x61, 0xff],
      [0xc3],
    ]) {
      expect(() => TlsServerName.decodeClientHello(_framed(nameBytes)),
          throwsA(const InvalidDnsName(InvalidDnsNameKind.nonAscii)));
    }
  });

  test('length_checks_use_utf8_byte_lengths', () {
    // 130 e-acutes are 260 UTF-8 bytes: too long, not non-ASCII.
    expect(() => TlsServerName('é' * 130),
        throwsA(const InvalidDnsName(InvalidDnsNameKind.tooLong)));
    // 100 fit the ceiling and fail as non-ASCII instead.
    expect(() => TlsServerName('é' * 100),
        throwsA(const InvalidDnsName(InvalidDnsNameKind.nonAscii)));
    // A lone surrogate is unrepresentable upstream; the port
    // deterministically rejects it as non-ASCII.
    expect(() => TlsServerName('a\ud800'),
        throwsA(const InvalidDnsName(InvalidDnsNameKind.nonAscii)));
  });

  test('literal_edges', () {
    // A bare `0x` prefix with no digits is not a literal.
    expect(() => TlsServerName('0x.example'), returnsNormally);
    expect(() => TlsServerName('0x'), returnsNormally);
    // Neither is a `0x` prefix with a non-hex digit.
    expect(() => TlsServerName('0xg.example'), returnsNormally);
    // An empty component short-circuits the literal scan, then
    // fails as an empty label downstream.
    expect(() => TlsServerName('1..2'),
        throwsA(const InvalidDnsName(InvalidDnsNameKind.emptyLabel)));
    // Six numeric components exceed the literal shape.
    expect(() => TlsServerName('1.2.3.4.5.6'), returnsNormally);
  });

  test('framing_edges', () {
    // A zero list length with enough bytes still malforms.
    expect(() => TlsServerName.decodeClientHello(_bytes([0, 0, 0, 0, 0])),
        throwsA(const MalformedClientExtension()));
    // A four-byte input never reaches the length checks.
    expect(() => TlsServerName.decodeClientHello(_bytes([0, 2, 0, 0])),
        throwsA(const MalformedClientExtension()));
    // One- and two-byte names decode (shorter than any BOM).
    expect(TlsServerName.decodeClientHello(_bytes([0, 4, 0, 0, 1, 0x61])),
        TlsServerName('a'));
    expect(TlsServerName.decodeClientHello(_bytes([0, 5, 0, 0, 2, 0x61, 0x62])),
        TlsServerName('ab'));
    expect(serverNameExtensionType, 0);
    expect(hostNameType, 0);
    expect(maxDnsNameLength, 253);
    expect(maxDnsLabelLength, 63);
    expect(maxClientExtensionDataLength, 258);
  });
}
