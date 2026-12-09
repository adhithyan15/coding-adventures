// SPDX-License-Identifier: Apache-2.0
//
// Exact TLS 1.3 `EncryptedExtensions` message-body decoding.
//
// RFC 8446 section 4.3.1 defines this body as one extension
// vector. This library binds the exact borrowed body to the
// structural extension decoder under caller-selected limits.
// It deliberately applies no extension registry or
// handshake-context policy.

import 'dart:typed_data';

import 'package:coding_adventures_tls13_extension_block/tls13_extension_block.dart';

/// One exact, structurally decoded `EncryptedExtensions`
/// handshake body.
///
/// The body and decoded extension entries share the same
/// input borrow. There is deliberately no value equality: the
/// reference value is non-copyable so later policy can retain
/// this exact parse rather than silently substitute another
/// body.
final class EncryptedExtensionsMessage {
  const EncryptedExtensionsMessage._(this._body, this._extensions);

  final Uint8List _body;
  final ExtensionBlock _extensions;

  /// Borrow the exact complete handshake body supplied to the decoder.
  Uint8List get body => _body;

  /// Borrow the structurally decoded extension block in wire order.
  ExtensionBlock get extensions => _extensions;

  @override
  String toString() =>
      'EncryptedExtensionsMessage { extension_count: ${_extensions.length}, '
      'extension_payload_length: ${_extensions.payloadLength}, '
      'body: "[OPAQUE]", .. }';
}

/// Decode one exact RFC 8446 section 4.3.1 message body.
///
/// The protocol permits an empty extension vector. All
/// structural and resource failures remain the payload-free
/// categories from `tls13-extension-block`. This function
/// does not decide whether a decoded extension is recognized
/// or legal in `EncryptedExtensions`.
EncryptedExtensionsMessage decodeEncryptedExtensionsMessage(
  Uint8List body,
  ExtensionBlockLimits limits,
) {
  final extensions = decodeExtensionBlock(body, limits);
  return EncryptedExtensionsMessage._(body, extensions);
}
