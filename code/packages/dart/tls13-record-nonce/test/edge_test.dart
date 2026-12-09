/// Edge tests: exact diagnostics, value semantics, layout
/// pins, policy edges, and state isolation.
library;

import 'dart:typed_data';

import 'package:coding_adventures_tls13_record_nonce/tls13_record_nonce.dart';
import 'package:test/test.dart';

void main() {
  test('error_message_text', () {
    expect(const InvalidIvLength().toString(), 'invalid TLS record IV length');
    expect(const InvalidRecordLimit().toString(), 'invalid TLS record limit');
    expect(const StaticIvLengthMismatch().toString(),
        'TLS static IV length mismatch');
    expect(const OutputLengthMismatch().toString(),
        'TLS nonce output length mismatch');
    expect(
        const SequenceExhausted().toString(), 'TLS record sequence exhausted');
  });

  test('policy_reservation_and_error_value_semantics', () {
    expect(NoncePolicy(12, 2), NoncePolicy(12, 2));
    expect(NoncePolicy(12, 2).hashCode, NoncePolicy(12, 2).hashCode);
    expect(NoncePolicy(12, 2), isNot(NoncePolicy(13, 2)));
    expect(NoncePolicy(12, 2), isNot(NoncePolicy(12, 3)));
    expect(NoncePolicy(12, 2) == 'policy', isFalse);
    expect(NoncePolicy(12, 2).toString(),
        'NoncePolicy { iv_length: 12, record_limit: 2 }');

    final policy = NoncePolicy(12, 4);
    final state = RecordNonceSequence(policy);
    final iv = Uint8List(12);
    final output = Uint8List(12);
    final first = state.reserveNextNonce(iv, output);
    final twin = RecordNonceSequence(policy);
    final same = twin.reserveNextNonce(iv, Uint8List(12));
    expect(first, same);
    expect(first.hashCode, same.hashCode);
    expect(first.toString(), 'ReservedNonce { sequence_number: 0 }');
    expect(first, isNot(state.reserveNextNonce(iv, output)));
    expect(first == 'reservation', isFalse);

    expect(
        state.toString(),
        'RecordNonceSequence { policy: NoncePolicy { iv_length: 12, '
        'record_limit: 4 }, next_sequence: 2 }');

    expect(const InvalidIvLength(), const InvalidIvLength());
    expect(const InvalidRecordLimit(), const InvalidRecordLimit());
    expect(const StaticIvLengthMismatch(), const StaticIvLengthMismatch());
    expect(const OutputLengthMismatch(), const OutputLengthMismatch());
    expect(const SequenceExhausted(), const SequenceExhausted());
    expect(const InvalidIvLength(), isNot(const InvalidRecordLimit()));
    expect(const StaticIvLengthMismatch(), isNot(const OutputLengthMismatch()));
    expect(const InvalidIvLength().hashCode, const InvalidIvLength().hashCode);
    expect(const InvalidRecordLimit().hashCode,
        const InvalidRecordLimit().hashCode);
    expect(const StaticIvLengthMismatch().hashCode,
        const StaticIvLengthMismatch().hashCode);
    expect(const OutputLengthMismatch().hashCode,
        const OutputLengthMismatch().hashCode);
    expect(
        const SequenceExhausted().hashCode, const SequenceExhausted().hashCode);
  });

  test('network_order_layout_and_left_padding', () {
    // Behavioral mirror of the reference `write_nonce` unit test
    // through the public API: small sequences pin the tail lanes,
    // and a 64K run pins the first multi-byte carry with the
    // padding region untouched. (Higher lanes need 2^24+
    // reservations; the uniform XOR loop covers them by the same
    // code.)
    final policy = NoncePolicy(12, 70000);
    final state = RecordNonceSequence(policy);
    final iv = Uint8List(12);
    final output = Uint8List(12);

    state.reserveNextNonce(iv, output);
    expect(output, orderedEquals(List<int>.filled(12, 0)));

    state.reserveNextNonce(iv, output);
    expect(output.sublist(0, 11), orderedEquals(List<int>.filled(11, 0)));
    expect(output[11], 1);

    for (var sequence = 2; sequence < 65536; sequence++) {
      state.reserveNextNonce(iv, output);
    }
    state.reserveNextNonce(iv, output);
    expect(output, orderedEquals([0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0]));
    expect(state.recordsUsed, 65537);
    expect(state.remainingRecords, 70000 - 65537);
  });

  test('policy_edges', () {
    expect(minIvLength, 8);
    expect(maxIvLength, 255);
    expect(() => NoncePolicy(-1, 1), throwsA(const InvalidIvLength()));
    expect(() => NoncePolicy(8, -1), throwsA(const InvalidRecordLimit()));
    expect(NoncePolicy(8, 1).ivLength, 8);
    expect(
        NoncePolicy(255, 9223372036854775807).recordLimit, 9223372036854775807);
  });

  test('states_advance_independently', () {
    final policy = NoncePolicy(12, 10);
    final first = RecordNonceSequence(policy);
    final second = RecordNonceSequence(policy);
    final iv = Uint8List(12);
    final output = Uint8List(12);

    first.reserveNextNonce(iv, output);
    first.reserveNextNonce(iv, output);
    second.reserveNextNonce(iv, output);

    expect(first.recordsUsed, 2);
    expect(first.remainingRecords, 8);
    expect(second.recordsUsed, 1);
    expect(second.remainingRecords, 9);
    expect(first.policy, policy);
    expect(second.policy, policy);
  });
}
