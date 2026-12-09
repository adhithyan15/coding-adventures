/// Edge tests for `tls13_retry_key_schedule_binding`:
/// byte-exact renderings (the differential re-verifies the
/// full spellings against the reference binary) and error
/// equality. Binding behavior itself is covered by the mirrors
/// (the only constructible chains live in the fixture).
library;

import 'package:coding_adventures_tls13_key_schedule/tls13_key_schedule.dart';
import 'package:coding_adventures_tls13_retry_key_schedule_binding/tls13_retry_key_schedule_binding.dart';
import 'package:test/test.dart';

void main() {
  group('edges', () {
    test('errors carry reference spellings', () {
      final errors = <RetryKeyScheduleBindingError, String>{
        const MessageProofMismatch(): 'MessageProofMismatch',
        const BindingCipherSuiteMismatch(): 'CipherSuiteMismatch',
        const KeyScheduleFailure(KeyScheduleError.emptySharedSecret):
            'KeySchedule(EmptySharedSecret)',
        const KeyScheduleFailure(KeyScheduleError.sharedSecretTooLong):
            'KeySchedule(SharedSecretTooLong)',
        const KeyScheduleFailure(KeyScheduleError.unsupportedParameters):
            'KeySchedule(UnsupportedParameters)',
        const KeyScheduleFailure(KeyScheduleError.derivationFailed):
            'KeySchedule(DerivationFailed)',
      };
      for (final entry in errors.entries) {
        expect(entry.key.debugName, entry.value);
      }
      expect(
        '${const MessageProofMismatch()}',
        'TLS 1.3 retry transcript and shared secret use different message proofs',
      );
      expect(
        '${const BindingCipherSuiteMismatch()}',
        'TLS 1.3 retry transcript and base-secret storage use different cipher suites',
      );
      // The KeySchedule Display is inner-independent by
      // construction; pin two leaves to prove it.
      expect(
        '${const KeyScheduleFailure(KeyScheduleError.emptySharedSecret)}',
        'TLS 1.3 retry base-secret derivation failed',
      );
      expect(
        '${const KeyScheduleFailure(KeyScheduleError.derivationFailed)}',
        'TLS 1.3 retry base-secret derivation failed',
      );
    });

    test('errors compare by category and payload', () {
      expect(
        const MessageProofMismatch(),
        const MessageProofMismatch(),
      );
      expect(
        const MessageProofMismatch() == const BindingCipherSuiteMismatch(),
        isFalse,
      );
      expect(
        const MessageProofMismatch() == 'MessageProofMismatch',
        isFalse,
      );
      expect(
        const MessageProofMismatch().hashCode,
        const MessageProofMismatch().hashCode,
      );
      expect(
        const BindingCipherSuiteMismatch(),
        const BindingCipherSuiteMismatch(),
      );
      expect(
        const BindingCipherSuiteMismatch() == const MessageProofMismatch(),
        isFalse,
      );
      expect(
        const BindingCipherSuiteMismatch().hashCode,
        const BindingCipherSuiteMismatch().hashCode,
      );
      const left = KeyScheduleFailure(KeyScheduleError.emptySharedSecret);
      const right = KeyScheduleFailure(KeyScheduleError.emptySharedSecret);
      const other = KeyScheduleFailure(KeyScheduleError.derivationFailed);
      expect(left, right);
      expect(left.hashCode, right.hashCode);
      expect(left == other, isFalse);
      expect(left == const MessageProofMismatch(), isFalse);
      expect(left == 'KeySchedule', isFalse);
    });
  });
}
