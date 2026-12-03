// Tests for coding_adventures_resp_protocol (DT23).
//
// Part 1 mirrors the sibling suites: wire encodings with exact bytes and
// consumed counts, command-array round-trips, inline commands, incremental
// buffering, and pipelined streams. Part 2 pins the null forms, nesting,
// binary safety (CRLF bytes inside bulk payloads), and truncation (null,
// never throw, on every prefix). Part 3 is the malformed battery: every
// corrupt shape must throw RespDecodeError, and strict integer parsing must
// reject trailing garbage. Part 4 runs a seeded fuzz round-trip sweep.

import 'dart:convert';
import 'dart:io';
import 'dart:math';
import 'dart:typed_data';

import 'package:coding_adventures_resp_protocol/coding_adventures_resp_protocol.dart';
import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';

String wireOf(Uint8List bytes) => latin1.decode(bytes);

void _expectThrows<E extends Object>(void Function() fn) {
  try {
    fn();
  } on E {
    return;
  }
  throw BootstrapAssertionError('expected $E to be thrown');
}

void _expectRespEqual(RespValue? actual, RespValue expected) {
  expect(actual == expected).toBeTruthy();
}

void _expectRespListEqual(List<RespValue> actual, List<RespValue> expected) {
  expect(actual.length).toEqual(expected.length);
  for (var i = 0; i < expected.length; i++) {
    expect(actual[i] == expected[i]).toBeTruthy();
  }
}

