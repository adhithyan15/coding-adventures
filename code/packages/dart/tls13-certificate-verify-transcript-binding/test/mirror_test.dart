/// Behavioral mirrors of the Rust
/// `tls13_certificate_verify_transcript_binding` test suite:
/// each `test` below matches one `#[test]` in
/// `tests/tls13_certificate_verify_transcript_binding.rs`,
/// plus a source-hygiene guard proving the port only binds
/// snapshots to keys.
library;

import 'dart:io';
import 'dart:typed_data';

import 'package:coding_adventures_der_asn1/der_asn1.dart';
import 'package:coding_adventures_hkdf/hkdf.dart';
import 'package:coding_adventures_rsa_pss_sha256_signature/rsa_pss_sha256_signature.dart'
    as sig256;
import 'package:coding_adventures_rsa_pss_sha384_signature/rsa_pss_sha384_signature.dart'
    as sig384;
import 'package:coding_adventures_rsa_pss_sha512_signature/rsa_pss_sha512_signature.dart'
    as sig512;
import 'package:coding_adventures_sha256/coding_adventures_sha256.dart'
    as sha256;
import 'package:coding_adventures_sha384/sha384.dart' as sha384;
import 'package:coding_adventures_sha512/coding_adventures_sha512.dart'
    as sha512;
import 'package:coding_adventures_tls13_certificate_verify_input/tls13_certificate_verify_input.dart';
import 'package:coding_adventures_tls13_certificate_verify_message/tls13_certificate_verify_message.dart';
import 'package:coding_adventures_tls13_certificate_verify_transcript_binding/tls13_certificate_verify_transcript_binding.dart';
import 'package:coding_adventures_tls13_cipher_suite_policy/tls13_cipher_suite_policy.dart';
import 'package:coding_adventures_tls13_finished/tls13_finished.dart';
import 'package:coding_adventures_tls13_finished_transcript_binding/tls13_finished_transcript_binding.dart'
    as finished;
import 'package:coding_adventures_tls13_handshake/tls13_handshake.dart';
import 'package:coding_adventures_tls13_rsa_pss_certificate_verify/tls13_rsa_pss_certificate_verify.dart'
    as certverify;
import 'package:coding_adventures_tls13_rsa_pss_signature_routing/tls13_rsa_pss_signature_routing.dart'
    as route;
import 'package:coding_adventures_tls13_signature_scheme_policy/tls13_signature_scheme_policy.dart';
import 'package:coding_adventures_tls13_transcript/tls13_transcript.dart';
import 'package:coding_adventures_x509_rsa_public_key/x509_rsa_public_key.dart';
import 'package:coding_adventures_x509_subject_public_key_info/x509_subject_public_key_info.dart';
import 'package:test/test.dart';

final Uint8List _verifyTranscriptBytes = Uint8List.fromList(
    'selected transcript prefix through Certificate'.codeUnits);

// Generated with OpenSSL 3.6.3 from one 2048-bit RSA key over the
// exact server CertificateVerify input derived from
// VERIFY_TRANSCRIPT_BYTES, using fixed PSS salt lengths 32, 48,
// and 64.
const String _publicKeySpkiHex =
    '30820122300d06092a864886f70d01010105000382010f003082010a0282010100'
    'a9a0b8549be6b8be9edb4261bb68f5cdbbc6f668164288368e65f9a615627de3'
    '534435e2e56f80839333265798aac333815d2f5447af611ee6de16a3e86313ea'
    '2be8a53df0c84a3140350095f052d525b386458a9d15d3edb745a5feca28a1d0'
    'e68b13f48274358e97d94136c2cf39c333f970d309323621a880c96a1b7407f2'
    'a0a8af6cec62e8348b861625e60e0945cd4055c3f9b486f67640a4797c5034d'
    'a14e6c6076ff2e5f19345f94540a8054add245613ab4bbab98ef83e4c3944082'
    'e29c492e3a7535cbb10d45686a2f02c1c1fc08f3c6d93cb9c9efabdc3e0494e'
    '609c807eaaaf5d46e9b2b0b1651c7c8c4a09cec15b5b89a3f76d88010ba8303'
    'ed90203010001';

const String _sha256SignatureHex =
    '1daecc6104adf9fdbbc8030b07962ed996bd838fbf21bcc8c54b61922349f02a'
    '22b8ee7ff4830685d98ad22001b6660db8a2228f516dae3478a3c7887ffe8baa'
    'bebf03c0f1baf77af8f1945d2c3634ea0ff5831efc0256cbdb20f1054c691b5d'
    'ff3ab84039265fc095e13d7a7caf6e9ddb38beac7c2c0cc406924f347e39dd90'
    '2d001ad51367942c79edfa88abe8023fde7727fc87579b7899d61f64e67d5685'
    '73437167593f3ff31f0427125e71d3fda83d8d9e72d664d1a80ba7612c8a389'
    '6803024e1763b294df3bc67630d86bd5e89058a019aaac99702ae73b1dc37346'
    '766d4bad7737e4cb49c7a281a03346c18fe6e4e45e937ea72596105aae5972c15';

