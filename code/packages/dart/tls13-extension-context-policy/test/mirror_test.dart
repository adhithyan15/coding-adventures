/// Behavioral mirrors of the Rust `tls13_extension_context_policy`
/// test suite: each `test` below matches one `#[test]` in
/// `tests/tls13_extension_context_policy.rs`, plus a source-hygiene
/// guard proving the port interprets no extension data.
library;

import 'dart:io';
import 'dart:typed_data';

import 'package:coding_adventures_tls13_extension_block/tls13_extension_block.dart';
import 'package:coding_adventures_tls13_extension_context_policy/tls13_extension_context_policy.dart';
import 'package:test/test.dart';

Uint8List _encodedBlock(List<int> types) {
  final bytes = <int>[0, 0];
  for (final type in types) {
    bytes.addAll([(type >> 8) & 0xff, type & 0xff, 0, 0]);
  }
  final payloadLength = types.length * 4;
  bytes[0] = (payloadLength >> 8) & 0xff;
  bytes[1] = payloadLength & 0xff;
  return Uint8List.fromList(bytes);
}

ExtensionBlock _decode(Uint8List encoded) => decodeExtensionBlock(
      encoded,
      ExtensionBlockLimits(0xffff, 64),
    );

ExtensionContextSet _contexts(List<ExtensionContext> contexts) {
  var set = const ExtensionContextSet.empty();
  for (final context in contexts) {
    set = set.withContext(context);
  }
  return set;
}

