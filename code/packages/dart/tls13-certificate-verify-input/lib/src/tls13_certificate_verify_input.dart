library;

// SPDX-License-Identifier: Apache-2.0
//
// Exact TLS 1.3 `CertificateVerify` signed-input framing.
//
// RFC 8446 section 4.4.3 signs a role-specific context, prefixed by 64 space
// bytes and terminated by one zero byte, followed by the handshake transcript
// hash. This library writes exactly that public input into caller-owned
// memory. It does not calculate the transcript hash, select a signature
// scheme, sign, verify, parse certificates, or perform I/O.

import 'dart:typed_data';

/// Number of space bytes that precede the context string.
const int signaturePadLength = 64;

/// The RFC 8446 server `CertificateVerify` context string.
const List<int> serverContext = [
  0x54,
  0x4c,
  0x53,
  0x20,
  0x31,
  0x2e,
  0x33,
  0x2c,
  0x20,
  0x73,
  0x65,
  0x72,
  0x76,
  0x65,
  0x72,
  0x20,
  0x43,
  0x65,
  0x72,
  0x74,
  0x69,
  0x66,
  0x69,
  0x63,
  0x61,
  0x74,
  0x65,
  0x56,
  0x65,
  0x72,
  0x69,
  0x66,
  0x79,
];

/// The RFC 8446 client `CertificateVerify` context string.
const List<int> clientContext = [
  0x54,
  0x4c,
  0x53,
  0x20,
  0x31,
  0x2e,
  0x33,
  0x2c,
  0x20,
  0x63,
  0x6c,
  0x69,
  0x65,
  0x6e,
  0x74,
  0x20,
  0x43,
  0x65,
  0x72,
  0x74,
  0x69,
  0x66,
  0x69,
  0x63,
  0x61,
  0x74,
  0x65,
  0x56,
  0x65,
  0x72,
  0x69,
  0x66,
  0x79,
];

/// Exact signed-input length when the transcript hash is SHA-256.
const int sha256InputLength = signaturePadLength + 33 + 1 + 32;

/// Exact signed-input length when the transcript hash is SHA-384.
const int sha384InputLength = signaturePadLength + 33 + 1 + 48;

/// Largest output buffer required by this package.
const int maximumInputLength = sha384InputLength;

/// The endpoint whose `CertificateVerify` input is being framed.
enum CertificateVerifyRole {
  /// The server `CertificateVerify` context.
  server,

  /// The client `CertificateVerify` context.
  client;

  /// Return the exact RFC 8446 context string for this role.
  List<int> get context => switch (this) {
        CertificateVerifyRole.server => serverContext,
        CertificateVerifyRole.client => clientContext,
      };

  /// The reference `{:?}` spelling.
  String get debugName => switch (this) {
        CertificateVerifyRole.server => 'Server',
        CertificateVerifyRole.client => 'Client',
      };
}

/// Transcript-hash algorithms supported by the targeted TLS 1.3 suites.
///
/// This is length metadata only. A later composition must bind the value to
/// the negotiated cipher suite and the transcript implementation.
enum TranscriptHashAlgorithm {
  /// SHA-256 with a 32-byte digest.
  sha256,

  /// SHA-384 with a 48-byte digest.
  sha384;

  /// Return the exact digest length accepted for this algorithm.
  int get outputLength => switch (this) {
        TranscriptHashAlgorithm.sha256 => 32,
        TranscriptHashAlgorithm.sha384 => 48,
      };

  /// Return the exact signed-input length for this algorithm.
  int get inputLength => signaturePadLength + 33 + 1 + outputLength;

  /// The reference `{:?}` spelling.
  String get debugName => switch (this) {
        TranscriptHashAlgorithm.sha256 => 'Sha256',
        TranscriptHashAlgorithm.sha384 => 'Sha384',
      };
}

/// Stable, redacted input-framing failures.
///
/// Errors retain neither caller bytes nor caller lengths.
enum InputError implements Exception {
  /// The transcript hash did not have the algorithm's exact output length.
  invalidTranscriptHashLength(
      'invalid transcript hash length', 'InvalidTranscriptHashLength'),

  /// Caller-owned output could not hold the complete signed input.
  outputTooShort('output buffer is too short', 'OutputTooShort');

  const InputError(this._display, this._debug);

  final String _display;
  final String _debug;

  /// The reference `{:?}` spelling.
  String get debugName => _debug;

  /// The reference's `Display` rendering (Dart has a single
  /// rendering channel, so `Display` wins over `Debug`).
  @override
  String toString() => _display;
}

/// A validated borrowed TLS 1.3 `CertificateVerify` signed input.
///
/// Debug output deliberately omits the transcript hash bytes.
final class CertificateVerifyInput {
  const CertificateVerifyInput._({
    required this.role,
    required this.transcriptHashAlgorithm,
    required this.bytes,
  });

  /// Return the endpoint role bound to these bytes.
  final CertificateVerifyRole role;

  /// Return the transcript-hash metadata bound to these bytes.
  final TranscriptHashAlgorithm transcriptHashAlgorithm;

  /// Borrow the exact bytes to hash and sign. This view aliases
  /// the caller's output, matching the reference borrow.
  final Uint8List bytes;

  /// Borrow the exact bytes to hash and sign.
  Uint8List get asBytes => bytes;

  @override
  bool operator ==(Object other) =>
      other is CertificateVerifyInput &&
      other.role == role &&
      other.transcriptHashAlgorithm == transcriptHashAlgorithm &&
      _bytesEqual(other.bytes, bytes);

  @override
  int get hashCode =>
      Object.hash(role, transcriptHashAlgorithm, Object.hashAll(bytes));

  /// Byte-exact with the reference's manual `Debug`, which
  /// prints the role and algorithm but never the bytes.
  @override
  String toString() => 'CertificateVerifyInput { role: ${role.debugName}, '
      'transcript_hash_algorithm: ${transcriptHashAlgorithm.debugName}, .. }';
}

bool _bytesEqual(Uint8List a, Uint8List b) {
  // Both inputs are same-algorithm signed inputs, whose byte
  // length is exactly the algorithm's input length by
  // construction, so no length check is needed here.
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) {
      return false;
    }
  }
  return true;
}

/// Frame the exact TLS 1.3 `CertificateVerify` content to hash and sign.
///
/// Both input length and output capacity are validated before `output` is
/// changed. Extra output capacity is left untouched. This function performs no
/// hashing or signing operation.
CertificateVerifyInput buildCertificateVerifyInput(
  CertificateVerifyRole role,
  TranscriptHashAlgorithm transcriptHashAlgorithm,
  Uint8List transcriptHash,
  Uint8List output,
) {
  if (transcriptHash.length != transcriptHashAlgorithm.outputLength) {
    throw InputError.invalidTranscriptHashLength;
  }

  final inputLength = transcriptHashAlgorithm.inputLength;
  if (output.length < inputLength) {
    throw InputError.outputTooShort;
  }

  output.fillRange(0, signaturePadLength, 0x20);

  final contextStart = signaturePadLength;
  final context = role.context;
  final contextEnd = contextStart + context.length;
  output.setRange(contextStart, contextEnd, context);
  output[contextEnd] = 0;
  output.setRange(contextEnd + 1, inputLength, transcriptHash);

  return CertificateVerifyInput._(
    role: role,
    transcriptHashAlgorithm: transcriptHashAlgorithm,
    bytes: Uint8List.sublistView(output, 0, inputLength),
  );
}
