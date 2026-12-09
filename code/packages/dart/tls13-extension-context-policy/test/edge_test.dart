/// Edge tests for
/// `coding_adventures_tls13_extension_context_policy`: exact
/// renderings, equality, construction boundaries, table
/// pinning, and gate coverage.
library;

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

void main() {
  group('edges', () {
    test('sets compute algebra and render exactly', () {
      final empty = ExtensionContextSet.empty();
      expect(empty.isEmpty, isTrue);
      for (final context in ExtensionContext.values) {
        expect(empty.contains(context), isFalse);
      }
      final single = ExtensionContextSet.of(ExtensionContext.clientHello);
      expect(single.isEmpty, isFalse);
      expect(single.contains(ExtensionContext.clientHello), isTrue);
      expect(single.contains(ExtensionContext.serverHello), isFalse);
      final pair = single.withContext(ExtensionContext.serverHello);
      expect(pair.contains(ExtensionContext.clientHello), isTrue);
      expect(pair.contains(ExtensionContext.serverHello), isTrue);
      // Idempotent insert.
      expect(
        pair.withContext(ExtensionContext.clientHello),
        pair,
      );
      final other = ExtensionContextSet.of(ExtensionContext.certificate);
      expect(
        pair.union(other),
        single
            .withContext(ExtensionContext.serverHello)
            .withContext(ExtensionContext.certificate),
      );
      // Union is idempotent.
      expect(pair.union(pair), pair);
      expect(empty.union(empty), empty);
      expect(pair, pair);
      expect(
        pair.hashCode,
        ExtensionContextSet.of(ExtensionContext.clientHello)
            .withContext(ExtensionContext.serverHello)
            .hashCode,
      );
      expect(pair == single, isFalse);
      expect(pair == 'not a set', isFalse);
      expect(
        '$pair',
        'ExtensionContextSet { client_hello: true, server_hello: true, '
            'encrypted_extensions: false, certificate: false, '
            'certificate_request: false, new_session_ticket: false, '
            'hello_retry_request: false }',
      );
      expect(
        '$empty',
        'ExtensionContextSet { client_hello: false, server_hello: false, '
            'encrypted_extensions: false, certificate: false, '
            'certificate_request: false, new_session_ticket: false, '
            'hello_retry_request: false }',
      );
    });

    test('rules expose getters and render exactly', () {
      final rule = ExtensionContextRule(
        41,
        ExtensionContextSet.of(ExtensionContext.clientHello).union(
          ExtensionContextSet.of(ExtensionContext.serverHello),
        ),
      );
      expect(rule.extensionType.wireValue, 41);
      expect(rule.allows(ExtensionContext.clientHello), isTrue);
      expect(rule.allows(ExtensionContext.serverHello), isTrue);
      expect(rule.allows(ExtensionContext.encryptedExtensions), isFalse);
      expect(
        rule,
        ExtensionContextRule(
          41,
          ExtensionContextSet.of(ExtensionContext.clientHello).union(
            ExtensionContextSet.of(ExtensionContext.serverHello),
          ),
        ),
      );
      expect(
        rule.hashCode,
        ExtensionContextRule(
          41,
          ExtensionContextSet.of(ExtensionContext.clientHello).union(
            ExtensionContextSet.of(ExtensionContext.serverHello),
          ),
        ).hashCode,
      );
      expect(
        rule ==
            ExtensionContextRule(
              42,
              ExtensionContextSet.of(ExtensionContext.clientHello).union(
                ExtensionContextSet.of(ExtensionContext.serverHello),
              ),
            ),
        isFalse,
      );
      expect(
        rule ==
            ExtensionContextRule(
              41,
              ExtensionContextSet.of(ExtensionContext.clientHello),
            ),
        isFalse,
      );
      expect(rule == 'not a rule', isFalse);
      expect(
        '$rule',
        'ExtensionContextRule { extension_type: ExtensionType(41), '
            'contexts: ExtensionContextSet { client_hello: true, '
            'server_hello: true, encrypted_extensions: false, '
            'certificate: false, certificate_request: false, '
            'new_session_ticket: false, hello_retry_request: false } }',
      );
    });

    test('policies compare by value and copy their rules', () {
      final rule = ExtensionContextRule(
        0,
        ExtensionContextSet.of(ExtensionContext.clientHello),
      );
      final rules = [rule];
      final policy = ExtensionContextPolicy(rules);
      // Post-construction mutation cannot break the validated
      // table (the reference borrow is immutable).
      rules.add(
        ExtensionContextRule(
          1,
          ExtensionContextSet.of(ExtensionContext.clientHello),
        ),
      );
      expect(policy.length, 1);
      expect(
        policy,
        ExtensionContextPolicy([rule]),
      );
      expect(
        policy.hashCode,
        ExtensionContextPolicy([rule]).hashCode,
      );
      expect(policy, policy);
      expect(
        policy == ExtensionContextPolicy([]),
        isFalse,
      );
      // Order matters, exactly as in the reference slice
      // comparison.
      final ruleB = ExtensionContextRule(
        1,
        ExtensionContextSet.of(ExtensionContext.clientHello),
      );
      expect(
        ExtensionContextPolicy([rule, ruleB]) ==
            ExtensionContextPolicy([ruleB, rule]),
        isFalse,
      );
      expect(policy == 'not a policy', isFalse);

      const error = ExtensionContextPolicyError.forbiddenContext;
      expect(error, ExtensionContextPolicyError.forbiddenContext);
      expect(
        error == ExtensionContextPolicyError.unrecognizedExtension,
        isFalse,
      );
    });

    test('construction boundaries admit 64 and order checks', () {
      final rules = [
        for (var type = 0; type < 64; type++)
          ExtensionContextRule(
            type,
            ExtensionContextSet.of(ExtensionContext.clientHello),
          ),
      ];
      final policy = ExtensionContextPolicy(rules);
      expect(policy.length, 64);
      expect(policy.isEmpty, isFalse);

      // Empty-contexts is checked per rule before later
      // duplicates are seen.
      final valid = ExtensionContextRule(
        0,
        ExtensionContextSet.of(ExtensionContext.clientHello),
      );
      final empty = ExtensionContextRule(
        1,
        const ExtensionContextSet.empty(),
      );
      final duplicate = ExtensionContextRule(
        0,
        ExtensionContextSet.of(ExtensionContext.serverHello),
      );
      try {
        ExtensionContextPolicy([valid, empty, duplicate]);
        fail('expected an error');
      } on ExtensionContextPolicyError catch (error) {
        expect(error, ExtensionContextPolicyError.emptyRuleContexts);
      }
      // Late duplicates still fail.
      try {
        ExtensionContextPolicy([valid, clientHelloRule(2), duplicate]);
        fail('expected an error');
      } on ExtensionContextPolicyError catch (error) {
        expect(error, ExtensionContextPolicyError.duplicateRule);
      }
    });

    test('pre shared key edges', () {
      final policy = ExtensionContextPolicy(standardTls13ExtensionRules);
      // Alone is last.
      policy.validateClientHello(_decode(_encodedBlock([41])));
      // First is not last.
      try {
        policy.validateClientHello(_decode(_encodedBlock([41, 0])));
        fail('expected an error');
      } on ExtensionContextPolicyError catch (error) {
        expect(error, ExtensionContextPolicyError.preSharedKeyNotLast);
      }
    });

    test('empty server blocks validate under every context', () {
      final policy = ExtensionContextPolicy(standardTls13ExtensionRules);
      final offer = _decode(_encodedBlock([0]));
      final empty = _decode(_encodedBlock([]));
      for (final context in ServerExtensionContext.values) {
        policy.validateServerMessage(context, empty, offer);
      }
    });

    test('hello retry request cookie needs no offer', () {
      final policy = ExtensionContextPolicy(standardTls13ExtensionRules);
      // Cookie alone with an empty offer: allowed by exception.
      policy.validateServerMessage(
        ServerExtensionContext.helloRetryRequest,
        _decode(_encodedBlock([44])),
        _decode(_encodedBlock([])),
      );
      // Any other unoffered type still fails (51 is HRR-placed
      // but unoffered here).
      try {
        policy.validateServerMessage(
          ServerExtensionContext.helloRetryRequest,
          _decode(_encodedBlock([51])),
          _decode(_encodedBlock([])),
        );
        fail('expected an error');
      } on ExtensionContextPolicyError catch (error) {
        expect(error, ExtensionContextPolicyError.unsolicitedExtension);
      }
      // And the cookie exception does not extend to ServerHello.
      try {
        policy.validateServerMessage(
          ServerExtensionContext.serverHello,
          _decode(_encodedBlock([44])),
          _decode(_encodedBlock([])),
        );
        fail('expected an error');
      } on ExtensionContextPolicyError catch (error) {
        expect(error, ExtensionContextPolicyError.forbiddenContext);
      }
    });

    test('placement runs before offer binding', () {
      final policy = ExtensionContextPolicy(standardTls13ExtensionRules);
      // Unknown server type: placement fails even though the
      // offer check would fail too.
      try {
        policy.validateServerMessage(
          ServerExtensionContext.serverHello,
          _decode(_encodedBlock([0xff01])),
          _decode(_encodedBlock([])),
        );
        fail('expected an error');
      } on ExtensionContextPolicyError catch (error) {
        expect(error, ExtensionContextPolicyError.unrecognizedExtension);
      }
    });
  });
}

ExtensionContextRule clientHelloRule(int type) => ExtensionContextRule(
      type,
      ExtensionContextSet.of(ExtensionContext.clientHello),
    );
