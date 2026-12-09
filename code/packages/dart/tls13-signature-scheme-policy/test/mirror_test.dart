/// Mirror tests for `coding_adventures_tls13_signature_scheme_policy`:
/// the reference
/// `tls13-signature-scheme-policy/tests/tls13_signature_scheme_policy.rs`
/// suite, ported 1:1.
///
/// One adaptation: the reference pins both `Debug`
/// (`UnknownSignatureScheme`) and `Display` for its error type,
/// but Dart has a single rendering channel, so `toString`
/// carries the `Display` text (the user-facing one, per lane
/// convention).
library;

import 'package:coding_adventures_tls13_signature_scheme_policy/tls13_signature_scheme_policy.dart';
import 'package:test/test.dart';

const schemes = [
  SignatureScheme.rsaPssRsaeSha256,
  SignatureScheme.rsaPssRsaeSha384,
  SignatureScheme.rsaPssRsaeSha512,
];

void main() {
  test('wire_identifiers_round_trip_exactly', () {
    const wireIds = [0x0804, 0x0805, 0x0806];
    for (var i = 0; i < schemes.length; i++) {
      expect(schemes[i].wireId, wireIds[i]);
      expect(SignatureScheme.fromWireId(wireIds[i]), schemes[i]);
    }
  });

  test('parameters_bind_hash_mgf_salt_and_rsae_key_form', () {
    final cases = [
      (SignatureScheme.rsaPssRsaeSha256, SignatureHash.sha256, 32),
      (SignatureScheme.rsaPssRsaeSha384, SignatureHash.sha384, 48),
      (SignatureScheme.rsaPssRsaeSha512, SignatureHash.sha512, 64),
    ];
    for (final (scheme, hash, length) in cases) {
      final parameters = scheme.parameters;
      expect(parameters.scheme, scheme);
      expect(parameters.messageHash, hash);
      expect(parameters.mgf1Hash, hash);
      expect(parameters.saltLength, length);
      expect(parameters.publicKeyAlgorithm, PublicKeyAlgorithm.rsaEncryption);
      expect(hash.outputLength, length);
    }
  });

  test('policy_preserves_preference_order_and_authorizes_members', () {
    final allowed = [
      SignatureScheme.rsaPssRsaeSha512,
      SignatureScheme.rsaPssRsaeSha256,
    ];
    final policy = SignatureSchemePolicy(allowed);

    expect(policy.orderedSchemes, allowed);
    final selected = policy.select(0x0804);
    expect(selected.scheme, SignatureScheme.rsaPssRsaeSha256);
    expect(selected.parameters, selected.scheme.parameters);
  });

  test('policy_rejects_empty_and_duplicate_allowlists', () {
    expect(() => SignatureSchemePolicy([]), throwsA(const EmptyPolicy()));
    final duplicate = [
      SignatureScheme.rsaPssRsaeSha256,
      SignatureScheme.rsaPssRsaeSha384,
      SignatureScheme.rsaPssRsaeSha256,
    ];
    expect(() => SignatureSchemePolicy(duplicate),
        throwsA(const DuplicateSignatureScheme()));
  });

  test('policy_rejects_known_but_disallowed_schemes', () {
    final allowed = [SignatureScheme.rsaPssRsaeSha256];
    try {
      SignatureSchemePolicy(allowed).select(0x0805);
      fail('expected DisallowedSignatureScheme');
    } on PolicyError catch (e) {
      expect(e, const DisallowedSignatureScheme());
    }
  });

  test('unsupported_and_barred_scheme_families_fail_closed', () {
    for (final wireId in [
      0x0000, // anonymous / unassigned here
      0x0403, // ECDSA P-256 SHA-256
      0x0807, // Ed25519
      0x0809, // RSA-PSS with RSASSA-PSS public-key OID
      0x0201, // legacy RSA PKCS #1 SHA-1
      0xFFFF, // u16::MAX
    ]) {
      expect(() => SignatureScheme.fromWireId(wireId),
          throwsA(const UnknownSignatureScheme()));
    }
  });

  test('errors_are_stable_and_retain_no_wire_identifier', () {
    try {
      SignatureScheme.fromWireId(0x7d7d);
      fail('expected UnknownSignatureScheme');
    } on PolicyError catch (e) {
      expect(e.toString(), 'unknown TLS 1.3 signature scheme');
      expect(e.toString(), isNot(contains('32125')));
    }

    final cases = [
      (const EmptyPolicy(), 'empty TLS 1.3 signature-scheme policy'),
      (const DuplicateSignatureScheme(), 'duplicate TLS 1.3 signature scheme'),
      (
        const DisallowedSignatureScheme(),
        'TLS 1.3 signature scheme is not allowed'
      ),
    ];
    for (final (kind, message) in cases) {
      expect(kind.toString(), message);
    }
  });

  test('public_registry_count_matches_the_closed_enum', () {
    expect(supportedSignatureSchemeCount, schemes.length);
    expect(supportedSignatureSchemeCount, SignatureScheme.values.length);
  });
}