const String _sha384SignatureHex =
    '397925f7b8c867bf9c28e111235cd45b21dd35d577ba0ea8982fd21eac63184e'
    'caed0dbec5c6f29df08f5514046e320aab951b261b87376bd6a07710403309da'
    'f474dc708bbaca469ff0dc55befe9fa27f95e4e1348b3bbba910e06263c720b6'
    '8aba6f052e52e5d867962ff183252c6f0a2af6a38e236cb6328de648f8288834'
    'ff61c18abeaecbbe99519c592e2b981477e64390c9834b5e4391a7a2f7c4d66'
    'b56af6f915eb38f873db94a670a5e9187b3f73a227deee282893261c58bfed3d'
    'c37de6193492b421be36faabd7b9997e6ee60ec22b76b8c3ab80274b5afb340f'
    '0569dd2acdc593501c13165a806e8f3793d70ef591a660936895014328df4b909';

const String _sha512SignatureHex =
    '9d82fd696b1f292e5312b9af5548f26988770f5fb3b72e860680375fc501a838'
    '7808a799d72e808d4d4b15d17f6b6a7b5524cd72511648e12844a3a56953a49'
    'faeec0885fa7d8908b601a7a00568f684a81c8451929855ccdd60895cc20eb0b'
    'ab1c33d4bd0441717ef53d0ebb5e8a01b4ae91d57505fdf0fba1c69aa6c9b29'
    'e16c977445cf1a8da4bd9b6acb32e5b5317893fae72eab0bbfa62e98d0a31e3'
    'a4a40c3704c8e57f94262e2f14f9b6c7a8e2d173a5258ced0a360a7fdb10adb'
    '7b65433521e8325a74bf35d4acf5a69256195146decc5f69f779236720950b0d'
    'b01b337902bf840cd283b82c3a85dd35e8d24664a7551d0c251c4f4827ca3fda0822';

Uint8List _decodeHex(String hexadecimal) => Uint8List.fromList([
      for (var i = 0; i < hexadecimal.length; i += 2)
        int.parse(hexadecimal.substring(i, i + 2), radix: 16),
    ]);

ValidatedRsaPublicKey _validatedKey(List<int> encoded) {
  final outer = Asn1Decoder();
  final root = outer.decodeExact(Uint8List.fromList(encoded));
  final spki = decodeX509SubjectPublicKeyInfo(outer, root);
  final policy = RsaPublicKeyPolicy(
    2048,
    2048,
    [BigInt.from(65537)],
  );
  return validateRsaPublicKey(spki, policy, Asn1Limits());
}

SelectedCipherSuite _selectedSuite(CipherSuite suite) {
  final entry = CipherSuitePolicyEntry(suite, BigInt.from(4096));
  return CipherSuitePolicy([entry]).select(suite.wireId);
}

SelectedTls13Transcript _selectedTranscript(
  CipherSuite suite,
  List<int> bytes,
) =>
    _selectedTranscriptWithLimit(suite, bytes, 4096);

SelectedTls13Transcript _selectedTranscriptWithLimit(
  CipherSuite suite,
  List<int> bytes,
  int maximumObservedBytes,
) {
  final pending = PendingTls13Transcript(
    TranscriptPolicy(maximumObservedBytes),
  );
  pending.update(Uint8List.fromList(bytes));
  return pending.select(_selectedSuite(suite));
}

AuthorizedSignatureScheme _authorized(SignatureScheme scheme) =>
    SignatureSchemePolicy([scheme]).select(scheme.wireId);

Uint8List _certificateVerifyBody(SignatureScheme scheme, List<int> signature) {
  final wireId = scheme.wireId;
  return Uint8List.fromList([
    (wireId >> 8) & 0xff,
    wireId & 0xff,
    (signature.length >> 8) & 0xff,
    signature.length & 0xff,
    ...signature,
  ]);
}

OwnedVerifiedCertificateVerifyTranscript _authenticatedAdvancedTranscript(
  Uint8List body,
  ValidatedRsaPublicKey key,
) {
  final transcript = _selectedTranscript(
    CipherSuite.tlsChacha20Poly1305Sha256,
    _verifyTranscriptBytes,
  );
  final signedInputOutput = Uint8List(maximumInputLength);
  final handshakeOutput = Uint8List(4 + body.length);
  final scratch = Uint8List.fromList(List<int>.filled(223, 0xa5));
  return verifyAndAdvanceOwnedCertificateVerifyTranscript(
    transcript,
    CertificateVerifyRole.server,
    _authorized(SignatureScheme.rsaPssRsaeSha256),
    body,
    key,
    signedInputOutput,
    handshakeOutput,
    scratch,
    route.Tls13Sha256SignatureLimits(
      sig256.RsaPssSha256SignatureLimits(300, 300),
    ),
  );
}

