/// Documentation tests for
/// `coding_adventures_tls13_extension_context_policy`: the
/// README snippet, exactly as written.
library;

import 'dart:typed_data';

import 'package:coding_adventures_tls13_extension_block/tls13_extension_block.dart';
import 'package:coding_adventures_tls13_extension_context_policy/tls13_extension_context_policy.dart';
import 'package:test/test.dart';

void main() {
  group('docs', () {
    test('readme snippet', () {
      final clientBytes = Uint8List.fromList([0, 4, 0, 0, 0, 0]);
      final serverBytes = Uint8List.fromList([0, 4, 0, 0, 0, 0]);

      final policy = ExtensionContextPolicy(standardTls13ExtensionRules);
      final limits = ExtensionBlockLimits(16384, 64);
      final offer = decodeExtensionBlock(clientBytes, limits);
      policy.validateClientHello(offer);
      final flight = decodeExtensionBlock(serverBytes, limits);
      policy.validateServerMessage(
        ServerExtensionContext.encryptedExtensions,
        flight,
        offer,
      );
    });
  });
}