Future<void> main(List<String> args) async {
  final suite = Suite()
    ..add('reference/encodes_and_decodes_resp2_values', (ctx) {
      final ok = decode(encode(simpleString('OK')))!;
      _expectRespEqual(ok.value, simpleString('OK'));
      expect(ok.consumed).toEqual(5);
      expect(wireOf(encode(simpleString('OK')))).toEqual('+OK\r\n');

      final err = decode(encode(errorValue('ERR boom')))!;
      _expectRespEqual(err.value, errorValue('ERR boom'));
      expect(err.consumed).toEqual(11);
      expect(wireOf(encode(errorValue('ERR boom')))).toEqual('-ERR boom\r\n');

      final num = decode(encode(integer(42)))!;
      _expectRespEqual(num.value, integer(42));
      expect(num.consumed).toEqual(5);
      expect(wireOf(encode(integer(42)))).toEqual(':42\r\n');

      final bulk = decode(encode(bulkString('foo')))!;
      _expectRespEqual(bulk.value, bulkString('foo'));
      expect(bulk.consumed).toEqual(9);
      expect(wireOf(encode(bulkString('foo')))).toEqual('\$3\r\nfoo\r\n');
      return const Pass();
    })
    ..add('reference/round_trips_command_arrays', (ctx) {
      final frame = array([
        bulkString('SET'),
        bulkString('counter'),
        bulkString('1'),
      ]);
      final wire = encode(frame);
      final back = decode(wire)!;
      _expectRespEqual(back.value, frame);
      expect(back.consumed).toEqual(wire.length);
      return const Pass();
    })
    ..add('reference/decodes_inline_commands_and_blank_lines', (ctx) {
      final ping = decode('PING\r\n')!;
      _expectRespEqual(ping.value, array([bulkString('PING')]));
      expect(ping.consumed).toEqual(6);
      final blank = decode('   \r\n')!;
      _expectRespEqual(blank.value, array([]));
      expect(blank.consumed).toEqual(5);
      final multi = decode('SET  key   value\r\n')!;
      _expectRespEqual(
        multi.value,
        array([bulkString('SET'), bulkString('key'), bulkString('value')]),
      );
      return const Pass();
    })
    ..add('reference/supports_incremental_buffering', (ctx) {
      final decoder = RespDecoder();
      decoder.feed('*2\r\n\$4\r\nPING\r\n\$5\r\nhello\r\n');
      expect(decoder.hasMessage()).toBeTruthy();
      _expectRespEqual(
        decoder.getMessage(),
        array([bulkString('PING'), bulkString('hello')]),
      );
      expect(decoder.hasMessage()).toBeFalsy();
      return const Pass();
    })
    ..add('reference/decodes_multiple_concatenated_messages', (ctx) {
      final bytes = encode(simpleString('OK'));
      final combined = Uint8List(bytes.length * 2);
      combined.setRange(0, bytes.length, bytes);
      combined.setRange(bytes.length, combined.length, bytes);
      final result = decodeAll(combined);
      _expectRespListEqual(result.values, [
        simpleString('OK'),
        simpleString('OK'),
      ]);
      expect(result.consumed).toEqual(combined.length);
      return const Pass();
    })
    ..add('nulls_and_binary/null_bulk_strings_and_arrays_round_trip', (ctx) {
      expect(wireOf(encode(bulkString(null)))).toEqual('\$-1\r\n');
      expect(wireOf(encode(array(null)))).toEqual('*-1\r\n');
      final nullBulk = decode('\$-1\r\n')!;
      _expectRespEqual(nullBulk.value, bulkString(null));
      expect(nullBulk.consumed).toEqual(5);
      final nullArray = decode('*-1\r\n')!;
      _expectRespEqual(nullArray.value, array(null));
      expect(nullArray.consumed).toEqual(5);
      return const Pass();
    })
    ..add('nulls_and_binary/empty_bulk_strings_and_arrays_are_not_null', (ctx) {
      final emptyBulk = decode(encode(bulkString('')))!;
      _expectRespEqual(emptyBulk.value, bulkString(Uint8List(0)));
      expect((emptyBulk.value as RespBulkString).value).not.toBeNull();
      final emptyArray = decode(encode(array([])))!;
      _expectRespEqual(emptyArray.value, array([]));
      expect(wireOf(encode(array([])))).toEqual('*0\r\n');
      return const Pass();
    })
    ..add('nulls_and_binary/nested_arrays_round_trip', (ctx) {
      final nested = array([
        array([integer(1), integer(2)]),
        array([]),
        array(null),
        bulkString('deep'),
      ]);
      final back = decode(encode(nested))!;
      _expectRespEqual(back.value, nested);
      expect(back.consumed).toEqual(encode(nested).length);
      return const Pass();
    })
    ..add('nulls_and_binary/bulk_payloads_may_contain_crlf_bytes', (ctx) {
      final payload = Uint8List.fromList([0x61, 0x0d, 0x0a, 0x62, 0x00, 0xff]);
      final back = decode(encode(bulkString(payload)))!;
      _expectRespEqual(back.value, bulkString(payload));
      return const Pass();
    })
    ..add('nulls_and_binary/negative_and_extreme_integers_round_trip', (ctx) {
      for (final n in [
        0,
        -1,
        -4223,
        9223372036854775807,
        -9223372036854775808,
      ]) {
        final back = decode(encode(integer(n)))!;
        _expectRespEqual(back.value, integer(n));
      }
      return const Pass();
    })
    ..add('nulls_and_binary/constructors_copy_caller_bytes', (ctx) {
      final buf = Uint8List.fromList([1, 2, 3]);
      final v = bulkString(buf);
      buf[0] = 9;
      expect((v.value as Uint8List)[0]).toEqual(1);
      return const Pass();
    })
    ..add('nulls_and_binary/bulkString_rejects_mistyped_values', (ctx) {
      _expectThrows<ArgumentError>(() => bulkString(42));
      return const Pass();
    })
    ..add('nulls_and_binary/value_equality_and_strings', (ctx) {
      expect(simpleString('a') == simpleString('a')).toBeTruthy();
      expect(simpleString('a') == simpleString('b')).toBeFalsy();
      expect(simpleString('a') == errorValue('a')).toBeFalsy();
      expect(errorValue('a') == errorValue('a')).toBeTruthy();
      expect(integer(1) == integer(1)).toBeTruthy();
      expect(integer(1) == integer(2)).toBeFalsy();
      expect(bulkString(null) == bulkString(null)).toBeTruthy();
      expect(bulkString('a') == bulkString(null)).toBeFalsy();
      expect(bulkString(null) == bulkString('a')).toBeFalsy();
      expect(
        bulkString(Uint8List.fromList([1])) ==
            bulkString(Uint8List.fromList([1, 2])),
      ).toBeFalsy();
      expect(array(null) == array(null)).toBeTruthy();
      expect(array([]) == array(null)).toBeFalsy();
      expect(array(null) == array([])).toBeFalsy();
      expect(array([integer(1)]) == array([integer(1), integer(2)]))
          .toBeFalsy();
      expect(simpleString('OK').toString()).toContain('OK');
      expect(errorValue('E').toString()).toContain('E');
      expect(integer(7).toString()).toContain('7');
      expect(bulkString('xy').toString()).toContain('2 bytes');
      expect(array([integer(1)]).toString()).toContain('1 items');
      expect(const RespDecodeError('m').toString()).toContain('m');
      expect(const RespEncodeError('m').toString()).toContain('m');
      expect(simpleString('a').hashCode).toEqual(simpleString('a').hashCode);
      expect(bulkString(null).hashCode).toEqual(bulkString(null).hashCode);
      expect(
        bulkString(Uint8List.fromList([1, 2])).hashCode,
      ).toEqual(bulkString(Uint8List.fromList([1, 2])).hashCode);
      expect(
        bulkString(Uint8List.fromList([1])).hashCode ==
            bulkString(Uint8List.fromList([1, 2])).hashCode,
      ).toBeFalsy();
      expect(
        array([integer(1)]).hashCode,
      ).toEqual(array([integer(1)]).hashCode);
      return const Pass();
    })
    ..add('truncation/every_prefix_of_frame_truncates_cleanly', (ctx) {
      final frame = array([
        bulkString('SET'),
        bulkString('counter'),
        bulkString('1'),
      ]);
      final wire = encode(frame);
      for (var len = 0; len < wire.length; len++) {
        final prefix = Uint8List.fromList(wire.sublist(0, len));
        expect(decode(prefix)).toBeNull();
      }
      _expectRespEqual(decode(wire)!.value, frame);
      return const Pass();
    })
    ..add('truncation/decodeAll_stops_at_truncation_with_partial_consumed', (
      ctx,
    ) {
      final first = encode(simpleString('OK'));
      final partial = Uint8List.fromList([0x24, 0x35, 0x0d]);
      final combined = Uint8List(first.length + partial.length);
      combined.setRange(0, first.length, first);
      combined.setRange(first.length, combined.length, partial);
      final result = decodeAll(combined);
      _expectRespListEqual(result.values, [simpleString('OK')]);
      expect(result.consumed).toEqual(first.length);
      return const Pass();
    })
    ..add('truncation/streaming_decoder_assembles_byte_by_byte', (ctx) {
      final wire = encode(array([bulkString('PING'), integer(7)]));
      final decoder = RespDecoder();
      for (var i = 0; i < wire.length - 1; i++) {
        decoder.feed(Uint8List.fromList([wire[i]]));
        expect(decoder.hasMessage()).toBeFalsy();
      }
      decoder.feed(Uint8List.fromList([wire[wire.length - 1]]));
      expect(decoder.hasMessage()).toBeTruthy();
      _expectRespEqual(
        decoder.getMessage(),
        array([bulkString('PING'), integer(7)]),
      );
      return const Pass();
    })
    ..add('truncation/decoder_decodeAll_drains_queue', (ctx) {
      final decoder = RespDecoder();
      final messages = decoder.decodeAll('+OK\r\n:1\r\n');
      _expectRespListEqual(messages, [simpleString('OK'), integer(1)]);
      expect(decoder.hasMessage()).toBeFalsy();
      _expectThrows<RespDecodeError>(() => decoder.getMessage());
      return const Pass();
    })
    ..add('malformed/bad_integers_lengths_and_framing', (ctx) {
      const bad = [
        ':\r\n',
        ':12ab\r\n',
        ': 12\r\n',
        ':+12\r\n',
        ':99999999999999999999999\r\n',
        ':\r\n',
        '\$x\r\n',
        '\$-2\r\n',
        '*-2\r\n',
        '*x\r\n',
        '\$3\r\nfoo',
      ];
      for (final input in bad.take(bad.length - 1)) {
        _expectThrows<RespDecodeError>(() => decode(input));
      }
      expect(decode(bad.last)).toBeNull();
      return const Pass();
    })
    ..add('malformed/missing_trailing_crlf_after_bulk_body', (ctx) {
      _expectThrows<RespDecodeError>(() => decode('\$3\r\nfooXX'));
      _expectThrows<RespDecodeError>(() => decode('\$3\r\nfoo\rX'));
      return const Pass();
    })
    ..add('malformed/feed_propagates_malformation_immediately', (ctx) {
      final decoder = RespDecoder();
      _expectThrows<RespDecodeError>(() => decoder.feed('\$-2\r\n'));
      return const Pass();
    })
    ..add('security/near_max_bulk_length_truncates_not_range_error', (ctx) {
      expect(decode('\$9223372036854775807\r\n')).toBeNull();
      expect(decode('\$999999999999999\r\n')).toBeNull();
      return const Pass();
    })
    ..add('security/excessive_nesting_throws_resp_decode_error', (ctx) {
      final deep = Uint8List.fromList(utf8.encode('${'*1\r\n' * 200}:1\r\n'));
      _expectThrows<RespDecodeError>(() => decode(deep));
      final shallow = Uint8List.fromList(utf8.encode('${'*1\r\n' * 10}:1\r\n'));
      final back = decode(shallow)!;
      var depth = 0;
      RespValue current = back.value;
      while (current is RespArray && current.value!.isNotEmpty) {
        depth++;
        current = current.value!.first;
      }
      expect(depth).toEqual(10);
      _expectRespEqual(current, integer(1));
      return const Pass();
    })
    ..add('security/non_utf8_line_bytes_throw_resp_decode_error', (ctx) {
      final cases = <Uint8List>[
        Uint8List.fromList([0x2b, 0xff, 0xfe, 0x0d, 0x0a]),
        Uint8List.fromList([0x3a, 0xff, 0x0d, 0x0a]),
        Uint8List.fromList([0x24, 0xff, 0x0d, 0x0a]),
        Uint8List.fromList([0x2a, 0xff, 0x0d, 0x0a]),
        Uint8List.fromList([0xff, 0x0d, 0x0a]),
      ];
      for (final input in cases) {
        _expectThrows<RespDecodeError>(() => decode(input));
      }
      return const Pass();
    })
    ..add('security/array_construction_copies_caller_list', (ctx) {
      final source = [integer(1)];
      final value = array(source);
      source.add(integer(2));
      _expectRespEqual(value, array([integer(1)]));
      expect((value.value as List).length).toEqual(1);
      return const Pass();
    })
    ..add('fuzz/512_generated_values_survive_encode_decode', (ctx) {
      final rng = Random(0xE59);
      RespValue genValue(int depth) {
        final kind = rng.nextInt(depth > 2 ? 4 : 5);
        switch (kind) {
          case 0:
            return simpleString('s${rng.nextInt(1000)}');
          case 1:
            return errorValue('E${rng.nextInt(100)}');
          case 2:
            return integer(rng.nextInt(1 << 31) * (rng.nextBool() ? 1 : -1));
          case 3:
            if (rng.nextInt(10) == 0) return bulkString(null);
            final len = rng.nextInt(24);
            return bulkString(
              Uint8List.fromList(List.generate(len, (_) => rng.nextInt(256))),
            );
          default:
            if (rng.nextInt(10) == 0) return array(null);
            final len = rng.nextInt(5);
            return array(List.generate(len, (_) => genValue(depth + 1)));
        }
      }

      for (var i = 0; i < 512; i++) {
        final value = genValue(0);
        final wire = encode(value);
        final back = decode(wire)!;
        _expectRespEqual(back.value, value);
        expect(back.consumed).toEqual(wire.length);
      }
      return const Pass();
    });

  exitCode = await runMain(suite, args);
}
