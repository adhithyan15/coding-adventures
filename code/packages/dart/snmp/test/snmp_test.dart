/// Reference mirrors and edge census for `coding_adventures_snmp`.
///
/// The `ref/` group transcribes the six Rust `#[test]`s one by one
/// (same vectors, same mutations, same assertions; the `response()` and
/// `unsignedBytes()` helpers are transcribed too). The remaining groups
/// pin OID text/arc/BER validation, the BER reader gates, integer
/// ranges, every correlation gate, all value tags, all 24 error
/// messages byte-for-byte, the RangeError integer boundaries, and the
/// value semantics of every type.
library;

import 'dart:io';

import 'package:coding_adventures_snmp/snmp.dart';
import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';

ObjectIdentifier oid(String value) => ObjectIdentifier.parse(value);

/// Minimal unsigned big-endian bytes with a leading zero when the high
/// bit is set (mirrors the Rust test helper).
List<int> unsignedBytes(BigInt value) {
  final hex = value.toRadixString(16).padLeft(2, '0');
  final padded = hex.length.isOdd ? '0$hex' : hex;
  final bytes = <int>[];
  for (var i = 0; i < padded.length; i += 2) {
    bytes.add(int.parse(padded.substring(i, i + 2), radix: 16));
  }
  final stripped = bytes.skipWhile((b) => b == 0).toList();
  final minimal = stripped.isEmpty ? [0] : stripped;
  if (minimal[0] & 0x80 != 0) return [0, ...minimal];
  return minimal;
}

List<int> signedBytes(int value) {
  final bytes = List<int>.generate(8, (i) => (value >> (8 * (7 - i))) & 0xff);
  var start = 0;
  while (start < 7 &&
      ((bytes[start] == 0 && bytes[start + 1] & 0x80 == 0) ||
          (bytes[start] == 0xff && bytes[start + 1] & 0x80 != 0))) {
    start += 1;
  }
  return bytes.sublist(start);
}

List<int> subidentifier(int value) {
  final reversed = [value & 0x7f];
  value >>= 7;
  while (value > 0) {
    reversed.add((value & 0x7f) | 0x80);
    value >>= 7;
  }
  return reversed.reversed.toList();
}

List<int> oidBytes(String text) {
  final arcs = text.split('.').map(int.parse).toList();
  return [
    ...subidentifier(arcs[0] * 40 + arcs[1]),
    for (var i = 2; i < arcs.length; i++) ...subidentifier(arcs[i]),
  ];
}

List<int> tlv(int tag, List<int> value) {
  if (value.length < 128) return [tag, value.length, ...value];
  final reversed = <int>[];
  var rest = value.length;
  while (rest > 0) {
    reversed.add(rest & 0xff);
    rest >>= 8;
  }
  final bytes = reversed.reversed.toList();
  return [tag, 0x80 | bytes.length, ...bytes, ...value];
}

/// Mirrors the Rust test `response()` helper.
List<int> response(
  List<int> community,
  int requestId,
  int status,
  int index,
  List<(ObjectIdentifier, int, List<int>)> values,
) {
  final bindings = <int>[];
  for (final (id, tag, value) in values) {
    final binding = <int>[];
    binding.addAll(tlv(0x06, oidBytes(id.toString())));
    binding.addAll(tlv(tag, value));
    bindings.addAll(tlv(0x30, binding));
  }
  final pdu = <int>[];
  pdu.addAll(tlv(0x02, signedBytes(requestId)));
  pdu.addAll(tlv(0x02, signedBytes(status)));
  pdu.addAll(tlv(0x02, signedBytes(index)));
  pdu.addAll(tlv(0x30, bindings));
  final message = <int>[];
  message.addAll(tlv(0x02, const [1]));
  message.addAll(tlv(0x04, community));
  message.addAll(tlv(0xa2, pdu));
  return tlv(0x30, message);
}

/// Throws unless [fn] raises the [SnmpError] equal to [want].
void expectError(void Function() fn, SnmpError want) {
  try {
    fn();
  } on SnmpError catch (e) {
    expect(e == want).toBeTruthy();
    expect(e.hashCode == want.hashCode).toBeTruthy();
    return;
  }
  throw StateError('expected $want, completed cleanly');
}

/// Throws unless [fn] raises a [RangeError].
void expectRangeError(void Function() fn) {
  try {
    fn();
  } on RangeError {
    return;
  }
  throw StateError('expected RangeError, completed cleanly');
}

bool hasWindow(List<int> haystack, List<int> needle) {
  outer:
  for (var i = 0; i + needle.length <= haystack.length; i++) {
    for (var j = 0; j < needle.length; j++) {
      if (haystack[i + j] != needle[j]) continue outer;
    }
    return true;
  }
  return false;
}