void main() {
  group('mirrors', () {
    test('standard rules encode the complete rfc 8446 table', () {
      final expected = <int, ExtensionContextSet>{
        0: _contexts([
          ExtensionContext.clientHello,
          ExtensionContext.encryptedExtensions,
        ]),
        1: _contexts([
          ExtensionContext.clientHello,
          ExtensionContext.encryptedExtensions,
        ]),
        5: _contexts([
          ExtensionContext.clientHello,
          ExtensionContext.certificateRequest,
          ExtensionContext.certificate,
        ]),
        10: _contexts([
          ExtensionContext.clientHello,
          ExtensionContext.encryptedExtensions,
        ]),
        13: _contexts([
          ExtensionContext.clientHello,
          ExtensionContext.certificateRequest,
        ]),
        14: _contexts([
          ExtensionContext.clientHello,
          ExtensionContext.encryptedExtensions,
        ]),
        15: _contexts([
          ExtensionContext.clientHello,
          ExtensionContext.encryptedExtensions,
        ]),
        16: _contexts([
          ExtensionContext.clientHello,
          ExtensionContext.encryptedExtensions,
        ]),
        18: _contexts([
          ExtensionContext.clientHello,
          ExtensionContext.certificateRequest,
          ExtensionContext.certificate,
        ]),
        19: _contexts([
          ExtensionContext.clientHello,
          ExtensionContext.encryptedExtensions,
        ]),
        20: _contexts([
          ExtensionContext.clientHello,
          ExtensionContext.encryptedExtensions,
        ]),
        21: _contexts([ExtensionContext.clientHello]),
        51: _contexts([
          ExtensionContext.clientHello,
          ExtensionContext.serverHello,
          ExtensionContext.helloRetryRequest,
        ]),
        41: _contexts([
          ExtensionContext.clientHello,
          ExtensionContext.serverHello,
        ]),
        45: _contexts([ExtensionContext.clientHello]),
        42: _contexts([
          ExtensionContext.clientHello,
          ExtensionContext.encryptedExtensions,
          ExtensionContext.newSessionTicket,
        ]),
        44: _contexts([
          ExtensionContext.clientHello,
          ExtensionContext.helloRetryRequest,
        ]),
        43: _contexts([
          ExtensionContext.clientHello,
          ExtensionContext.serverHello,
          ExtensionContext.helloRetryRequest,
        ]),
        47: _contexts([
          ExtensionContext.clientHello,
          ExtensionContext.certificateRequest,
        ]),
        48: _contexts([ExtensionContext.certificateRequest]),
        49: _contexts([ExtensionContext.clientHello]),
        50: _contexts([
          ExtensionContext.clientHello,
          ExtensionContext.certificateRequest,
        ]),
      };

      expect(standardTls13ExtensionRules.length, expected.length);
      var index = 0;
      expected.forEach((expectedType, expectedContexts) {
        final actual = standardTls13ExtensionRules[index];
        expect(actual.extensionType.wireValue, expectedType);
        expect(actual.contexts, expectedContexts);
        index++;
      });
    });

    test('caller owned rules are bounded unique and data driven', () {
      final privateRule = ExtensionContextRule(
        0xff01,
        ExtensionContextSet.of(ExtensionContext.clientHello),
      );
      final policy = ExtensionContextPolicy([privateRule]);
      expect(policy.length, 1);
      expect(policy.isEmpty, isFalse);

      final privateEncoded = _encodedBlock([0xff01]);
      policy.validateClientHello(_decode(privateEncoded));

      final emptyContextRule = ExtensionContextRule(
        1,
        const ExtensionContextSet.empty(),
      );
      try {
        ExtensionContextPolicy([emptyContextRule]);
        fail('expected an error');
      } on ExtensionContextPolicyError catch (error) {
        expect(error, ExtensionContextPolicyError.emptyRuleContexts);
      }
      try {
        ExtensionContextPolicy([privateRule, privateRule]);
        fail('expected an error');
      } on ExtensionContextPolicyError catch (error) {
        expect(error, ExtensionContextPolicyError.duplicateRule);
      }

      final tooMany = List<ExtensionContextRule>.filled(65, privateRule);
      try {
        ExtensionContextPolicy(tooMany);
        fail('expected an error');
      } on ExtensionContextPolicyError catch (error) {
        expect(error, ExtensionContextPolicyError.tooManyRules);
      }
      expect(ExtensionContextPolicy([]).isEmpty, isTrue);
    });

    test('client hello requires known allowed types and psk last', () {
      final policy = ExtensionContextPolicy(standardTls13ExtensionRules);

      final validEncoded = _encodedBlock([0, 43, 51, 41]);
      policy.validateClientHello(_decode(validEncoded));

      final pskNotLast = _encodedBlock([0, 41, 51]);
      try {
        policy.validateClientHello(_decode(pskNotLast));
        fail('expected an error');
      } on ExtensionContextPolicyError catch (error) {
        expect(error, ExtensionContextPolicyError.preSharedKeyNotLast);
      }

      final wrongContext = _encodedBlock([48]);
      try {
        policy.validateClientHello(_decode(wrongContext));
        fail('expected an error');
      } on ExtensionContextPolicyError catch (error) {
        expect(error, ExtensionContextPolicyError.forbiddenContext);
      }

      final unknown = _encodedBlock([0xff01]);
      try {
        policy.validateClientHello(_decode(unknown));
        fail('expected an error');
      } on ExtensionContextPolicyError catch (error) {
        expect(error, ExtensionContextPolicyError.unrecognizedExtension);
      }

      final empty = _encodedBlock([]);
      policy.validateClientHello(_decode(empty));
    });

    test('server responses require matching client offers except hrr cookie',
        () {
      final policy = ExtensionContextPolicy(standardTls13ExtensionRules);
      final offeredEncoded = _encodedBlock([0, 5, 13, 43, 51]);
      final offered = _decode(offeredEncoded);

      final serverHelloEncoded = _encodedBlock([43, 51]);
      policy.validateServerMessage(
        ServerExtensionContext.serverHello,
        _decode(serverHelloEncoded),
        offered,
      );

      final encryptedExtensionsEncoded = _encodedBlock([0]);
      policy.validateServerMessage(
        ServerExtensionContext.encryptedExtensions,
        _decode(encryptedExtensionsEncoded),
        offered,
      );

      final retryEncoded = _encodedBlock([43, 44, 51]);
      policy.validateServerMessage(
        ServerExtensionContext.helloRetryRequest,
        _decode(retryEncoded),
        offered,
      );

      final certificateEncoded = _encodedBlock([5]);
      policy.validateServerMessage(
        ServerExtensionContext.certificate,
        _decode(certificateEncoded),
        offered,
      );

      final notOffered = _encodedBlock([42]);
      try {
        policy.validateServerMessage(
          ServerExtensionContext.encryptedExtensions,
          _decode(notOffered),
          offered,
        );
        fail('expected an error');
      } on ExtensionContextPolicyError catch (error) {
        expect(error, ExtensionContextPolicyError.unsolicitedExtension);
      }
    });

    test('server requests and tickets apply context without offer binding', () {
      final policy = ExtensionContextPolicy(standardTls13ExtensionRules);
      final clientEncoded = _encodedBlock([]);
      final client = _decode(clientEncoded);

      final requestEncoded = _encodedBlock([5, 13, 18, 47, 48, 50]);
      policy.validateServerMessage(
        ServerExtensionContext.certificateRequest,
        _decode(requestEncoded),
        client,
      );

      final ticketEncoded = _encodedBlock([42]);
      policy.validateServerMessage(
        ServerExtensionContext.newSessionTicket,
        _decode(ticketEncoded),
        client,
      );

      final wrongTicketEncoded = _encodedBlock([0]);
      try {
        policy.validateServerMessage(
          ServerExtensionContext.newSessionTicket,
          _decode(wrongTicketEncoded),
          client,
        );
        fail('expected an error');
      } on ExtensionContextPolicyError catch (error) {
        expect(error, ExtensionContextPolicyError.forbiddenContext);
      }
    });

    test(
        'server validation rejects invalid offers wrong contexts and unknown types',
        () {
      final policy = ExtensionContextPolicy(standardTls13ExtensionRules);
      final invalidOfferEncoded = _encodedBlock([41, 51]);
      final emptyEncoded = _encodedBlock([]);
      try {
        policy.validateServerMessage(
          ServerExtensionContext.serverHello,
          _decode(emptyEncoded),
          _decode(invalidOfferEncoded),
        );
        fail('expected an error');
      } on ExtensionContextPolicyError catch (error) {
        expect(error, ExtensionContextPolicyError.preSharedKeyNotLast);
      }

      final validOfferEncoded = _encodedBlock([13]);
      final wrongContextEncoded = _encodedBlock([13]);
      try {
        policy.validateServerMessage(
          ServerExtensionContext.serverHello,
          _decode(wrongContextEncoded),
          _decode(validOfferEncoded),
        );
        fail('expected an error');
      } on ExtensionContextPolicyError catch (error) {
        expect(error, ExtensionContextPolicyError.forbiddenContext);
      }

      final unknownEncoded = _encodedBlock([0xff01]);
      try {
        policy.validateServerMessage(
          ServerExtensionContext.certificateRequest,
          _decode(unknownEncoded),
          _decode(validOfferEncoded),
        );
        fail('expected an error');
      } on ExtensionContextPolicyError catch (error) {
        expect(error, ExtensionContextPolicyError.unrecognizedExtension);
      }
    });

    test('diagnostics are payload free and stable', () {
      final errors = [
        ExtensionContextPolicyError.tooManyRules,
        ExtensionContextPolicyError.emptyRuleContexts,
        ExtensionContextPolicyError.duplicateRule,
        ExtensionContextPolicyError.unrecognizedExtension,
        ExtensionContextPolicyError.forbiddenContext,
        ExtensionContextPolicyError.unsolicitedExtension,
        ExtensionContextPolicyError.preSharedKeyNotLast,
      ];

      for (final error in errors) {
        final display = '$error';
        final debug = error.debugName;
        // NOTE: Dart carries the `Display` text (single rendering
        // channel); the `{:?}` spelling is exposed as `debugName`
        // and pinned here, with the struct-`Debug` equivalence
        // verified by the differential.
        expect(display.contains('0x'), isFalse);
        expect(debug.contains('0x'), isFalse);
        expect(display.contains('ff01'), isFalse);
        expect(debug.contains('ff01'), isFalse);
      }
      // Exhaustive display pins.
      expect(
        '${ExtensionContextPolicyError.tooManyRules}',
        'TLS extension context policy has too many rules',
      );
      expect(
        '${ExtensionContextPolicyError.emptyRuleContexts}',
        'TLS extension context rule has no contexts',
      );
      expect(
        '${ExtensionContextPolicyError.duplicateRule}',
        'TLS extension context policy has a duplicate rule',
      );
      expect(
        '${ExtensionContextPolicyError.unrecognizedExtension}',
        'unrecognized TLS extension',
      );
      expect(
        '${ExtensionContextPolicyError.forbiddenContext}',
        'TLS extension is forbidden in this message context',
      );
      expect(
        '${ExtensionContextPolicyError.unsolicitedExtension}',
        'TLS server extension was not offered by the client',
      );
      expect(
        '${ExtensionContextPolicyError.preSharedKeyNotLast}',
        'TLS pre-shared-key extension is not last',
      );

      final runtimeUnion = ExtensionContextSet.of(ExtensionContext.clientHello)
          .union(ExtensionContextSet.of(ExtensionContext.serverHello));
      expect(runtimeUnion.contains(ExtensionContext.clientHello), isTrue);
      expect(runtimeUnion.contains(ExtensionContext.serverHello), isTrue);
      expect(runtimeUnion.contains(ExtensionContext.certificate), isFalse);
      final contextDebug = '$runtimeUnion';
      expect(contextDebug.contains('client_hello: true'), isTrue);
      expect(contextDebug.contains('server_hello: true'), isTrue);
      expect(contextDebug.contains('encrypted_extensions: false'), isTrue);
      expect(contextDebug.contains('certificate: false'), isTrue);
      expect(contextDebug.contains('certificate_request: false'), isTrue);
      expect(contextDebug.contains('new_session_ticket: false'), isTrue);
      expect(contextDebug.contains('hello_retry_request: false'), isTrue);
    });

    test('source interprets no extension data', () {
      final source = File(
        'lib/src/tls13_extension_context_policy.dart',
      ).readAsStringSync();
      expect(source.contains('validateServerMessage'), isTrue);
      for (final forbidden in [
        '.data',
        'data(',
        'parseExtension',
        'decrypt(',
        'sign(',
      ]) {
        expect(
          source.contains(forbidden),
          isFalse,
          reason: 'forbidden: $forbidden',
        );
      }
    });
  });
}