FinishedKey _withFinishedKey(
  SelectedCipherSuite suite,
  FinishedRole role,
) {
  final prk = suite.parameters.hkdfHash == HkdfHash.sha256
      ? HkdfPrk.importExact(
          FixedHkdfHash.sha256,
          List<int>.filled(32, 0x11),
        )
      : HkdfPrk.importExact(
          FixedHkdfHash.sha384,
          List<int>.filled(48, 0x22),
        );
  final storage = FinishedKeyStorage(suite, role);
  return deriveFinishedKey(prk, storage);
}

Uint8List _validVerifyData(
  FinishedKey key,
  SelectedTls13Transcript transcript,
) {
  final output = Uint8List(transcript.snapshot().asBytes().length);
  key.writeVerifyData(transcript.snapshot().asBytes(), output);
  return output;
}

void main() {
  group('mirrors', () {
    test('selected suite snapshot alone chooses framing hash metadata', () {
      final transcriptBytes = Uint8List.fromList(
          'exact caller-accepted handshake encodings'.codeUnits);
      final cases = [
        (
          CipherSuite.tlsAes128GcmSha256,
          CertificateVerifyRole.server,
          TranscriptHashAlgorithm.sha256,
          sha256.sha256(transcriptBytes),
        ),
        (
          CipherSuite.tlsAes256GcmSha384,
          CertificateVerifyRole.client,
          TranscriptHashAlgorithm.sha384,
          sha384.sha384(transcriptBytes),
        ),
      ];

      for (final (suite, role, algorithm, expectedHash) in cases) {
        final transcript = _selectedTranscript(suite, transcriptBytes);
        final snapshot = transcript.snapshot();
        final output = Uint8List.fromList(
          List<int>.filled(maximumInputLength + 7, 0xa5),
        );
        final bound = bindCertificateVerifyTranscript(
          transcript,
          role,
          output,
        );

        expect(identical(bound.transcript, transcript), isTrue);
        expect(bound.snapshot, snapshot);
        expect(bound.input.role, role);
        expect(bound.input.transcriptHashAlgorithm, algorithm);

        final input = bound.input.asBytes;
        expect(input.sublist(0, 64), List<int>.filled(64, 0x20));
        expect(input.sublist(64, 97), role.context);
        expect(input[97], 0);
        expect(input.sublist(98), expectedHash);
        final inputLength = input.length;
        expect(
          output.sublist(inputLength),
          List<int>.filled(output.length - inputLength, 0xa5),
        );
      }
    });

    test('short output fails before caller storage changes', () {
      for (final suite in [
        CipherSuite.tlsAes128GcmSha256,
        CipherSuite.tlsAes256GcmSha384,
      ]) {
        final transcript = _selectedTranscript(
          suite,
          Uint8List.fromList('bounded transcript'.codeUnits),
        );
        final required =
            transcript.snapshot().asBytes().length == 32 ? 130 : 146;
        final output = Uint8List.fromList(
          List<int>.filled(required - 1, 0xa5),
        );
        final before = Uint8List.fromList(output);

        try {
          bindCertificateVerifyTranscript(
            transcript,
            CertificateVerifyRole.server,
            output,
          );
          fail('expected an error');
        } on InputError catch (error) {
          expect(error, InputError.outputTooShort);
        }
        expect(output, before);
      }
    });

    test('authorized scheme hashing retains the exact bound transcript input',
        () {
      final transcript = _selectedTranscript(
        CipherSuite.tlsChacha20Poly1305Sha256,
        Uint8List.fromList(
          'selected transcript prefix through Certificate'.codeUnits,
        ),
      );

      for (final scheme in [
        SignatureScheme.rsaPssRsaeSha256,
        SignatureScheme.rsaPssRsaeSha384,
        SignatureScheme.rsaPssRsaeSha512,
      ]) {
        final output = Uint8List(maximumInputLength);
        final bound = bindCertificateVerifyTranscript(
          transcript,
          CertificateVerifyRole.server,
          output,
        );
        final hashed = hashTranscriptBoundCertificateVerifyInput(
          _authorized(scheme),
          bound,
        );

        expect(identical(hashed.boundInput, bound), isTrue);
        expect(
          identical(hashed.hashedInput.input, bound.input),
          isTrue,
        );
        expect(hashed.hashedInput.authorizedScheme.scheme, scheme);

        final Uint8List expected;
        switch (scheme) {
          case SignatureScheme.rsaPssRsaeSha256:
            expected = sha256.sha256(bound.input.asBytes);
          case SignatureScheme.rsaPssRsaeSha384:
            expected = sha384.sha384(bound.input.asBytes);
          case SignatureScheme.rsaPssRsaeSha512:
            expected = sha512.sha512(bound.input.asBytes);
        }
        expect(hashed.hashedInput.digest().asBytes, expected);
        expect(
          '$hashed',
          'HashedTranscriptBoundCertificateVerifyInput',
        );
      }
    });

    test('diagnostics retain no transcript or framed input bytes', () {
      final transcript = _selectedTranscript(
        CipherSuite.tlsAes128GcmSha256,
        Uint8List.fromList('caller marker 223 should remain absent'.codeUnits),
      );
      final output = Uint8List(maximumInputLength);
      final bound = bindCertificateVerifyTranscript(
        transcript,
        CertificateVerifyRole.server,
        output,
      );

      final debug = '$bound';
      expect(debug, 'TranscriptBoundCertificateVerifyInput');
      expect(debug.contains('223'), isFalse);
      expect(debug.contains('server CertificateVerify'), isFalse);
    });

    test('verifies all three signatures and retains outer transcript proof',
        () {
      final encodedKey = _decodeHex(_publicKeySpkiHex);
      final key = _validatedKey(encodedKey);

      final cases = [
        (
          SignatureScheme.rsaPssRsaeSha256,
          _sha256SignatureHex,
          223,
          route.Tls13Sha256SignatureLimits(
            sig256.RsaPssSha256SignatureLimits(300, 300),
          ),
        ),
        (
          SignatureScheme.rsaPssRsaeSha384,
          _sha384SignatureHex,
          207,
          route.Tls13Sha384SignatureLimits(
            sig384.RsaPssSha384SignatureLimits(300, 300),
          ),
        ),
        (
          SignatureScheme.rsaPssRsaeSha512,
          _sha512SignatureHex,
          191,
          route.Tls13Sha512SignatureLimits(
            sig512.RsaPssSha512SignatureLimits(300, 300),
          ),
        ),
      ];

      for (final (scheme, signatureHex, scratchLength, limits) in cases) {
        final transcript = _selectedTranscript(
          CipherSuite.tlsChacha20Poly1305Sha256,
          _verifyTranscriptBytes,
        );
        final output = Uint8List(maximumInputLength);
        final bound = bindCertificateVerifyTranscript(
          transcript,
          CertificateVerifyRole.server,
          output,
        );
        final hashed = hashTranscriptBoundCertificateVerifyInput(
          _authorized(scheme),
          bound,
        );
        final signature = _decodeHex(signatureHex);
        final message = CertificateVerifyMessage(scheme.wireId, signature);
        final scratch = Uint8List.fromList(
          List<int>.filled(scratchLength, 0xa5),
        );

        final verified = verifyTranscriptBoundCertificateVerify(
          hashed,
          message,
          key,
          scratch,
          limits,
        );

        expect(identical(verified.hashedInput, hashed), isTrue);
        expect(
          identical(
            verified.verification.hashedInput,
            hashed.hashedInput,
          ),
          isTrue,
        );
        expect(verified.verification.signature.message, message);
        expect(
          verified.verification.signature.publicKey.modulus,
          key.modulus,
        );
        expect(
          '$verified',
          'VerifiedTranscriptBoundCertificateVerify',
        );
      }
    });

    test(
        'rejects message or limits substitution before scratch mutation and redacts',
        () {
      final encodedKey = _decodeHex(_publicKeySpkiHex);
      final key = _validatedKey(encodedKey);
      final transcript = _selectedTranscript(
        CipherSuite.tlsChacha20Poly1305Sha256,
        _verifyTranscriptBytes,
      );
      final output = Uint8List(maximumInputLength);
      final bound = bindCertificateVerifyTranscript(
        transcript,
        CertificateVerifyRole.server,
        output,
      );
      final hashed = hashTranscriptBoundCertificateVerifyInput(
        _authorized(SignatureScheme.rsaPssRsaeSha256),
        bound,
      );
      final signature = _decodeHex(_sha256SignatureHex);
      final wrongMessage = CertificateVerifyMessage(
        SignatureScheme.rsaPssRsaeSha384.wireId,
        signature,
      );
      final correctMessage = CertificateVerifyMessage(
        SignatureScheme.rsaPssRsaeSha256.wireId,
        signature,
      );
      final scratch = Uint8List.fromList(List<int>.filled(223, 0xa5));
      final before = Uint8List.fromList(scratch);

      try {
        verifyTranscriptBoundCertificateVerify(
          hashed,
          wrongMessage,
          key,
          scratch,
          route.Tls13Sha256SignatureLimits(
            sig256.RsaPssSha256SignatureLimits(300, 300),
          ),
        );
        fail('expected an error');
      } on certverify.Tls13RsaPssCertificateVerifyError catch (error) {
        expect(
          error.kind,
          const certverify.SignatureRoutingFailure(
            route.SignatureSchemeMismatch(),
          ),
        );
      }
      expect(scratch, before);

      try {
        verifyTranscriptBoundCertificateVerify(
          hashed,
          correctMessage,
          key,
          scratch,
          route.Tls13Sha384SignatureLimits(
            sig384.RsaPssSha384SignatureLimits(300, 300),
          ),
        );
        fail('expected an error');
      } on certverify.Tls13RsaPssCertificateVerifyError catch (error) {
        expect(
          error.kind,
          const certverify.SignatureRoutingFailure(
            route.LimitsProfileMismatch(),
          ),
        );
      }
      expect(scratch, before);

      // NOTE: the reference checks both struct-`Debug` and
      // `Display` renderings; Dart carries the `Display` text
      // (single rendering channel) and the differential pins
      // the struct-`Debug` forms independently.
      final wrongMessageError = _expectVerifyError(
        hashed,
        wrongMessage,
        key,
        Uint8List.fromList(List<int>.filled(223, 0xa5)),
        route.Tls13Sha256SignatureLimits(
          sig256.RsaPssSha256SignatureLimits(300, 300),
        ),
      );
      final wrongLimitsError = _expectVerifyError(
        hashed,
        correctMessage,
        key,
        Uint8List.fromList(List<int>.filled(223, 0xa5)),
        route.Tls13Sha384SignatureLimits(
          sig384.RsaPssSha384SignatureLimits(300, 300),
        ),
      );
      for (final diagnostic in [
        '$wrongMessageError',
        '$wrongLimitsError',
      ]) {
        expect(
          diagnostic.contains(String.fromCharCodes(_verifyTranscriptBytes)),
          isFalse,
        );
        expect(
            diagnostic.contains(_sha256SignatureHex.substring(0, 32)), isFalse);
      }
    });

    test('changed selected transcript invalidates signature', () {
      final encodedKey = _decodeHex(_publicKeySpkiHex);
      final key = _validatedKey(encodedKey);
      final transcript = _selectedTranscript(
        CipherSuite.tlsChacha20Poly1305Sha256,
        Uint8List.fromList(
          'selected transcript prefix through Certificate!'.codeUnits,
        ),
      );
      final output = Uint8List(maximumInputLength);
      final bound = bindCertificateVerifyTranscript(
        transcript,
        CertificateVerifyRole.server,
        output,
      );
      final hashed = hashTranscriptBoundCertificateVerifyInput(
        _authorized(SignatureScheme.rsaPssRsaeSha256),
        bound,
      );
      final signature = _decodeHex(_sha256SignatureHex);
      final message = CertificateVerifyMessage(
        SignatureScheme.rsaPssRsaeSha256.wireId,
        signature,
      );
      final scratch = Uint8List.fromList(List<int>.filled(223, 0xa5));

      try {
        verifyTranscriptBoundCertificateVerify(
          hashed,
          message,
          key,
          scratch,
          route.Tls13Sha256SignatureLimits(
            sig256.RsaPssSha256SignatureLimits(300, 300),
          ),
        );
        fail('expected an error');
      } on certverify.Tls13RsaPssCertificateVerifyError catch (error) {
        expect(
          error.kind,
          isA<certverify.SignatureRoutingFailure>().having(
            (kind) => kind.kind,
            'routing kind',
            isA<route.Sha256VerificationFailure>(),
          ),
        );
        expect(
            '$error'.contains(_sha256SignatureHex.substring(0, 32)), isFalse);
      }
    });

    test('authenticated exact body advances the owned transcript once', () {
      final encodedKey = _decodeHex(_publicKeySpkiHex);
      final key = _validatedKey(encodedKey);
      final scheme = SignatureScheme.rsaPssRsaeSha256;
      final signature = _decodeHex(_sha256SignatureHex);
      final body = _certificateVerifyBody(scheme, signature);
      final transcript = _selectedTranscript(
        CipherSuite.tlsChacha20Poly1305Sha256,
        _verifyTranscriptBytes,
      );
      final beforeSnapshot = transcript.snapshot();
      final expectedTranscript = _selectedTranscript(
        CipherSuite.tlsChacha20Poly1305Sha256,
        _verifyTranscriptBytes,
      );
      final signedInputOutput = Uint8List(maximumInputLength);
      final handshakeOutput = Uint8List.fromList(
        List<int>.filled(4 + body.length + 7, 0xa5),
      );
      final scratch = Uint8List.fromList(List<int>.filled(223, 0xa5));

      final verified = verifyAndAdvanceOwnedCertificateVerifyTranscript(
        transcript,
        CertificateVerifyRole.server,
        _authorized(scheme),
        body,
        key,
        signedInputOutput,
        handshakeOutput,
        scratch,
        route.Tls13Sha256SignatureLimits(
          sig256.RsaPssSha256SignatureLimits(300, 300),
        ),
      );

      final encodedLength = 4 + body.length;
      expect(handshakeOutput.sublist(0, 4), [15, 0, 1, 4]);
      expect(
        handshakeOutput.sublist(4, encodedLength),
        Uint8List.sublistView(body, 0, body.length),
      );
      expect(
        handshakeOutput.sublist(encodedLength),
        List<int>.filled(7, 0xa5),
      );
      expectedTranscript.update(
        Uint8List.sublistView(handshakeOutput, 0, encodedLength),
      );

      expect(verified.beforeSnapshot, beforeSnapshot);
      expect(verified.afterSnapshot, expectedTranscript.snapshot());
      expect(
        verified.transcript.snapshot(),
        expectedTranscript.snapshot(),
      );
      expect(
        verified.transcript.observedBytes,
        _verifyTranscriptBytes.length + encodedLength,
      );
      expect(verified.role, CertificateVerifyRole.server);
      expect(verified.authorizedScheme.scheme, scheme);
      expect(identical(verified.certificateVerifyBody, body), isTrue);
      expect(verified.publicKey, key);
      expect(verified.encodedHandshakeLength, encodedLength);
      expect(
        '$verified',
        'OwnedVerifiedCertificateVerifyTranscript',
      );
    });

    test('malformed body fails before output mutation and redacts', () {
      final encodedKey = _decodeHex(_publicKeySpkiHex);
      final key = _validatedKey(encodedKey);
      final transcript = _selectedTranscript(
        CipherSuite.tlsChacha20Poly1305Sha256,
        _verifyTranscriptBytes,
      );
      final malformedBody = Uint8List.fromList([0x08, 0x04, 0x00, 0x02, 0xaa]);
      final signedInputOutput = Uint8List.fromList(
        List<int>.filled(maximumInputLength, 0xa5),
      );
      final handshakeOutput = Uint8List.fromList(List<int>.filled(32, 0xa5));
      final scratch = Uint8List.fromList(List<int>.filled(223, 0xa5));

      try {
        verifyAndAdvanceOwnedCertificateVerifyTranscript(
          transcript,
          CertificateVerifyRole.server,
          _authorized(SignatureScheme.rsaPssRsaeSha256),
          malformedBody,
          key,
          signedInputOutput,
          handshakeOutput,
          scratch,
          route.Tls13Sha256SignatureLimits(
            sig256.RsaPssSha256SignatureLimits(300, 300),
          ),
        );
        fail('expected an error');
      } on CertificateVerifyTranscriptAdvanceError catch (error) {
        expect(
          error.kind,
          const MessageFraming(SignatureLengthMismatch()),
        );
      }
      expect(
        signedInputOutput,
        List<int>.filled(maximumInputLength, 0xa5),
      );
      expect(handshakeOutput, List<int>.filled(32, 0xa5));
      expect(scratch, List<int>.filled(223, 0xa5));
      // NOTE: see the redaction note above; the differential
      // pins the struct-`Debug` form.
      try {
        verifyAndAdvanceOwnedCertificateVerifyTranscript(
          _selectedTranscript(
            CipherSuite.tlsChacha20Poly1305Sha256,
            _verifyTranscriptBytes,
          ),
          CertificateVerifyRole.server,
          _authorized(SignatureScheme.rsaPssRsaeSha256),
          Uint8List.fromList(malformedBody),
          key,
          Uint8List(maximumInputLength),
          Uint8List(32),
          Uint8List(223),
          route.Tls13Sha256SignatureLimits(
            sig256.RsaPssSha256SignatureLimits(300, 300),
          ),
        );
        fail('expected an error');
      } on CertificateVerifyTranscriptAdvanceError catch (error) {
        expect('$error'.contains('aa'), isFalse);
      }
    });

    test(
        'invalid signature fails before handshake framing or transcript admission',
        () {
      final encodedKey = _decodeHex(_publicKeySpkiHex);
      final key = _validatedKey(encodedKey);
      final scheme = SignatureScheme.rsaPssRsaeSha256;
      final signature = _decodeHex(_sha256SignatureHex);
      final body = _certificateVerifyBody(scheme, signature);
      body[4] ^= 1;
      final transcript = _selectedTranscript(
        CipherSuite.tlsChacha20Poly1305Sha256,
        _verifyTranscriptBytes,
      );
      final signedInputOutput = Uint8List(maximumInputLength);
      final handshakeOutput = Uint8List.fromList(
        List<int>.filled(4 + body.length, 0xa5),
      );
      final beforeHandshakeOutput = Uint8List.fromList(handshakeOutput);
      final scratch = Uint8List.fromList(List<int>.filled(223, 0xa5));

      try {
        verifyAndAdvanceOwnedCertificateVerifyTranscript(
          transcript,
          CertificateVerifyRole.server,
          _authorized(scheme),
          body,
          key,
          signedInputOutput,
          handshakeOutput,
          scratch,
          route.Tls13Sha256SignatureLimits(
            sig256.RsaPssSha256SignatureLimits(300, 300),
          ),
        );
        fail('expected an error');
      } on CertificateVerifyTranscriptAdvanceError catch (error) {
        expect(
          error.kind,
          isA<AdvanceSignatureVerification>().having(
            (kind) => kind.kind,
            'cert verify kind',
            isA<certverify.SignatureRoutingFailure>().having(
              (kind) => kind.kind,
              'routing kind',
              isA<route.Sha256VerificationFailure>(),
            ),
          ),
        );
      }
      expect(handshakeOutput, beforeHandshakeOutput);
      // NOTE: see the redaction note above.
      try {
        verifyAndAdvanceOwnedCertificateVerifyTranscript(
          _selectedTranscript(
            CipherSuite.tlsChacha20Poly1305Sha256,
            _verifyTranscriptBytes,
          ),
          CertificateVerifyRole.server,
          _authorized(scheme),
          body,
          key,
          Uint8List(maximumInputLength),
          Uint8List(4 + body.length),
          Uint8List(223),
          route.Tls13Sha256SignatureLimits(
            sig256.RsaPssSha256SignatureLimits(300, 300),
          ),
        );
        fail('expected an error');
      } on CertificateVerifyTranscriptAdvanceError catch (error) {
        expect(
          '$error'.contains(String.fromCharCodes(_verifyTranscriptBytes)),
          isFalse,
        );
        expect(
            '$error'.contains(_sha256SignatureHex.substring(0, 32)), isFalse);
      }
    });

    test('short handshake storage withholds authenticated transcript state',
        () {
      final encodedKey = _decodeHex(_publicKeySpkiHex);
      final key = _validatedKey(encodedKey);
      final scheme = SignatureScheme.rsaPssRsaeSha256;
      final signature = _decodeHex(_sha256SignatureHex);
      final body = _certificateVerifyBody(scheme, signature);
      final transcript = _selectedTranscript(
        CipherSuite.tlsChacha20Poly1305Sha256,
        _verifyTranscriptBytes,
      );
      final signedInputOutput = Uint8List(maximumInputLength);
      final handshakeOutput = Uint8List.fromList(
        List<int>.filled(3 + body.length, 0xa5),
      );
      final beforeHandshakeOutput = Uint8List.fromList(handshakeOutput);
      final scratch = Uint8List.fromList(List<int>.filled(223, 0xa5));

      try {
        verifyAndAdvanceOwnedCertificateVerifyTranscript(
          transcript,
          CertificateVerifyRole.server,
          _authorized(scheme),
          body,
          key,
          signedInputOutput,
          handshakeOutput,
          scratch,
          route.Tls13Sha256SignatureLimits(
            sig256.RsaPssSha256SignatureLimits(300, 300),
          ),
        );
        fail('expected an error');
      } on CertificateVerifyTranscriptAdvanceError catch (error) {
        expect(
          error.kind,
          const AdvanceHandshakeFraming(HandshakeErrorKind.outputTooSmall),
        );
      }
      expect(handshakeOutput, beforeHandshakeOutput);
    });

    test('transcript limit failure withholds partially advanced state', () {
      final encodedKey = _decodeHex(_publicKeySpkiHex);
      final key = _validatedKey(encodedKey);
      final scheme = SignatureScheme.rsaPssRsaeSha256;
      final signature = _decodeHex(_sha256SignatureHex);
      final body = _certificateVerifyBody(scheme, signature);
      final transcript = _selectedTranscriptWithLimit(
        CipherSuite.tlsChacha20Poly1305Sha256,
        _verifyTranscriptBytes,
        _verifyTranscriptBytes.length,
      );
      final signedInputOutput = Uint8List(maximumInputLength);
      final handshakeOutput = Uint8List.fromList(
        List<int>.filled(4 + body.length, 0xa5),
      );
      final scratch = Uint8List.fromList(List<int>.filled(223, 0xa5));

      try {
        verifyAndAdvanceOwnedCertificateVerifyTranscript(
          transcript,
          CertificateVerifyRole.server,
          _authorized(scheme),
          body,
          key,
          signedInputOutput,
          handshakeOutput,
          scratch,
          route.Tls13Sha256SignatureLimits(
            sig256.RsaPssSha256SignatureLimits(300, 300),
          ),
        );
        fail('expected an error');
      } on CertificateVerifyTranscriptAdvanceError catch (error) {
        expect(
          error.kind,
          const AdvanceTranscript(TranscriptErrorKind.transcriptLimitExceeded),
        );
      }
      expect(handshakeOutput.sublist(0, 4), [15, 0, 1, 4]);
      expect(handshakeOutput.sublist(4), body);
    });

    test('finished authenticates the exact post certificate verify snapshot',
        () {
      final encodedKey = _decodeHex(_publicKeySpkiHex);
      final key = _validatedKey(encodedKey);
      final scheme = SignatureScheme.rsaPssRsaeSha256;
      final signature = _decodeHex(_sha256SignatureHex);
      final body = _certificateVerifyBody(scheme, signature);
      final certificateVerify = _authenticatedAdvancedTranscript(body, key);
      final expectedBefore = certificateVerify.beforeSnapshot;
      final expectedAfter = certificateVerify.afterSnapshot;
      final suite = certificateVerify.transcript.selectedSuite;

      final finishedKey = _withFinishedKey(suite, FinishedRole.server);
      final verifyData = _validVerifyData(
        finishedKey,
        certificateVerify.transcript,
      );
      final continuity = verifyFinishedAfterOwnedCertificateVerify(
        certificateVerify,
        finishedKey,
        verifyData,
      );

      expect(
        continuity.beforeCertificateVerifySnapshot,
        expectedBefore,
      );
      expect(
        continuity.afterCertificateVerifySnapshot,
        expectedAfter,
      );
      expect(continuity.finished.snapshot, expectedAfter);
      expect(
        continuity.finished.transcript.snapshot(),
        expectedAfter,
      );
      expect(
        continuity.finished.verification.transcriptHash,
        expectedAfter.asBytes(),
      );
      expect(continuity.role, CertificateVerifyRole.server);
      expect(
        continuity.finished.verification.role,
        FinishedRole.server,
      );
      expect(continuity.authorizedScheme.scheme, scheme);
      expect(identical(continuity.certificateVerifyBody, body), isTrue);
      expect(continuity.publicKey, key);
      expect(
        continuity.encodedCertificateVerifyLength,
        4 + body.length,
      );
      expect(
        '$continuity',
        'OwnedVerifiedCertificateVerifyFinishedContinuity',
      );
    });

    test('finished sender role must match certificate verify role', () {
      final encodedKey = _decodeHex(_publicKeySpkiHex);
      final key = _validatedKey(encodedKey);
      final signature = _decodeHex(_sha256SignatureHex);
      final body = _certificateVerifyBody(
        SignatureScheme.rsaPssRsaeSha256,
        signature,
      );
      final certificateVerify = _authenticatedAdvancedTranscript(body, key);
      final suite = certificateVerify.transcript.selectedSuite;

      final finishedKey = _withFinishedKey(suite, FinishedRole.client);
      try {
        verifyFinishedAfterOwnedCertificateVerify(
          certificateVerify,
          finishedKey,
          Uint8List(0),
        );
        fail('expected an error');
      } on CertificateVerifyFinishedContinuityError catch (error) {
        expect(error.kind, const EndpointRoleMismatch());
      }
    });

    test('finished suite substitution fails before peer length processing', () {
      final encodedKey = _decodeHex(_publicKeySpkiHex);
      final key = _validatedKey(encodedKey);
      final signature = _decodeHex(_sha256SignatureHex);
      final body = _certificateVerifyBody(
        SignatureScheme.rsaPssRsaeSha256,
        signature,
      );
      final certificateVerify = _authenticatedAdvancedTranscript(body, key);
      final otherSuite = _selectedSuite(CipherSuite.tlsAes128GcmSha256);

      final finishedKey = _withFinishedKey(otherSuite, FinishedRole.server);
      try {
        verifyFinishedAfterOwnedCertificateVerify(
          certificateVerify,
          finishedKey,
          Uint8List(0),
        );
        fail('expected an error');
      } on CertificateVerifyFinishedContinuityError catch (error) {
        expect(
          error.kind,
          const ContinuityFinished(
            finished.TranscriptBoundFinishedErrorKind.cipherSuiteMismatch,
          ),
        );
      }
    });

    test('invalid finished data consumes continuity state and redacts', () {
      final encodedKey = _decodeHex(_publicKeySpkiHex);
      final key = _validatedKey(encodedKey);
      final signature = _decodeHex(_sha256SignatureHex);
      final body = _certificateVerifyBody(
        SignatureScheme.rsaPssRsaeSha256,
        signature,
      );
      final certificateVerify = _authenticatedAdvancedTranscript(body, key);
      final suite = certificateVerify.transcript.selectedSuite;

      final finishedKey = _withFinishedKey(suite, FinishedRole.server);
      final verifyData = _validVerifyData(
        finishedKey,
        certificateVerify.transcript,
      );
      verifyData[0] ^= 1;
      try {
        verifyFinishedAfterOwnedCertificateVerify(
          certificateVerify,
          finishedKey,
          verifyData,
        );
        fail('expected an error');
      } on CertificateVerifyFinishedContinuityError catch (error) {
        expect(
          error.kind,
          const ContinuityFinished(
            finished.TranscriptBoundFinishedErrorKind.verifyDataMismatch,
          ),
        );
        // NOTE: see the redaction note above.
        expect(
          '$error'.contains(String.fromCharCodes(_verifyTranscriptBytes)),
          isFalse,
        );
        expect(
            '$error'.contains(_sha256SignatureHex.substring(0, 32)), isFalse);
      }
    });

    test('source binds only snapshots to keys', () {
      final source = File(
        'lib/src/tls13_certificate_verify_transcript_binding.dart',
      ).readAsStringSync();
      expect(source.contains('bindCertificateVerifyTranscript'), isTrue);
      expect(
        source.contains('verifyFinishedAfterOwnedCertificateVerify'),
        isTrue,
      );
      for (final forbidden in [
        'transcript(',
        'selectSuite(',
        'parseHandshake',
        'certificate(',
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

certverify.Tls13RsaPssCertificateVerifyError _expectVerifyError(
  HashedTranscriptBoundCertificateVerifyInput hashed,
  CertificateVerifyMessage message,
  ValidatedRsaPublicKey key,
  Uint8List scratch,
  route.Tls13RsaPssSignatureLimits limits,
) {
  try {
    verifyTranscriptBoundCertificateVerify(
      hashed,
      message,
      key,
      scratch,
      limits,
    );
    fail('expected an error');
  } on certverify.Tls13RsaPssCertificateVerifyError catch (error) {
    return error;
  }
}
