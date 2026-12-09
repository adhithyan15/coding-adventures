/// Edge tests: value semantics, out-of-range wire ids, borrowed
/// policies, duplicate positions, and selection coverage.
library;

import 'package:coding_adventures_tls13_signature_scheme_policy/tls13_signature_scheme_policy.dart';
import 'package:test/test.dart';

void main() {
  test('error_value_semantics', () {
    expect(const UnknownSignatureScheme(), const UnknownSignatureScheme());
    expect(const EmptyPolicy(), const EmptyPolicy());
    expect(const DuplicateSignatureScheme(), const DuplicateSignatureScheme());
    expect(
        const DisallowedSignatureScheme(), const DisallowedSignatureScheme());
    expect(const UnknownSignatureScheme(), isNot(const EmptyPolicy()));
    expect(const UnknownSignatureScheme().hashCode,
        const UnknownSignatureScheme().hashCode);
    expect(const EmptyPolicy().hashCode, const EmptyPolicy().hashCode);
    expect(const DuplicateSignatureScheme().hashCode,
        const DuplicateSignatureScheme().hashCode);
    expect(const DisallowedSignatureScheme().hashCode,
        const DisallowedSignatureScheme().hashCode);
  });

  test('parameters_value_semantics', () {
    final a = SignatureScheme.rsaPssRsaeSha256.parameters;
    final b = SignatureScheme.rsaPssRsaeSha256.parameters;
    expect(a, b);
    expect(a.hashCode, b.hashCode);
    expect(a, isNot(SignatureScheme.rsaPssRsaeSha384.parameters));
    expect(a, isNot('parameters'));
  });

  test('policy_value_semantics', () {
    final a = SignatureSchemePolicy(
        [SignatureScheme.rsaPssRsaeSha256, SignatureScheme.rsaPssRsaeSha512]);
    final b = SignatureSchemePolicy(
        [SignatureScheme.rsaPssRsaeSha256, SignatureScheme.rsaPssRsaeSha512]);
    expect(a, b);
    expect(a.hashCode, b.hashCode);
    // Order matters.
    expect(
        a,
        isNot(SignatureSchemePolicy([
          SignatureScheme.rsaPssRsaeSha512,
          SignatureScheme.rsaPssRsaeSha256
        ])));
    expect(a, isNot(SignatureSchemePolicy([SignatureScheme.rsaPssRsaeSha256])));
    expect(a, isNot('a policy'));
  });

  test('authorized_value_semantics', () {
    final policy = SignatureSchemePolicy(SignatureScheme.values);
    final a = policy.select(0x0804);
    final b = policy.select(0x0804);
    expect(a, b);
    expect(a.hashCode, b.hashCode);
    expect(a, isNot(policy.select(0x0805)));
    expect(a, isNot('authorized'));
  });

  test('out_of_u16_wire_ids_fail_closed', () {
    // The reference's match-all arm rejects everything else;
    // values outside `u16` take the same path (no ArgumentError:
    // the function is total over Dart ints by construction).
    for (final wireId in [-1, -0x0804, 0x10000, 0x7FFFFFFFFFFFFFFF]) {
      expect(() => SignatureScheme.fromWireId(wireId),
          throwsA(const UnknownSignatureScheme()));
    }
  });

  test('policy_borrows_its_entries', () {
    final allowed = [SignatureScheme.rsaPssRsaeSha256];
    final policy = SignatureSchemePolicy(allowed);
    // No copy: mutating the source list is visible, exactly like
    // the reference's borrow.
    allowed.add(SignatureScheme.rsaPssRsaeSha512);
    expect(policy.orderedSchemes.length, 2);
  });

  test('duplicates_detected_at_every_position', () {
    final one = SignatureScheme.rsaPssRsaeSha256;
    final two = SignatureScheme.rsaPssRsaeSha384;
    final three = SignatureScheme.rsaPssRsaeSha512;
    for (final allowed in [
      [one, one],
      [one, two, one],
      [one, two, three, two],
      [one, two, three, three],
    ]) {
      expect(() => SignatureSchemePolicy(allowed),
          throwsA(const DuplicateSignatureScheme()));
    }
  });

  test('every_scheme_selectable_from_full_policy', () {
    final policy = SignatureSchemePolicy(SignatureScheme.values);
    for (final scheme in SignatureScheme.values) {
      final selected = policy.select(scheme.wireId);
      expect(selected.scheme, scheme);
      expect(selected.parameters, scheme.parameters);
    }
  });

  test('select_checks_recognition_before_membership', () {
    // Unknown id under any policy: Unknown, not Disallowed.
    final policy = SignatureSchemePolicy(SignatureScheme.values);
    expect(
        () => policy.select(0x0403), throwsA(const UnknownSignatureScheme()));
  });

  test('single_member_policies', () {
    for (final scheme in SignatureScheme.values) {
      final policy = SignatureSchemePolicy([scheme]);
      expect(policy.select(scheme.wireId).scheme, scheme);
      for (final other in SignatureScheme.values) {
        if (other == scheme) {
          continue;
        }
        expect(() => policy.select(other.wireId),
            throwsA(const DisallowedSignatureScheme()));
      }
    }
  });

  test('hash_output_lengths', () {
    expect(SignatureHash.sha256.outputLength, 32);
    expect(SignatureHash.sha384.outputLength, 48);
    expect(SignatureHash.sha512.outputLength, 64);
    expect(SignatureHash.values.length, 3);
    expect(PublicKeyAlgorithm.values.length, 1);
  });
}