Future<void> main(List<String> args) async {
  final suite = Suite()
    ..add('ref/encodes-bounded-v2c-get-request', (_) {
      final request = GetRequest.create(7, [oid('1.3.6.1.2.1.1.3.0')]);
      final encoded = encodeGetRequest('monitor'.codeUnits, request);
      expect(encoded[0]).toEqual(0x30);
      expect(hasWindow(encoded, 'monitor'.codeUnits)).toBeTruthy();
      expect(encoded.contains(0xa0)).toBeTruthy();
      expect(encoded.sublist(encoded.length - 2)).toEqual([0x05, 0]);
      return const Pass();
    })
    ..add('ref/decodes-all-supported-response-values', (_) {
      final oids = [
        '1.3.6.1.2.1.1.3.0',
        '1.3.6.1.2.1.1.5.0',
        '1.3.6.1.2.1.4.20.1.1.1',
        '1.3.6.1.2.1.2.2.1.10.1',
        '1.3.6.1.2.1.2.2.1.5.1',
        '1.3.6.1.2.1.2.2.1.9.1',
        '1.3.6.1.2.1.31.1.1.1.6.1',
        '1.3.6.1.2.1.1.2.0',
      ].map(oid).toList();
      final request = GetRequest.create(91, oids);
      final encoded = response('secret'.codeUnits, 91, 0, 0, [
        (oids[0], 0x02, signedBytes(-4)),
        (oids[1], 0x04, 'node-a'.codeUnits),
        (oids[2], 0x40, [192, 168, 1, 4]),
        (oids[3], 0x41, unsignedBytes(BigInt.from(42))),
        (oids[4], 0x42, unsignedBytes(BigInt.from(1000))),
        (oids[5], 0x43, unsignedBytes(BigInt.from(12345))),
        (oids[6], 0x46, unsignedBytes(BigInt.parse('18446744073709551615'))),
        (oids[7], 0x06, oidBytes('1.3.6.1.4.1.9')),
      ]);
      final decoded = decodeGetResponse(encoded, 'secret'.codeUnits, request);
      final values = decoded.variableBindings.map((b) => b.value).toList();
      expect(values[0] == const SnmpInteger(-4)).toBeTruthy();
      expect(
        values[1] == SnmpOctetString('node-a'.codeUnits),
      ).toBeTruthy();
      expect(
        values[2] == const SnmpIpAddress([192, 168, 1, 4]),
      ).toBeTruthy();
      expect(values[3] == const SnmpCounter32(42)).toBeTruthy();
      expect(values[4] == const SnmpGauge32(1000)).toBeTruthy();
      expect(values[5] == const SnmpTimeTicks(12345)).toBeTruthy();
      expect(
        values[6] == SnmpCounter64(BigInt.parse('18446744073709551615')),
      ).toBeTruthy();
      expect(
        values[7] == SnmpObjectIdentifier(oid('1.3.6.1.4.1.9')),
      ).toBeTruthy();
      return const Pass();
    })
    ..add('ref/rejects-cross-request-responses', (_) {
      final requested = oid('1.3.6.1.2.1.1.3.0');
      final request = GetRequest.create(4, [requested]);
      final wrongCommunity = response('other'.codeUnits, 4, 0, 0, [
        (requested, 0x02, [1]),
      ]);
      expectError(
        () => decodeGetResponse(
          wrongCommunity,
          'secret'.codeUnits,
          request,
        ),
        const CommunityMismatch(),
      );
      final wrongId = response('secret'.codeUnits, 5, 0, 0, [
        (requested, 0x02, [1]),
      ]);
      expectError(
        () => decodeGetResponse(wrongId, 'secret'.codeUnits, request),
        const RequestIdMismatch(expected: 4, actual: 5),
      );
      final wrongOid = response('secret'.codeUnits, 4, 0, 0, [
        (oid('1.3.6.1.2.1.1.5.0'), 0x02, [1]),
      ]);
      expectError(
        () => decodeGetResponse(wrongOid, 'secret'.codeUnits, request),
        OidMismatch(
          index: 0,
          expected: requested,
          actual: oid('1.3.6.1.2.1.1.5.0'),
        ),
      );
      return const Pass();
    })
    ..add('ref/rejects-agent-errors-and-exception-values', (_) {
      final requested = oid('1.3.6.1.2.1.1.3.0');
      final request = GetRequest.create(4, [requested]);
      final error = response('secret'.codeUnits, 4, 2, 1, [
        (requested, 0x05, []),
      ]);
      expectError(
        () => decodeGetResponse(error, 'secret'.codeUnits, request),
        const AgentError(status: 2, index: 1),
      );
      final exception = response('secret'.codeUnits, 4, 0, 0, [
        (requested, 0x81, []),
      ]);
      expectError(
        () => decodeGetResponse(exception, 'secret'.codeUnits, request),
        const ExceptionValue(index: 0, tag: 0x81),
      );
      return const Pass();
    })
    ..add('ref/rejects-noncanonical-or-trailing-ber', (_) {
      final request = GetRequest.create(1, [oid('1.3.6.1.2.1.1.3.0')]);
      expectError(
        () => decodeGetResponse([0x30, 0x80, 0, 0], 'x'.codeUnits, request),
        const IndefiniteLength(),
      );
      expectError(
        () => decodeGetResponse([0x30, 0x81, 0x01, 0], 'x'.codeUnits, request),
        const NonCanonicalLength(),
      );
      final valid = response('x'.codeUnits, 1, 0, 0, [
        (oid('1.3.6.1.2.1.1.3.0'), 0x02, [1]),
      ]);
      expectError(
        () => decodeGetResponse([...valid, 0], 'x'.codeUnits, request),
        const TrailingData(),
      );
      return const Pass();
    })
    ..add('ref/validates-oid-and-request-bounds', (_) {
      expectError(
        () => ObjectIdentifier.parse('1.40.1'),
        const InvalidOid(
          'first arc must be 0..2 and second arc must be 0..39 when the first arc is 0 or 1',
        ),
      );
      expectError(
        () => ObjectIdentifier.parse('1.03.6'),
        const InvalidOid('OID arcs must use canonical decimal notation'),
      );
      expectError(
        () => ObjectIdentifier.parse('3.1'),
        const InvalidOid(
          'first arc must be 0..2 and second arc must be 0..39 when the first arc is 0 or 1',
        ),
      );
      expectError(
        () => GetRequest.create(0, [oid('1.3')]),
        const InvalidRequestId(0),
      );
      expectError(
        () => GetRequest.create(1, []),
        const InvalidOidCount(0),
      );
      expectError(
        () => GetRequest.create(1, List.filled(33, oid('1.3'))),
        const InvalidOidCount(33),
      );
      final one = GetRequest.create(1, [oid('1.3')]);
      expectError(
        () => encodeGetRequest([], one),
        const InvalidCommunityLength(0),
      );
      return const Pass();
    })
    ..add('edge/oid-text-validation', (_) {
      // One leading dot is stripped; the OID is the same.
      expect(oid('.1.3') == oid('1.3')).toBeTruthy();
      expect(oid('.1.3').toString()).toEqual('1.3');
      // A lone dot leaves no arcs.
      expectError(
        () => ObjectIdentifier.parse('.'),
        const InvalidOid('OID contains no arcs'),
      );
      expectError(
        () => ObjectIdentifier.parse(''),
        const InvalidOid('OID text must be non-empty and bounded'),
      );
      // 513 bytes of text exceeds the bound.
      expectError(
        () => ObjectIdentifier.parse('${'1' * 511}.3'),
        const InvalidOid('OID text must be non-empty and bounded'),
      );
      // Empty arcs and arc overflow.
      expectError(
        () => ObjectIdentifier.parse('1..3'),
        const InvalidOid('OID arcs must use canonical decimal notation'),
      );
      expectError(
        () => ObjectIdentifier.parse('1.4294967296'),
        const InvalidOid('OID arc is not a 32-bit unsigned integer'),
      );
      expectError(
        () => ObjectIdentifier.parse('1.-1'),
        const InvalidOid('OID arc is not a 32-bit unsigned integer'),
      );
      expectError(
        () => ObjectIdentifier.parse('1.3a'),
        const InvalidOid('OID arc is not a 32-bit unsigned integer'),
      );
      // Rust and Dart both accept a leading '+'.
      expect(oid('+1.3') == oid('1.3')).toBeTruthy();
      return const Pass();
    })
    ..add('edge/oid-arc-validation', (_) {
      expectError(
        () => ObjectIdentifier([1]),
        const InvalidOid('OID must contain between 2 and 128 arcs'),
      );
      expectError(
        () => ObjectIdentifier(List.filled(129, 1)),
        const InvalidOid('OID must contain between 2 and 128 arcs'),
      );
      expectError(
        () => ObjectIdentifier([0, 40]),
        const InvalidOid(
          'first arc must be 0..2 and second arc must be 0..39 when the first arc is 0 or 1',
        ),
      );
      // Second-arc ceiling under first arc 2: 2^32 - 81 passes,
      // 2^32 - 80 fails.
      expect(ObjectIdentifier([2, 4294967215]).toString())
          .toEqual('2.4294967215');
      expectError(
        () => ObjectIdentifier([2, 4294967216]),
        const InvalidOid(
          'second arc is too large for the first combined subidentifier',
        ),
      );
      expectRangeError(() => ObjectIdentifier([-1, 0]));
      expectRangeError(() => ObjectIdentifier([0, 4294967296]));
      // The arcs view is unmodifiable.
      try {
        oid('1.3').arcs.add(9);
        throw StateError('arcs view is mutable');
      } on UnsupportedError {
        // Expected.
      }
      return const Pass();
    })
    ..add('edge/ber-reader-gates', (_) {
      final request = GetRequest.create(1, [oid('1.3')]);
      // High-tag-form tags are rejected outright.
      expectError(
        () => decodeGetResponse([0x1f, 0x00], 'x'.codeUnits, request),
        const UnsupportedBerTag(0x1f),
      );
      // Truncated tag, length, and value.
      expectError(
        () => decodeGetResponse([], 'x'.codeUnits, request),
        const TruncatedBer(),
      );
      expectError(
        () => decodeGetResponse([0x30], 'x'.codeUnits, request),
        const TruncatedBer(),
      );
      expectError(
        () => decodeGetResponse([0x30, 0x02, 0x01], 'x'.codeUnits, request),
        const TruncatedBer(),
      );
      // More than 8 length octets overflows.
      expectError(
        () => decodeGetResponse(
          [0x30, 0x89, 1, 1, 1, 1, 1, 1, 1, 1, 1],
          'x'.codeUnits,
          request,
        ),
        const LengthOverflow(),
      );
      // A leading zero length octet is non-canonical.
      expectError(
        () => decodeGetResponse(
          [0x30, 0x82, 0x00, 0x80],
          'x'.codeUnits,
          request,
        ),
        const NonCanonicalLength(),
      );
      // A huge-but-valid length overruns the buffer.
      expectError(
        () => decodeGetResponse(
          [0x30, 0x84, 0x7f, 0x00, 0x00, 0x00],
          'x'.codeUnits,
          request,
        ),
        const TruncatedBer(),
      );
      // Wrong root tag reports the actual tag.
      expectError(
        () => decodeGetResponse([0x02, 0x01, 0x01], 'x'.codeUnits, request),
        const UnsupportedBerTag(0x02),
      );
      return const Pass();
    })
    ..add('edge/signed-integer-ranges', (_) {
      // i64 floor and ceiling through INTEGER bindings.
      final request = GetRequest.create(9, [oid('1.3')]);
      List<int> frame(List<int> intBytes) =>
          response('s'.codeUnits, 9, 0, 0, [(oid('1.3'), 0x02, intBytes)]);
      expect(
        decodeGetResponse(
              frame([0x80, 0, 0, 0, 0, 0, 0, 0]),
              's'.codeUnits,
              request,
            ).variableBindings[0].value ==
            const SnmpInteger(-9223372036854775808),
      ).toBeTruthy();
      expect(
        decodeGetResponse(
              frame([0x7f, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff]),
              's'.codeUnits,
              request,
            ).variableBindings[0].value ==
            const SnmpInteger(9223372036854775807),
      ).toBeTruthy();
      // Non-minimal encodings are rejected.
      expectError(
        () => decodeGetResponse(frame([0x00, 0x01]), 's'.codeUnits, request),
        const InvalidInteger(),
      );
      expectError(
        () => decodeGetResponse(frame([0xff, 0x80]), 's'.codeUnits, request),
        const InvalidInteger(),
      );
      // Nine bytes cannot be a signed integer.
      expectError(
        () => decodeGetResponse(
          frame(List.filled(9, 0)),
          's'.codeUnits,
          request,
        ),
        const IntegerOutOfRange(),
      );
      // A 5-byte request id exceeds i32.
      final bigId = response('s'.codeUnits, 9, 0, 0, [
        (oid('1.3'), 0x02, [1])
      ]);
      // One-byte community: request id TLV sits at bytes 10..13
      // ([0x02, 0x01, 0x09]); widen it to 5 value bytes.
      final wide = [
        ...bigId.sublist(0, 10),
        0x02,
        0x05,
        0x01,
        0x00,
        0x00,
        0x00,
        0x00,
        ...bigId.sublist(13),
      ];
      wide[1] += 4;
      wide[9] += 4;
      expectError(
        () => decodeGetResponse(wide, 's'.codeUnits, request),
        const IntegerOutOfRange(),
      );
      return const Pass();
    })
    ..add('edge/unsigned-integer-ranges', (_) {
      final request = GetRequest.create(9, [oid('1.3')]);
      List<int> frame(int tag, List<int> intBytes) =>
          response('s'.codeUnits, 9, 0, 0, [(oid('1.3'), tag, intBytes)]);
      // 9 bytes with a nonzero lead is out of range.
      expectError(
        () => decodeGetResponse(
          frame(0x46, [0x01, 0, 0, 0, 0, 0, 0, 0, 0]),
          's'.codeUnits,
          request,
        ),
        const IntegerOutOfRange(),
      );
      // Non-minimal leading zero is rejected.
      expectError(
        () => decodeGetResponse(
          frame(0x41, [0x00, 0x01]),
          's'.codeUnits,
          request,
        ),
        const InvalidInteger(),
      );
      // 2^32 does not fit Counter32.
      expectError(
        () => decodeGetResponse(
          frame(0x41, [0x01, 0x00, 0x00, 0x00, 0x00]),
          's'.codeUnits,
          request,
        ),
        const IntegerOutOfRange(),
      );
      // u32 ceiling parses.
      expect(
        decodeGetResponse(
              frame(0x42, [0x00, 0xff, 0xff, 0xff, 0xff]),
              's'.codeUnits,
              request,
            ).variableBindings[0].value ==
            const SnmpGauge32(4294967295),
      ).toBeTruthy();
      return const Pass();
    })
    ..add('edge/value-tag-matrix', (_) {
      final request = GetRequest.create(4, [oid('1.3.6.1.2.1.1.3.0')]);
      List<int> frame(int tag, List<int> value) => response(
            'secret'.codeUnits,
            4,
            0,
            0,
            [(oid('1.3.6.1.2.1.1.3.0'), tag, value)],
          );
      // Opaque and unknown tags are unsupported.
      expectError(
        () => decodeGetResponse(
          frame(0x44, [1]),
          'secret'.codeUnits,
          request,
        ),
        const UnsupportedValueTag(0x44),
      );
      expectError(
        () => decodeGetResponse(
          frame(0x45, [1]),
          'secret'.codeUnits,
          request,
        ),
        const UnsupportedValueTag(0x45),
      );
      // IP addresses must be exactly 4 bytes.
      expectError(
        () => decodeGetResponse(
          frame(0x40, [1, 2, 3]),
          'secret'.codeUnits,
          request,
        ),
        const UnsupportedValueTag(0x40),
      );
      // Non-empty exception values report InvalidNull ...
      expectError(
        () => decodeGetResponse(
          frame(0x80, [0]),
          'secret'.codeUnits,
          request,
        ),
        const InvalidNull(),
      );
      // ... but plain NULL skips the content check.
      expectError(
        () => decodeGetResponse(
          frame(0x05, [0]),
          'secret'.codeUnits,
          request,
        ),
        const ExceptionValue(index: 0, tag: 0x05),
      );
      expectError(
        () => decodeGetResponse(
          frame(0x82, []),
          'secret'.codeUnits,
          request,
        ),
        const ExceptionValue(index: 0, tag: 0x82),
      );
      return const Pass();
    })
    ..add('edge/size-and-count-gates', (_) {
      // Encode refuses oversize communities and oversize datagrams.
      final one = GetRequest.create(1, [oid('1.3')]);
      expectError(
        () => encodeGetRequest(List.filled(129, 0x41), one),
        const InvalidCommunityLength(129),
      );
      final big = ObjectIdentifier([
        2,
        0,
        ...List.filled(126, 268435455),
      ]);
      expectError(
        () => encodeGetRequest(
          [0x41],
          GetRequest.create(1, [big, big, big]),
        ),
        const DatagramTooLarge(actual: 1572, maximum: 1472),
      );
      // Community validation runs before request validation.
      final badId = GetRequest.unchecked(requestId: 0, oids: []);
      expectError(
        () => encodeGetRequest([], badId),
        const InvalidCommunityLength(0),
      );
      expectError(
        () => decodeGetResponse([], [], badId),
        const InvalidCommunityLength(0),
      );
      // Oversize datagrams are rejected on decode.
      expectError(
        () => decodeGetResponse(List.filled(1473, 0), [0x41], one),
        const DatagramTooLarge(actual: 1473, maximum: 1472),
      );
      // Oversize values are rejected before tag dispatch.
      final huge = response('s'.codeUnits, 1, 0, 0, [
        (oid('1.3'), 0x04, List.filled(1025, 0x41)),
      ]);
      expectError(
        () => decodeGetResponse(
          huge,
          's'.codeUnits,
          GetRequest.create(1, [oid('1.3')]),
        ),
        const ValueTooLarge(actual: 1025, maximum: 1024),
      );
      // Binding count gates: 0, 2, and the 33rd-push cap.
      final solo = GetRequest.create(1, [oid('1.3')]);
      final empty = response('s'.codeUnits, 1, 0, 0, []);
      expectError(
        () => decodeGetResponse(empty, 's'.codeUnits, solo),
        const VariableBindingCount(expected: 1, actual: 0),
      );
      final pair = response('s'.codeUnits, 1, 0, 0, [
        (oid('1.3'), 0x02, [1]),
        (oid('1.3'), 0x02, [2]),
      ]);
      expectError(
        () => decodeGetResponse(pair, 's'.codeUnits, solo),
        const VariableBindingCount(expected: 1, actual: 2),
      );
      final flood = response('s'.codeUnits, 1, 0, 0, [
        for (var i = 0; i < 33; i++) (oid('1.3'), 0x02, [1]),
      ]);
      expectError(
        () => decodeGetResponse(flood, 's'.codeUnits, solo),
        const VariableBindingCount(expected: 1, actual: 33),
      );
      return const Pass();
    })
    ..add('edge/correlation-gates', (_) {
      final request = GetRequest.create(4, [oid('1.3.6.1.2.1.1.3.0')]);
      // Non-GetResponse PDU tags report the tag.
      final getPdu = tlv(0x30, [
        ...tlv(0x02, [1]),
        ...tlv(0x04, 'x'.codeUnits),
        ...tlv(0xa0, [0x02, 0x01, 0x04]),
      ]);
      expectError(
        () => decodeGetResponse(getPdu, 'x'.codeUnits, request),
        const UnexpectedPdu(0xa0),
      );
      // A nonzero index alone is an agent error.
      final indexError = response('secret'.codeUnits, 4, 0, 5, [
        (oid('1.3.6.1.2.1.1.3.0'), 0x02, [1]),
      ]);
      expectError(
        () => decodeGetResponse(indexError, 'secret'.codeUnits, request),
        const AgentError(status: 0, index: 5),
      );
      // Bad versions report the decoded value.
      final badVersion = response('secret'.codeUnits, 4, 0, 0, [
        (oid('1.3.6.1.2.1.1.3.0'), 0x02, [1]),
      ]);
      badVersion[4] = 0;
      expectError(
        () => decodeGetResponse(badVersion, 'secret'.codeUnits, request),
        const InvalidVersion(0),
      );
      // Trailing bytes inside the PDU: append an INTEGER at the end
      // of the PDU value (the frame end) and fix both lengths.
      final pduTrailing = response('secret'.codeUnits, 4, 0, 0, [
        (oid('1.3.6.1.2.1.1.3.0'), 0x02, [1]),
      ]);
      final pduExtra = [...pduTrailing, 0x02, 0x01, 0x09];
      pduExtra[1] += 3;
      pduExtra[14] += 3;
      expectError(
        () => decodeGetResponse(pduExtra, 'secret'.codeUnits, request),
        const TrailingData(),
      );
      // Trailing bytes inside one binding.
      final bindTrailing = tlv(0x30, [
        ...tlv(0x02, [1]),
        ...tlv(0x04, 'secret'.codeUnits),
        ...tlv(0xa2, [
          ...tlv(0x02, [4]),
          ...tlv(0x02, [0]),
          ...tlv(0x02, [0]),
          ...tlv(0x30, [
            ...tlv(0x30, [
              ...tlv(0x06, oidBytes('1.3.6.1.2.1.1.3.0')),
              ...tlv(0x02, [1]),
              ...tlv(0x02, [2]),
            ]),
          ]),
        ]),
      ]);
      expectError(
        () => decodeGetResponse(bindTrailing, 'secret'.codeUnits, request),
        const TrailingData(),
      );
      return const Pass();
    })
    ..add('edge/oid-ber-validation', (_) {
      final request = GetRequest.create(4, [oid('1.3')]);
      List<int> frame(List<int> oidValue) => tlv(0x30, [
            ...tlv(0x02, [1]),
            ...tlv(0x04, [0x78]),
            ...tlv(0xa2, [
              ...tlv(0x02, [4]),
              ...tlv(0x02, [0]),
              ...tlv(0x02, [0]),
              ...tlv(0x30, [
                ...tlv(0x30, [
                  ...tlv(0x06, oidValue),
                  ...tlv(0x02, [1]),
                ]),
              ]),
            ]),
          ]);
      // Empty OID values are rejected.
      expectError(
        () => decodeGetResponse(frame([]), [0x78], request),
        const InvalidOid('OID BER value is empty'),
      );
      // 130 subidentifiers exceed the arc cap (127 trips it).
      expectError(
        () => decodeGetResponse(
          frame(List.filled(130, 0x01)),
          [0x78],
          request,
        ),
        const InvalidOid('OID contains too many arcs'),
      );
      // A 6-byte subidentifier overflows.
      expectError(
        () => decodeGetResponse(
          frame([0x81, 0x81, 0x81, 0x81, 0x81, 0x01]),
          [0x78],
          request,
        ),
        const InvalidOid('OID subidentifier overflow'),
      );
      // A leading 0x80 byte is non-canonical.
      expectError(
        () => decodeGetResponse(
          frame([0x80, 0x01]),
          [0x78],
          request,
        ),
        const InvalidOid('OID subidentifier is not canonical'),
      );
      // A truncated subidentifier reports truncation.
      expectError(
        () => decodeGetResponse(frame([0x81]), [0x78], request),
        const TruncatedBer(),
      );
      // A 2^64 - 1 length with a nonzero position overflows the sum.
      expectError(
        () => decodeGetResponse(
          [0x30, 0x88, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff],
          [0x78],
          request,
        ),
        const LengthOverflow(),
      );
      return const Pass();
    })
    ..add('edge/unsigned-empty-and-high-bit', (_) {
      final request = GetRequest.create(9, [oid('1.3')]);
      List<int> frame(int tag, List<int> intBytes) =>
          response('s'.codeUnits, 9, 0, 0, [(oid('1.3'), tag, intBytes)]);
      expectError(
        () => decodeGetResponse(frame(0x41, []), 's'.codeUnits, request),
        const IntegerOutOfRange(),
      );
      expectError(
        () => decodeGetResponse(frame(0x41, [0x80]), 's'.codeUnits, request),
        const IntegerOutOfRange(),
      );
      return const Pass();
    })
    ..add('edge/decode-revalidates-requests', (_) {
      final bytes = response('s'.codeUnits, 1, 0, 0, [
        (oid('1.3'), 0x02, [1])
      ]);
      // Unchecked requests skip construction checks but decode and
      // encode re-validate.
      final badId = GetRequest.unchecked(requestId: 0, oids: [oid('1.3')]);
      expectError(
        () => decodeGetResponse(bytes, 's'.codeUnits, badId),
        const InvalidRequestId(0),
      );
      expectError(
        () => encodeGetRequest('s'.codeUnits, badId),
        const InvalidRequestId(0),
      );
      final empty = GetRequest.unchecked(requestId: 1, oids: []);
      expectError(
        () => decodeGetResponse(bytes, 's'.codeUnits, empty),
        const InvalidOidCount(0),
      );
      expectRangeError(
        () => GetRequest.unchecked(requestId: 0x80000000, oids: [oid('1.3')]),
      );
      expectRangeError(
        () => GetRequest.unchecked(requestId: -0x80000001, oids: [oid('1.3')]),
      );
      return const Pass();
    })
    ..add('edge/all-error-messages-byte-exact', (_) {
      final cases = <SnmpError, String>{
        const InvalidCommunityLength(0):
            'SNMP community must contain between 1 and 128 bytes, got 0',
        const InvalidRequestId(0): 'SNMP request id must be positive, got 0',
        const InvalidOidCount(0):
            'SNMP GET must contain between 1 and 32 OIDs, got 0',
        const InvalidOid('x'): 'invalid SNMP OID: x',
        const DatagramTooLarge(actual: 2000, maximum: 1472):
            'SNMP datagram is 2000 bytes, exceeding the 1472-byte limit',
        const TruncatedBer(): 'truncated BER value',
        const UnsupportedBerTag(0x1f): 'unsupported BER tag 0x1f',
        const IndefiniteLength(): 'indefinite BER lengths are unsupported',
        const NonCanonicalLength(): 'non-canonical BER length',
        const LengthOverflow(): 'BER length overflow',
        const TrailingData(): 'trailing data after SNMP message',
        const InvalidInteger(): 'non-canonical BER integer',
        const IntegerOutOfRange(): 'BER integer is out of range',
        const InvalidNull(): 'SNMP NULL value must be empty',
        const InvalidVersion(2): 'SNMP message version must be 1, got 2',
        const CommunityMismatch(): 'SNMP response community mismatch',
        const UnexpectedPdu(0xa0): 'unexpected SNMP PDU tag 0xa0',
        const RequestIdMismatch(expected: 4, actual: 5):
            'SNMP response request id mismatch: expected 4, got 5',
        const AgentError(status: 2, index: 1):
            'SNMP agent error status 2 at index 1',
        const VariableBindingCount(expected: 1, actual: 2):
            'SNMP response variable-binding count mismatch: expected 1, got 2',
        OidMismatch(
          index: 1,
          expected: oid('1.3'),
          actual: oid('1.4'),
        ): 'SNMP response OID mismatch at index 1: expected 1.3, got 1.4',
        const ExceptionValue(index: 0, tag: 0x81):
            'SNMP response exception 0x81 at variable-binding index 0',
        const UnsupportedValueTag(0x44): 'unsupported SNMP value tag 0x44',
        const ValueTooLarge(actual: 2000, maximum: 1024):
            'SNMP value is 2000 bytes, exceeding the 1024-byte limit',
      };
      expect(cases.length).toEqual(24);
      for (final entry in cases.entries) {
        expect(entry.key.toString()).toEqual(entry.value);
      }
      return const Pass();
    })
    ..add('edge/error-debug-names', (_) {
      final cases = <SnmpError, String>{
        const InvalidCommunityLength(0): 'InvalidCommunityLength',
        const InvalidRequestId(0): 'InvalidRequestId',
        const InvalidOidCount(0): 'InvalidOidCount',
        const InvalidOid('x'): 'InvalidOid',
        const DatagramTooLarge(actual: 0, maximum: 0): 'DatagramTooLarge',
        const TruncatedBer(): 'TruncatedBer',
        const UnsupportedBerTag(0): 'UnsupportedBerTag',
        const IndefiniteLength(): 'IndefiniteLength',
        const NonCanonicalLength(): 'NonCanonicalLength',
        const LengthOverflow(): 'LengthOverflow',
        const TrailingData(): 'TrailingData',
        const InvalidInteger(): 'InvalidInteger',
        const IntegerOutOfRange(): 'IntegerOutOfRange',
        const InvalidNull(): 'InvalidNull',
        const InvalidVersion(0): 'InvalidVersion',
        const CommunityMismatch(): 'CommunityMismatch',
        const UnexpectedPdu(0): 'UnexpectedPdu',
        const RequestIdMismatch(expected: 0, actual: 0): 'RequestIdMismatch',
        const AgentError(status: 0, index: 0): 'AgentError',
        const VariableBindingCount(expected: 0, actual: 0):
            'VariableBindingCount',
        OidMismatch(index: 0, expected: oid('1.3'), actual: oid('1.3')):
            'OidMismatch',
        const ExceptionValue(index: 0, tag: 0): 'ExceptionValue',
        const UnsupportedValueTag(0): 'UnsupportedValueTag',
        const ValueTooLarge(actual: 0, maximum: 0): 'ValueTooLarge',
      };
      expect(cases.length).toEqual(24);
      for (final entry in cases.entries) {
        expect(entry.key.debugName).toEqual(entry.value);
      }
      return const Pass();
    })
    ..add('edge/range-error-integer-boundaries', (_) {
      final one = GetRequest.create(1, [oid('1.3')]);
      expectRangeError(() => GetRequest.create(0x80000000, [oid('1.3')]));
      expectRangeError(() => GetRequest.create(-0x80000001, [oid('1.3')]));
      expectRangeError(() => encodeGetRequest([256], one));
      expectRangeError(() => encodeGetRequest([-1], one));
      expectRangeError(() => decodeGetResponse([256], [0x41], one));
      expectRangeError(() => decodeGetResponse([0], [256], one));
      // Boundary values survive.
      expect(
        GetRequest.create(0x7fffffff, [oid('1.3')]).requestId,
      ).toEqual(0x7fffffff);
      expect(encodeGetRequest([0xff], one).isNotEmpty).toBeTruthy();
      return const Pass();
    })
    ..add('edge/value-semantics', (_) {
      expect(snmpV2cVersion).toEqual(1);
      expect(maxCommunityBytes).toEqual(128);
      expect(maxOids).toEqual(32);
      expect(maxOidArcs).toEqual(128);
      expect(maxOidTextBytes).toEqual(512);
      expect(maxDatagramBytes).toEqual(1472);
      expect(maxValueBytes).toEqual(1024);
      expect(
        GetRequest.create(1, [oid('1.3')]) ==
            GetRequest.create(1, [oid('1.3')]),
      ).toBeTruthy();
      expect(
        GetRequest.create(1, [oid('1.3')]) ==
            GetRequest.create(2, [oid('1.3')]),
      ).toBeFalsy();
      expect(
        VariableBinding(oid: oid('1.3'), value: const SnmpInteger(1)) ==
            VariableBinding(oid: oid('1.3'), value: const SnmpInteger(1)),
      ).toBeTruthy();
      expect(
        VariableBinding(oid: oid('1.3'), value: const SnmpInteger(1)) ==
            VariableBinding(
              oid: oid('1.3'),
              value: const SnmpInteger(2),
            ),
      ).toBeFalsy();
      final page = decodeGetResponse(
        response('s'.codeUnits, 1, 0, 0, [
          (oid('1.3'), 0x02, [1])
        ]),
        's'.codeUnits,
        GetRequest.create(1, [oid('1.3')]),
      );
      expect(page == page).toBeTruthy();
      expect(page == 'not-a-response').toBeFalsy();
      expect(
        SnmpCounter64(BigInt.one) == SnmpCounter64(BigInt.one),
      ).toBeTruthy();
      expect(
        SnmpCounter64(BigInt.one) == SnmpCounter64(BigInt.two),
      ).toBeFalsy();
      expect(
        const SnmpTimeTicks(1) == const SnmpGauge32(1),
      ).toBeFalsy();
      expect(const SnmpInteger(-4).toString()).toEqual('SnmpInteger(-4)');
      expect(
        SnmpOctetString([65]).toString(),
      ).toEqual('SnmpOctetString([65])');
      expect(
        SnmpObjectIdentifier(oid('1.3')).toString(),
      ).toEqual('SnmpObjectIdentifier(1.3)');
      expect(
        const SnmpIpAddress([1, 2, 3, 4]).toString(),
      ).toEqual('SnmpIpAddress([1, 2, 3, 4])');
      expect(const SnmpCounter32(42).toString()).toEqual('SnmpCounter32(42)');
      expect(const SnmpGauge32(1).toString()).toEqual('SnmpGauge32(1)');
      expect(const SnmpTimeTicks(1).toString()).toEqual('SnmpTimeTicks(1)');
      expect(
        SnmpCounter64(BigInt.parse('18446744073709551615')).toString(),
      ).toEqual('SnmpCounter64(18446744073709551615)');
      expect(
        const SnmpInteger(1).hashCode == const SnmpInteger(1).hashCode,
      ).toBeTruthy();
      expect(
        SnmpOctetString([1]).hashCode == SnmpOctetString([1]).hashCode,
      ).toBeTruthy();
      expect(
        SnmpObjectIdentifier(oid('1.3')).hashCode ==
            SnmpObjectIdentifier(oid('1.3')).hashCode,
      ).toBeTruthy();
      expect(
        const SnmpIpAddress([1]).hashCode == const SnmpIpAddress([1]).hashCode,
      ).toBeTruthy();
      expect(
        const SnmpCounter32(1).hashCode == const SnmpCounter32(1).hashCode,
      ).toBeTruthy();
      expect(
        const SnmpGauge32(1).hashCode == const SnmpGauge32(1).hashCode,
      ).toBeTruthy();
      expect(
        const SnmpTimeTicks(1).hashCode == const SnmpTimeTicks(1).hashCode,
      ).toBeTruthy();
      expect(
        SnmpCounter64(BigInt.one).hashCode ==
            SnmpCounter64(BigInt.one).hashCode,
      ).toBeTruthy();
      expect(
        page.toString().startsWith('GetResponse(1, [VariableBinding('),
      ).toBeTruthy();
      final req = GetRequest.create(1, [oid('1.3')]);
      expect(req.toString()).toEqual('GetRequest(1, [1.3])');
      expect(req.hashCode == req.hashCode).toBeTruthy();
      final binding = VariableBinding(
        oid: oid('1.3'),
        value: const SnmpInteger(1),
      );
      expect(binding.hashCode == binding.hashCode).toBeTruthy();
      expect(page.hashCode == page.hashCode).toBeTruthy();
      return const Pass();
    });
  exitCode = await runMain(suite, args);
}
