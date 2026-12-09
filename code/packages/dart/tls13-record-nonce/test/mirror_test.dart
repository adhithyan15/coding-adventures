/// Mirror tests for `coding_adventures_tls13_record_nonce`:
/// the reference
/// `tls13-record-nonce/tests/tls13_record_nonce.rs`
/// suite, ported 1:1.
library;

import 'dart:typed_data';

import 'package:coding_adventures_tls13_record_nonce/tls13_record_nonce.dart';
import 'package:test/test.dart';

const _maxInt64 = 9223372036854775807;

void main() {
  test('policy_accepts_closed_iv_bounds_and_nonzero_limits', () {
    final minimum = NoncePolicy(minIvLength, 1);
    expect(minimum.ivLength, minIvLength);
    expect(minimum.recordLimit, 1);

    // The reference drives the ceiling with `u64::MAX`, which
    // Dart's `int` cannot represent; the ported scenario uses the
    // int64 ceiling instead, where every behavior matches exactly.
    final maximum = NoncePolicy(maxIvLength, _maxInt64);
    expect(maximum.ivLength, maxIvLength);
    expect(maximum.recordLimit, _maxInt64);
  });

  test('policy_rejects_lengths_outside_the_work_bound', () {
    expect(() => NoncePolicy(7, 1), throwsA(const InvalidIvLength()));
    expect(() => NoncePolicy(maxIvLength + 1, 1),
        throwsA(const InvalidIvLength()));
    expect(
        () => NoncePolicy(minIvLength, 0), throwsA(const InvalidRecordLimit()));
  });

  test('first_nonce_is_the_static_iv_and_second_xors_one', () {
    final policy = NoncePolicy(12, 2);
    final state = RecordNonceSequence(policy);
    final staticIv = Uint8List.fromList(List<int>.filled(12, 0xa5));
    final output = Uint8List(12);

    final first = state.reserveNextNonce(staticIv, output);
    expect(first.sequenceNumber, 0);
    expect(output, orderedEquals(staticIv));
    expect(state.recordsUsed, 1);
    expect(state.remainingRecords, 1);

    final second = state.reserveNextNonce(staticIv, output);
    expect(second.sequenceNumber, 1);
    final expected = List<int>.filled(12, 0xa5);
    expected[11] = 0xa4;
    expect(output, orderedEquals(expected));
    expect(state.recordsUsed, 2);
    expect(state.remainingRecords, 0);
  });

  test('eight_byte_iv_uses_the_entire_network_order_sequence', () {
    final policy = NoncePolicy(8, 2);
    final state = RecordNonceSequence(policy);
    final staticIv = Uint8List.fromList(List<int>.filled(8, 0xff));
    final output = Uint8List(8);

    state.reserveNextNonce(staticIv, output);
    state.reserveNextNonce(staticIv, output);

    expect(output,
        orderedEquals([0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xfe]));
  });

  test('longer_iv_preserves_the_left_padding_region', () {
    final policy = NoncePolicy(16, 2);
    final state = RecordNonceSequence(policy);
    final staticIv = Uint8List.fromList(List<int>.filled(16, 0x3c));
    final output = Uint8List(16);

    state.reserveNextNonce(staticIv, output);
    state.reserveNextNonce(staticIv, output);

    expect(output.sublist(0, 15), orderedEquals(List<int>.filled(15, 0x3c)));
    expect(output[15], 0x3d);
  });

  test('exhaustion_leaves_output_and_state_unchanged', () {
    final policy = NoncePolicy(12, 1);
    final state = RecordNonceSequence(policy);
    final staticIv = Uint8List.fromList(List<int>.filled(12, 0x11));
    final output = Uint8List(12);
    state.reserveNextNonce(staticIv, output);
    output.fillRange(0, output.length, 0x77);

    expect(() => state.reserveNextNonce(staticIv, output),
        throwsA(const SequenceExhausted()));
    expect(output, orderedEquals(List<int>.filled(12, 0x77)));
    expect(state.recordsUsed, 1);
  });

  test('length_failures_leave_output_and_state_unchanged', () {
    final policy = NoncePolicy(12, 1);
    final state = RecordNonceSequence(policy);
    final output = Uint8List.fromList(List<int>.filled(12, 0x77));

    expect(
        () => state.reserveNextNonce(
            Uint8List.fromList(List<int>.filled(11, 0x11)), output),
        throwsA(const StaticIvLengthMismatch()));
    expect(output, orderedEquals(List<int>.filled(12, 0x77)));
    expect(state.recordsUsed, 0);

    final shortOutput = Uint8List.fromList(List<int>.filled(11, 0x66));
    expect(
        () => state.reserveNextNonce(
            Uint8List.fromList(List<int>.filled(12, 0x11)), shortOutput),
        throwsA(const OutputLengthMismatch()));
    expect(shortOutput, orderedEquals(List<int>.filled(11, 0x66)));
    expect(state.recordsUsed, 0);
  });

  test('public_inputs_are_validated_before_the_exhaustion_shortcut', () {
    final policy = NoncePolicy(12, 1);
    final state = RecordNonceSequence(policy);
    final staticIv = Uint8List.fromList(List<int>.filled(12, 0x11));
    final output = Uint8List(12);
    state.reserveNextNonce(staticIv, output);

    final unchanged = Uint8List.fromList(List<int>.filled(12, 0x44));
    expect(
        () => state.reserveNextNonce(
            Uint8List.fromList(List<int>.filled(11, 0x11)), unchanged),
        throwsA(const StaticIvLengthMismatch()));
    expect(unchanged, orderedEquals(List<int>.filled(12, 0x44)));
    expect(state.recordsUsed, 1);
  });

  test('separate_states_begin_at_zero', () {
    final policy = NoncePolicy(12, 1);
    final reading = RecordNonceSequence(policy);
    final writing = RecordNonceSequence(policy);
    final staticIv = Uint8List.fromList(List<int>.filled(12, 0x22));
    final readNonce = Uint8List(12);
    final writeNonce = Uint8List(12);

    final read = reading.reserveNextNonce(staticIv, readNonce);
    final write = writing.reserveNextNonce(staticIv, writeNonce);

    expect(read.sequenceNumber, 0);
    expect(write.sequenceNumber, 0);
    expect(readNonce, orderedEquals(writeNonce));
  });

  test('errors_are_stable_and_redacted', () {
    final cases = [
      (const InvalidIvLength(), 'invalid TLS record IV length'),
      (const InvalidRecordLimit(), 'invalid TLS record limit'),
      (const StaticIvLengthMismatch(), 'TLS static IV length mismatch'),
      (const OutputLengthMismatch(), 'TLS nonce output length mismatch'),
      (const SequenceExhausted(), 'TLS record sequence exhausted'),
    ];

    for (final (error, display) in cases) {
      expect(error.toString(), display);
    }
  });
}
