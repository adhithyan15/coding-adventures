/// Mirror tests for `coding_adventures_tls13_server_name`:
/// the reference
/// `tls13-server-name/tests/tls13_server_name.rs`
/// suite, ported 1:1.
library;

import 'dart:typed_data';

import 'package:coding_adventures_tls13_server_name/tls13_server_name.dart';
import 'package:test/test.dart';

void main() {
  test('encodes_and_decodes_one_exact_host_name', () {
    expect(serverNameExtensionType, 0);
    expect(hostNameType, 0);

    final name = TlsServerName('Api.Example.com');
    expect(name.asString, 'Api.Example.com');
    expect(name.encodedLength, 20);

    final output = Uint8List.fromList(List<int>.filled(22, 0xa5));
    final written = name.encodeClientHello(output);
    expect(written, 20);
    expect(
        output.sublist(0, written),
        orderedEquals([
          0x00,
          0x12,
          0x00,
          0x00,
          0x0f,
          ...'Api.Example.com'.codeUnits,
        ]));
    expect(output.sublist(written), orderedEquals([0xa5, 0xa5]));

    final decoded = TlsServerName.decodeClientHello(
        Uint8List.sublistView(output, 0, written));
    expect(decoded, name);
  });

  test('dns_policy_accepts_bounded_labels_and_rejects_invalid_names', () {
    final label = 'a' * maxDnsLabelLength;
    final maximumName = '$label.$label.$label.${'a' * 61}';
    expect(maximumName.length, maxDnsNameLength);
    expect(() => TlsServerName(maximumName), returnsNormally);
    expect(() => TlsServerName('xn--bcher-kva.example'), returnsNormally);
    expect(() => TlsServerName('localhost'), returnsNormally);
    expect(() => TlsServerName('256.example'), returnsNormally);
    expect(() => TlsServerName('1.2.3.4.5'), returnsNormally);

    final tooLong = 'a.$maximumName';
    final cases = [
      ('', InvalidDnsNameKind.empty),
      (tooLong, InvalidDnsNameKind.tooLong),
      ('b\u{fc}cher.example', InvalidDnsNameKind.nonAscii),
      ('api.example.com.', InvalidDnsNameKind.trailingDot),
      ('api..example', InvalidDnsNameKind.emptyLabel),
      ('-api.example', InvalidDnsNameKind.leadingHyphen),
      ('api-.example', InvalidDnsNameKind.trailingHyphen),
      ('*.example', InvalidDnsNameKind.invalidCharacter),
      ('api_name.example', InvalidDnsNameKind.invalidCharacter),
      ('192.0.2.1', InvalidDnsNameKind.ipLiteral),
      ('256.0.0.1', InvalidDnsNameKind.ipLiteral),
      ('256.1', InvalidDnsNameKind.ipLiteral),
      ('255.16777216', InvalidDnsNameKind.ipLiteral),
      ('08.0.0.1', InvalidDnsNameKind.ipLiteral),
      ('127.1', InvalidDnsNameKind.ipLiteral),
      ('2130706433', InvalidDnsNameKind.ipLiteral),
      ('4294967295', InvalidDnsNameKind.ipLiteral),
      ('0xffffffff', InvalidDnsNameKind.ipLiteral),
      ('0177.0.0.1', InvalidDnsNameKind.ipLiteral),
      ('0377.0377.0377.0377', InvalidDnsNameKind.ipLiteral),
      ('0x7f.0.0.1', InvalidDnsNameKind.ipLiteral),
      ('0X7F.0.0.1', InvalidDnsNameKind.ipLiteral),
      ('127.0.1', InvalidDnsNameKind.ipLiteral),
      ('127.65535', InvalidDnsNameKind.ipLiteral),
      ('255.16777215', InvalidDnsNameKind.ipLiteral),
      ('255.255.65535', InvalidDnsNameKind.ipLiteral),
      ('2001:db8::1', InvalidDnsNameKind.ipLiteral),
    ];

    for (final (value, expected) in cases) {
      try {
        TlsServerName(value);
        fail('expected an error for $value');
      } on InvalidDnsName catch (e) {
        expect(e, InvalidDnsName(expected));
      }
    }

    final overlongLabel = '${'a' * (maxDnsLabelLength + 1)}.example';
    try {
      TlsServerName(overlongLabel);
      fail('expected an error');
    } on InvalidDnsName catch (e) {
      expect(e, const InvalidDnsName(InvalidDnsNameKind.labelTooLong));
    }
  });

  test('output_failure_is_atomic_and_maximum_encoding_is_bounded', () {
    expect(maxClientExtensionDataLength, 258);

    final name = TlsServerName('api.example');
    final short = Uint8List.fromList(List<int>.filled(15, 0xa5));
    expect(
        () => name.encodeClientHello(short), throwsA(const OutputTooSmall()));
    expect(short, orderedEquals(List<int>.filled(15, 0xa5)));

    final maximumName = '${'a' * 63}.${'b' * 63}.${'c' * 63}.${'d' * 61}';
    final maximum = TlsServerName(maximumName);
    expect(maximum.encodedLength, maxClientExtensionDataLength);
    final output = Uint8List(maxClientExtensionDataLength);
    expect(maximum.encodeClientHello(output), output.length);
  });

  test('decoder_rejects_malformed_lengths_extra_entries_and_unknown_types', () {
    final malformed = [
      <int>[],
      [0, 0],
      [0, 4, 0, 0, 1],
      [0, 3, 0, 0, 0],
      [0, 4, 0, 0, 2, 0x61],
      [0, 4, 0, 0, 1, 0x61, 0],
      [0, 8, 0, 0, 1, 0x61, 0, 0, 1, 0x62],
    ];
    for (final extensionData in malformed) {
      expect(
          () => TlsServerName.decodeClientHello(
              Uint8List.fromList(extensionData)),
          throwsA(const MalformedClientExtension()));
    }

    expect(
        () => TlsServerName.decodeClientHello(
            Uint8List.fromList([0, 4, 1, 0, 1, 0x61])),
        throwsA(const UnsupportedNameType()));
    expect(
        () => TlsServerName.decodeClientHello(
            Uint8List.fromList([0, 4, 0, 0, 1, 0xff])),
        throwsA(const InvalidDnsName(InvalidDnsNameKind.nonAscii)));
  });

  test('encrypted_extensions_acknowledgement_must_be_empty', () {
    final name = TlsServerName('api.example');
    expect(() => name.validateServerAcknowledgement(Uint8List(0)),
        returnsNormally);
    expect(() => name.validateServerAcknowledgement(Uint8List.fromList([0])),
        throwsA(const MalformedServerAcknowledgement()));
  });

  test('diagnostics_expose_only_stable_categories_and_public_shape', () {
    const invalid = InvalidDnsName(InvalidDnsNameKind.invalidCharacter);
    expect(invalid.toString(), 'invalid TLS server DNS name');
    final name = TlsServerName('private.example');
    final debug = name.toString();
    expect(debug.contains('length: 15'), isTrue);
    expect(debug.contains('label_count: 2'), isTrue);
    expect(debug.contains('private'), isFalse);
    expect(const MalformedClientExtension().toString(),
        'malformed TLS client server-name extension');
    expect(const UnsupportedNameType().toString(),
        'unsupported TLS server-name type');
    expect(const OutputTooSmall().toString(),
        'output is too small for the TLS server-name extension');
    expect(const MalformedServerAcknowledgement().toString(),
        'malformed TLS server-name acknowledgement');
  });
}
