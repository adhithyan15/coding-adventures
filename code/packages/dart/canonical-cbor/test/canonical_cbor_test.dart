// Copyright (c) 2026, the coding-adventures project authors.
// All rights reserved. Use of this source code is governed by a BSD-style
// license that can be found in the LICENSE file.

import 'dart:io';
import 'dart:typed_data';

import 'package:coding_adventures_canonical_cbor/canonical_cbor.dart';
import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';

void _expectThrows<E extends Object>(void Function() fn) {
  try {
    fn();
  } on E {
    return;
  }
  throw BootstrapAssertionError('expected $E to be thrown');
}

void _expectCborError(void Function() fn, CborErrorId expectedId) {
  try {
    fn();
  } on CborError catch (e) {
    expect(e.id).toBe(expectedId);
    return;
  }
  throw BootstrapAssertionError('expected CborError($expectedId) to be thrown');
}

Uint8List hexToBytes(String hex) {
  if (hex.isEmpty) return Uint8List(0);
  final clean = hex.replaceAll(' ', '');
  final len = clean.length ~/ 2;
  final result = Uint8List(len);
  for (var i = 0; i < len; i++) {
    result[i] = int.parse(clean.substring(i * 2, i * 2 + 2), radix: 16);
  }
  return result;
}

String bytesToHex(Uint8List bytes) {
  final buffer = StringBuffer();
  for (final b in bytes) {
    buffer.write(b.toRadixString(16).padLeft(2, '0'));
  }
  return buffer.toString();
}

CborValue buildNestedArray(int depth) {
  CborValue cur = const CborNull();
  for (var i = 0; i < depth; i++) {
    cur = CborArray([cur]);
  }
  return cur;
}

Uint8List buildNestedArrayWire(int depth) {
  final result = Uint8List(depth + 1);
  for (var i = 0; i < depth; i++) {
    result[i] = 0x81;
  }
  result[depth] = 0xF6;
  return result;
}

/// Deterministic Linear Congruential Generator (LCG) for zero-dependency property testing.
class DeterministicPrng {
  int _state;

  DeterministicPrng(int seed) : _state = seed & 0xFFFFFFFF;

  int nextUint32() {
    _state = (1664525 * _state + 1013904223) & 0xFFFFFFFF;
    return _state;
  }

  int nextInt(int max) {
    if (max <= 0) return 0;
    return nextUint32() % max;
  }

  BigInt nextBigInt64() {
    final high = BigInt.from(nextUint32());
    final low = BigInt.from(nextUint32());
    return (high << 32) | low;
  }

  Uint8List nextBytes(int length) {
    final bytes = Uint8List(length);
    for (var i = 0; i < length; i++) {
      bytes[i] = nextUint32() & 0xFF;
    }
    return bytes;
  }
}

Future<void> main(List<String> args) async {
  final suite = Suite()
    ..add('value_model/unsigned_constructor_and_accessor', (ctx) {
      final u = CborUnsigned(BigInt.from(42));
      expect(u.kind).toBe(CborKind.unsigned);
      expect(u.value).toBe(BigInt.from(42));
      expect(u.toString()).toBe('CborUnsigned(42)');

      final u2 = CborUnsigned.fromInt(100);
      expect(u2.value).toBe(BigInt.from(100));

      _expectThrows<CborError>(() => CborUnsigned.fromInt(-1));
      _expectThrows<CborError>(() => CborUnsigned(BigInt.from(-5)));
      _expectThrows<CborError>(() => CborUnsigned(maxUint64 + BigInt.one));
      return const Pass();
    })
    ..add('value_model/negative_constructor_and_accessor', (ctx) {
      final n = CborNegative(BigInt.from(41)); // -42
      expect(n.kind).toBe(CborKind.negative);
      expect(n.value).toBe(BigInt.from(41));
      expect(n.toString()).toBe('CborNegative(41)');

      final n2 = CborNegative.fromInt(0); // -1
      expect(n2.value).toBe(BigInt.zero);

      _expectThrows<CborError>(() => CborNegative.fromInt(-1));
      _expectThrows<CborError>(() => CborNegative(BigInt.from(-10)));
      _expectThrows<CborError>(() => CborNegative(maxUint64 + BigInt.one));
      return const Pass();
    })
    ..add('value_model/bytes_defensive_copying', (ctx) {
      final source = Uint8List.fromList([1, 2, 3, 4]);
      final b = CborBytes(source);
      expect(b.kind).toBe(CborKind.bytes);
      expect(b.length).toBe(4);

      // Mutate source - internal bytes must remain untouched:
      source[0] = 99;
      expect(b.bytes[0]).toBe(1);

      // Mutate returned bytes - internal bytes must remain untouched:
      final retrieved = b.bytes;
      retrieved[0] = 88;
      expect(b.bytes[0]).toBe(1);
      return const Pass();
    })
    ..add('value_model/text_constructor_and_scalar_validation', (ctx) {
      final t = CborText('hello world');
      expect(t.kind).toBe(CborKind.text);
      expect(t.text).toBe('hello world');
      expect(t.toString()).toBe('CborText("hello world")');

      // Valid paired surrogate (emoji 😀):
      final emoji = CborText('😀');
      expect(emoji.text).toBe('😀');

      // Lone high surrogate must throw invalidUtf8:
      _expectThrows<CborError>(() => CborText(String.fromCharCode(0xD800)));
      // Lone low surrogate must throw invalidUtf8:
      _expectThrows<CborError>(() => CborText(String.fromCharCode(0xDC00)));
      // High surrogate followed by non-surrogate:
      _expectThrows<CborError>(() => CborText('\uD800 '));
      return const Pass();
    })
    ..add('value_model/array_constructor_and_unmodifiable_list', (ctx) {
      final items = [CborUnsigned.fromInt(1), const CborBool(true)];
      final arr = CborArray(items);
      expect(arr.kind).toBe(CborKind.array);
      expect(arr.length).toBe(2);
      expect(arr.items.length).toBe(2);

      // External mutation of original list has no effect:
      items.add(const CborNull());
      expect(arr.length).toBe(2);

      // Attempting to modify returned items throws:
      _expectThrows<UnsupportedError>(() => arr.items.add(const CborNull()));
      return const Pass();
    })
    ..add('value_model/map_and_map_entry_constructors', (ctx) {
      final entry1 = CborMapEntry(CborText('a'), CborUnsigned.fromInt(1));
      final entry2 = CborMapEntry(CborText('b'), CborUnsigned.fromInt(2));
      final mapVal = CborMap([entry1, entry2]);
      expect(mapVal.kind).toBe(CborKind.map);
      expect(mapVal.length).toBe(2);

      expect(
        entry1 == CborMapEntry(CborText('a'), CborUnsigned.fromInt(1)),
      ).toBeTruthy();
      expect(entry1.hashCode).toBe(
        CborMapEntry(CborText('a'), CborUnsigned.fromInt(1)).hashCode,
      );
      expect(entry1.toString()).toContain('CborMapEntry');
      return const Pass();
    })
    ..add('value_model/tag_constructor', (ctx) {
      final tagVal = CborTag(BigInt.zero, const CborNull());
      expect(tagVal.kind).toBe(CborKind.tag);
      expect(tagVal.tag).toBe(BigInt.zero);
      expect(tagVal.value == const CborNull()).toBeTruthy();

      final tag2 = CborTag.fromInt(24, CborUnsigned.fromInt(10));
      expect(tag2.tag).toBe(BigInt.from(24));

      _expectThrows<CborError>(() => CborTag.fromInt(-1, const CborNull()));
      _expectThrows<CborError>(
        () => CborTag(maxUint64 + BigInt.one, const CborNull()),
      );
      return const Pass();
    })
    ..add('value_model/bool_and_null_constructors', (ctx) {
      const bTrue = CborBool(true);
      const bFalse = CborBool(false);
      const nullVal = CborNull();

      expect(bTrue.kind).toBe(CborKind.boolean);
      expect(bTrue.value).toBeTruthy();
      expect(bFalse.value).toBeFalsy();
      expect(nullVal.kind).toBe(CborKind.nullValue);

      expect(bTrue == const CborBool(true)).toBeTruthy();
      expect(bTrue == bFalse).toBeFalsy();
      expect(bTrue.hashCode).toBe(const CborBool(true).hashCode);
      expect(bTrue.toString()).toBe('CborBool(true)');
      expect(bFalse.toString()).toBe('CborBool(false)');
      expect(nullVal == const CborNull()).toBeTruthy();
      expect(nullVal.hashCode).toBe(0);
      expect(nullVal.toString()).toBe('CborNull()');
      return const Pass();
    })
    ..add('value_model/all_to_string_and_hash_code_branches', (ctx) {
      final neg = CborNegative.fromInt(10);
      expect(neg.toString()).toBe('CborNegative(10)');
      expect(neg.hashCode).not.toBeNull();

      final bytes = CborBytes([1, 2, 3]);
      expect(bytes.toString()).toContain('CborBytes');

      final arr = CborArray([neg]);
      expect(arr.toString()).toContain('CborArray');

      final map = CborMap([CborMapEntry(CborText('k'), neg)]);
      expect(map.toString()).toContain('CborMap');

      final tag = CborTag.fromInt(42, neg);
      expect(tag.toString()).toContain('CborTag');
      expect(tag.hashCode).not.toBeNull();

      const span1 = Span(0, 10);
      const span2 = Span(1, 10);
      const span3 = Span(0, 9);
      expect(span1 == span2).toBeFalsy();
      expect(span1 == span3).toBeFalsy();
      expect(span1 == ('not a span' as Object)).toBeFalsy();

      const resNonMap = DecodeMapSpansResult.nonMap();
      expect(resNonMap.hashCode).not.toBeNull();
      final resMap = DecodeMapSpansResult.map([
        SpannedMapEntry(
          key: CborText('a'),
          value: neg,
          valueSpan: span1,
        ),
      ]);
      expect(resMap.hashCode).not.toBeNull();
      expect(resMap == resNonMap).toBeFalsy();
      expect(resMap == ('string' as Object)).toBeFalsy();

      final resMapDiff = DecodeMapSpansResult.map([
        SpannedMapEntry(
          key: CborText('b'),
          value: neg,
          valueSpan: span1,
        ),
      ]);
      expect(resMap == resMapDiff).toBeFalsy();
      expect(resMap.hashCode != resMapDiff.hashCode).toBeTruthy();
      return const Pass();
    })
    ..add('value_model/structural_equality_and_hash_codes_across_types', (
      ctx,
    ) {
      final u1 = CborUnsigned.fromInt(42);
      final u2 = CborUnsigned.fromInt(42);
      final u3 = CborUnsigned.fromInt(43);
      expect(u1 == u2).toBeTruthy();
      expect(u1.hashCode).toBe(u2.hashCode);
      expect(u1 == u3).toBeFalsy();
      expect(u1 == CborNegative.fromInt(42)).toBeFalsy();

      final bytes1 = CborBytes([1, 2, 3]);
      final bytes2 = CborBytes([1, 2, 3]);
      final bytes3 = CborBytes([1, 2, 4]);
      expect(bytes1 == bytes2).toBeTruthy();
      expect(bytes1.hashCode).toBe(bytes2.hashCode);
      expect(bytes1 == bytes3).toBeFalsy();

      final arr1 = CborArray([u1, bytes1]);
      final arr2 = CborArray([u2, bytes2]);
      expect(arr1 == arr2).toBeTruthy();
      expect(arr1.hashCode).toBe(arr2.hashCode);

      final map1 = CborMap([CborMapEntry(u1, bytes1)]);
      final map2 = CborMap([CborMapEntry(u2, bytes2)]);
      expect(map1 == map2).toBeTruthy();
      expect(map1.hashCode).toBe(map2.hashCode);
      return const Pass();
    })
    ..add('diagnostics/all_14_error_ids_payload_blind', (ctx) {
      for (final id in CborErrorId.values) {
        final err = CborError(id);
        expect(err.id).toBe(id);
        expect(err.toString().startsWith('canonical-cbor: ')).toBeTruthy();
        expect(err == CborError(id)).toBeTruthy();
        expect(err.hashCode).toBe(id.hashCode);
      }
      return const Pass();
    })
    ..add('diagnostics/span_and_spanned_map_entry_redaction', (ctx) {
      const span = Span(5, 15);
      expect(span.start).toBe(5);
      expect(span.end).toBe(15);
      expect(span.length).toBe(10);
      expect(span.toString()).toBe('[5, 15)');
      expect(span == const Span(5, 15)).toBeTruthy();
      expect(span.hashCode).toBe(const Span(5, 15).hashCode);

      final entry = SpannedMapEntry(
        key: CborText('SECRET_KEY'),
        value: CborText('SECRET_PASSWORD'),
        valueSpan: span,
      );
      final formatted = entry.toString();
      expect(formatted).toContain('<redacted>');
      expect(formatted).not.toContain('SECRET_KEY');
      expect(formatted).not.toContain('SECRET_PASSWORD');
      expect(
        entry ==
            SpannedMapEntry(
              key: CborText('SECRET_KEY'),
              value: CborText('SECRET_PASSWORD'),
              valueSpan: span,
            ),
      ).toBeTruthy();
      expect(entry.hashCode).not.toBeNull();
      return const Pass();
    })
    ..add('diagnostics/decode_map_spans_result_equality_and_formatting', (
      ctx,
    ) {
      const resNonMap1 = DecodeMapSpansResult.nonMap();
      const resNonMap2 = DecodeMapSpansResult.nonMap();
      expect(resNonMap1 == resNonMap2).toBeTruthy();
      expect(resNonMap1.isMap).toBeFalsy();
      expect(resNonMap1.entries).toBeNull();

      final resMap1 = DecodeMapSpansResult.map([
        SpannedMapEntry(
          key: CborUnsigned.fromInt(1),
          value: const CborBool(true),
          valueSpan: const Span(1, 2),
        ),
      ]);
      final resMap2 = DecodeMapSpansResult.map([
        SpannedMapEntry(
          key: CborUnsigned.fromInt(1),
          value: const CborBool(true),
          valueSpan: const Span(1, 2),
        ),
      ]);
      expect(resMap1 == resMap2).toBeTruthy();
      expect(resMap1.isMap).toBeTruthy();
      expect(resMap1.entries!.length).toBe(1);
      return const Pass();
    })
    ..add('wrappers/encode_and_encode_into', (ctx) {
      final val = CborUnsigned.fromInt(42);
      final bytes = encode(val);
      expect(bytes).toEqual(Uint8List.fromList([0x18, 0x2A]));

      final dst = <int>[0xAA, 0xBB];
      encodeInto(val, dst);
      expect(dst).toEqual([0xAA, 0xBB, 0x18, 0x2A]);
      return const Pass();
    })
    ..add('wrappers/encode_into_checked_rollback_depth', (ctx) {
      final dst = <int>[0x01, 0x02, 0x03];
      final badVal = buildNestedArray(129); // Exceeds maxNestingDepth

      _expectThrows<CborError>(() => encodeIntoChecked(badVal, dst));
      // Destination buffer must remain 100% untouched:
      expect(dst).toEqual([0x01, 0x02, 0x03]);
      return const Pass();
    })
    ..add('wrappers/encode_into_checked_rollback_duplicate_keys', (ctx) {
      final dst = <int>[0x01, 0x02, 0x03];
      final dupMap = CborMap([
        CborMapEntry(CborText('alpha'), CborUnsigned.fromInt(1)),
        CborMapEntry(CborText('beta'), CborUnsigned.fromInt(2)),
        CborMapEntry(CborText('alpha'), CborUnsigned.fromInt(3)),
      ]);

      _expectCborError(
        () => encodeIntoChecked(dupMap, dst),
        CborErrorId.duplicateMapKey,
      );
      expect(dst).toEqual([0x01, 0x02, 0x03]);
      return const Pass();
    })
    ..add('wrappers/encode_into_checked_rollback_size_overflow', (ctx) {
      final dst = <int>[0x01, 0x02, 0x03];
      final bigChild = CborBytes(Uint8List(maxEncodedBytes - 10));
      final overflowMap = CborMap([
        CborMapEntry(CborUnsigned.fromInt(1), bigChild),
        CborMapEntry(CborUnsigned.fromInt(2), CborBytes(Uint8List(20))),
      ]);

      _expectCborError(
        () => encodeIntoChecked(overflowMap, dst),
        CborErrorId.encodeTooLarge,
      );
      expect(dst).toEqual([0x01, 0x02, 0x03]);
      return const Pass();
    })
    ..add('boundaries/unsigned_transitions', (ctx) {
      final transitions = [
        (BigInt.zero, '00'),
        (BigInt.from(23), '17'),
        (BigInt.from(24), '1818'),
        (BigInt.from(255), '18ff'),
        (BigInt.from(256), '190100'),
        (BigInt.from(65535), '19ffff'),
        (BigInt.from(65536), '1a00010000'),
        (BigInt.from(0xFFFFFFFF), '1affffffff'),
        (BigInt.from(0x100000000), '1b0000000100000000'),
        (maxUint64, '1bffffffffffffffff'),
      ];

      for (final (num, hex) in transitions) {
        final val = CborUnsigned(num);
        final enc = encodeChecked(val);
        expect(bytesToHex(enc)).toBe(hex);
        final dec = decode(enc) as CborUnsigned;
        expect(dec.value).toBe(num);
      }
      return const Pass();
    })
    ..add('boundaries/negative_transitions', (ctx) {
      final transitions = [
        (BigInt.zero, '20'), // -1
        (BigInt.from(23), '37'), // -24
        (BigInt.from(24), '3818'), // -25
        (BigInt.from(255), '38ff'), // -256
        (BigInt.from(256), '390100'), // -257
        (BigInt.from(65535), '39ffff'),
        (BigInt.from(65536), '3a00010000'),
      ];

      for (final (num, hex) in transitions) {
        final val = CborNegative(num);
        final enc = encodeChecked(val);
        expect(bytesToHex(enc)).toBe(hex);
        final dec = decode(enc) as CborNegative;
        expect(dec.value).toBe(num);
      }
      return const Pass();
    })
    ..add('limits/depth_127_128_129', (ctx) {
      // Depth 127:
      final d127 = buildNestedArray(127);
      expect(encodeChecked(d127).length).toBe(128);
      expect(decode(encodeChecked(d127)) == d127).toBeTruthy();

      // Depth 128 (maximum allowed):
      final d128 = buildNestedArray(128);
      expect(encodeChecked(d128).length).toBe(129);
      expect(decode(encodeChecked(d128)) == d128).toBeTruthy();

      // Depth 129 (rejected):
      final d129 = buildNestedArray(129);
      _expectCborError(() => encodeChecked(d129), CborErrorId.encodeTooDeep);
      _expectCborError(
        () => decode(buildNestedArrayWire(129)),
        CborErrorId.tooDeep,
      );
      return const Pass();
    })
    ..add('limits/size_1048575_1048576_1048577', (ctx) {
      // 1,048,575 bytes total (5-byte header + 1,048,570 payload):
      final b1048570 = CborBytes(Uint8List(1048570));
      final enc1 = encodeChecked(b1048570);
      expect(enc1.length).toBe(1048575);

      // Exactly 1,048,576 bytes total (5-byte header + 1,048,571 payload):
      final b1048571 = CborBytes(Uint8List(1048571));
      final enc2 = encodeChecked(b1048571);
      expect(enc2.length).toBe(1048576);

      // 1,048,577 bytes total (5-byte header + 1,048,572 payload) -> encodeTooLarge:
      final b1048572 = CborBytes(Uint8List(1048572));
      _expectCborError(
        () => encodeChecked(b1048572),
        CborErrorId.encodeTooLarge,
      );
      return const Pass();
    })
    ..add('spans/valid_map_accurate_byte_spans', (ctx) {
      final mapVal = CborMap([
        CborMapEntry(CborText('alpha'), CborUnsigned.fromInt(100)),
        CborMapEntry(CborText('beta'), CborBytes([10, 20, 30])),
        CborMapEntry(
          CborText('gamma'),
          CborArray([const CborBool(true), const CborNull()]),
        ),
      ]);

      final wire = encodeChecked(mapVal);
      final res = decodeMapSpans(wire);
      expect(res.isMap).toBeTruthy();
      final entries = res.entries!;
      expect(entries.length).toBe(3);

      // Check invariant: wire.sublist(start, end) == encodeChecked(entry.value)
      for (final entry in entries) {
        final spanBytes =
            wire.sublist(entry.valueSpan.start, entry.valueSpan.end);
        final expected = encodeChecked(entry.value);
        expect(spanBytes).toEqual(expected);
      }
      return const Pass();
    })
    ..add('spans/valid_non_map_returns_is_map_false', (ctx) {
      final nonMapValues = [
        CborUnsigned.fromInt(1),
        CborText('not a map'),
        CborArray([CborUnsigned.fromInt(1), CborUnsigned.fromInt(2)]),
        const CborBool(false),
      ];

      for (final val in nonMapValues) {
        final wire = encodeChecked(val);
        final res = decodeMapSpans(wire);
        expect(res.isMap).toBeFalsy();
        expect(res.entries).toBeNull();
      }
      return const Pass();
    })
    ..add('spans/errors_in_decode_map_spans', (ctx) {
      // Empty input:
      _expectCborError(
        () => decodeMapSpans(Uint8List(0)),
        CborErrorId.unexpectedEof,
      );

      // Trailing bytes after map:
      final mapWire = encodeChecked(CborMap([]));
      final trailing = Uint8List.fromList([...mapWire, 0x00]);
      _expectCborError(
        () => decodeMapSpans(trailing),
        CborErrorId.trailingBytes,
      );

      // Out of order map keys: {"b": 1, "a": 2}
      final outOfOrder = hexToBytes('a2616201616102');
      _expectCborError(
        () => decodeMapSpans(outOfOrder),
        CborErrorId.nonCanonicalMapOrder,
      );

      // Indefinite map header: 0xBF
      _expectCborError(
        () => decodeMapSpans(Uint8List.fromList([0xBF, 0xFF])),
        CborErrorId.indefinite,
      );

      // Non-minimal map count: 0xB800
      _expectCborError(
        () => decodeMapSpans(Uint8List.fromList([0xB8, 0x00])),
        CborErrorId.nonMinimalInteger,
      );

      // Reserved additional-info code on map header: 0xBC (info 28)
      _expectCborError(
        () => decodeMapSpans(Uint8List.fromList([0xBC])),
        CborErrorId.reserved,
      );
      return const Pass();
    })
    ..add('spans/defensive_immutability', (ctx) {
      final map = CborMap([
        CborMapEntry(CborText('key'), CborUnsigned.fromInt(42)),
      ]);
      _expectThrows<UnsupportedError>(
        () => map.entries
            .add(CborMapEntry(CborText('k2'), CborUnsigned.fromInt(1))),
      );
      _expectThrows<UnsupportedError>(() => map.entries.clear());

      final arr = CborArray([CborUnsigned.fromInt(1)]);
      _expectThrows<UnsupportedError>(
        () => arr.items.add(CborUnsigned.fromInt(2)),
      );
      _expectThrows<UnsupportedError>(() => arr.items.clear());

      final encoded = encodeChecked(map);
      final spans = decodeMapSpans(encoded);
      expect(spans.isMap).toBeTruthy();
      _expectThrows<UnsupportedError>(
        () => spans.entries!.add(spans.entries!.first),
      );
      _expectThrows<UnsupportedError>(() => spans.entries!.clear());
      return const Pass();
    })
    ..add('spans/pass_through_map_gt_1mib', (ctx) {
      // Child value: 1,048,570 payload bytes (5-byte header -> 1,048,575 bytes <= maxEncodedBytes)
      final child = CborBytes(Uint8List(1048570));
      final childEncoded = encodeChecked(child);
      expect(childEncoded.length).toBe(1048575);

      // Construct outer map wire:
      // 0xA1 (map of 1) + 0x00 (key 0) + childEncoded (1,048,575 bytes) = 1,048,577 bytes!
      final outerWire = Uint8List(1048577);
      outerWire[0] = 0xA1;
      outerWire[1] = 0x00;
      outerWire.setRange(2, 1048577, childEncoded);

      // 1. decodeMapSpans must succeed on the >1 MiB wire:
      final res = decodeMapSpans(outerWire);
      expect(res.isMap).toBeTruthy();
      expect(res.entries!.length).toBe(1);

      final entry = res.entries![0];
      expect(entry.valueSpan.start).toBe(2);
      expect(entry.valueSpan.end).toBe(1048577);

      // 2. EncodeChecked on outer map must fail with encodeTooLarge:
      final outerMap = CborMap([CborMapEntry(entry.key, entry.value)]);
      _expectCborError(
        () => encodeChecked(outerMap),
        CborErrorId.encodeTooLarge,
      );

      // 3. But EncodeChecked on the child value succeeds, and b[s] == encodeChecked(v):
      final childReEncoded = encodeChecked(entry.value);
      final spanBytes =
          outerWire.sublist(entry.valueSpan.start, entry.valueSpan.end);
      expect(spanBytes).toEqual(childReEncoded);
      return const Pass();
    })
    ..add('nonminimal/widening_rejection_across_major_types', (ctx) {
      final widenedHeaders = [
        // Major 0 (unsigned 0 widened to 1/2/4/8 bytes):
        hexToBytes('1800'),
        hexToBytes('190000'),
        hexToBytes('1a00000000'),
        hexToBytes('1b0000000000000000'),
        // Major 1 (negative -1 widened to 1/2/4/8 bytes):
        hexToBytes('3800'),
        hexToBytes('390000'),
        hexToBytes('3a00000000'),
        hexToBytes('3b0000000000000000'),
        // Major 2 (bytes length 0 widened):
        hexToBytes('5800'),
        hexToBytes('590000'),
        hexToBytes('5a00000000'),
        hexToBytes('5b0000000000000000'),
        // Major 3 (text length 0 widened):
        hexToBytes('7800'),
        hexToBytes('790000'),
        hexToBytes('7a00000000'),
        hexToBytes('7b0000000000000000'),
        // Major 4 (array count 0 widened):
        hexToBytes('9800'),
        hexToBytes('990000'),
        hexToBytes('9a00000000'),
        hexToBytes('9b0000000000000000'),
        // Major 5 (map count 0 widened):
        hexToBytes('b800'),
        hexToBytes('b90000'),
        hexToBytes('ba00000000'),
        hexToBytes('bb0000000000000000'),
        // Major 6 (tag 0 widened):
        hexToBytes('d800f6'),
        hexToBytes('d90000f6'),
        hexToBytes('da00000000f6'),
        hexToBytes('db0000000000000000f6'),
      ];

      for (final wire in widenedHeaders) {
        _expectCborError(() => decode(wire), CborErrorId.nonMinimalInteger);
      }
      return const Pass();
    })
    ..add('cve/cve_1_integer_overflow', (ctx) {
      final overflowVectors = [
        hexToBytes('5bffffffffffffffff'), // Major 2 length 2^64-1
        hexToBytes('7bffffffffffffffff'), // Major 3 length 2^64-1
        hexToBytes('9bffffffffffffffff'), // Major 4 count 2^64-1
        hexToBytes('bbffffffffffffffff'), // Major 5 count 2^64-1
        hexToBytes('ba40000001'), // Major 5 count > maxInt / 2
      ];

      for (final vec in overflowVectors) {
        _expectCborError(() => decode(vec), CborErrorId.lengthTooLarge);
      }
      return const Pass();
    })
    ..add('cve/cve_2_oom_declared_length', (ctx) {
      final oomVectors = [
        hexToBytes('9a3b9aca00'), // 1 billion element array in 5 bytes
        hexToBytes('ba3b9aca00'), // 1 billion entry map in 5 bytes
        hexToBytes('5a05f5e100'), // 100 million byte string in 5 bytes
        hexToBytes('7a05f5e100'), // 100 million char text in 5 bytes
      ];

      for (final vec in oomVectors) {
        _expectCborError(() => decode(vec), CborErrorId.lengthTooLarge);
      }
      return const Pass();
    })
    ..add('cve/cve_3_stack_overflow_deep_nesting', (ctx) {
      final attackWire = buildNestedArrayWire(129);
      _expectCborError(() => decode(attackWire), CborErrorId.tooDeep);

      final attackVal = buildNestedArray(129);
      _expectCborError(
        () => encodeChecked(attackVal),
        CborErrorId.encodeTooDeep,
      );
      return const Pass();
    })
    ..add('cve/cve_4_signature_bypass_nonminimal_and_duplicate_keys', (ctx) {
      // Non-minimal integer:
      _expectCborError(
        () => decode(hexToBytes('1800')),
        CborErrorId.nonMinimalInteger,
      );

      // Out of order map keys {"b": 1, "a": 2}:
      _expectCborError(
        () => decode(hexToBytes('a2616201616102')),
        CborErrorId.nonCanonicalMapOrder,
      );

      // Duplicate map keys {"a": 1, "a": 2}:
      _expectCborError(
        () => decode(hexToBytes('a2616101616102')),
        CborErrorId.nonCanonicalMapOrder,
      );

      // Duplicate map keys rejected on encode:
      final dupMap = CborMap([
        CborMapEntry(CborText('role'), CborText('guest')),
        CborMapEntry(CborText('role'), CborText('admin')),
      ]);
      _expectCborError(
        () => encodeChecked(dupMap),
        CborErrorId.duplicateMapKey,
      );
      return const Pass();
    })
    ..add('cve/cve_5_utf8_smuggling_and_lone_surrogates', (ctx) {
      // Decode rejections:
      final smugglingVectors = [
        hexToBytes('62c080'), // Overlong 2-byte NUL
        hexToBytes('63e080af'), // Overlong 3-byte slash
        hexToBytes('64f08080af'), // Overlong 4-byte slash
        hexToBytes('63eda080'), // Surrogate U+D800
        hexToBytes('63edbfbf'), // Surrogate U+DFFF
        hexToBytes('61ff'), // Invalid 0xFF byte
      ];

      for (final wire in smugglingVectors) {
        _expectCborError(() => decode(wire), CborErrorId.invalidUtf8);
      }

      // Encode rejections: ensure lone surrogates throw invalidUtf8 with atomic rollback
      final invalidStrings = [
        String.fromCharCode(0xD800), // Lone high surrogate
        String.fromCharCode(0xDFFF), // Lone low surrogate
        '\uD800abc', // High surrogate followed by ASCII
        'abc\uDC00', // ASCII followed by low surrogate
      ];

      for (final str in invalidStrings) {
        _expectCborError(() => CborText(str), CborErrorId.invalidUtf8);
      }
      return const Pass();
    })
    ..add('cve/cve_6_trailing_byte_smuggling', (ctx) {
      final validItem = hexToBytes('01'); // unsigned 1
      final smuggled =
          Uint8List.fromList([...validItem, 0xDE, 0xAD, 0xBE, 0xEF]);
      _expectCborError(() => decode(smuggled), CborErrorId.trailingBytes);
      return const Pass();
    })
    ..add('cve/cve_7_secret_and_payload_leakage', (ctx) {
      const confidentialToken = 'SUPER_SECRET_AUTHENTICATION_KEY_12345';
      final badMap = CborMap([
        CborMapEntry(CborText(confidentialToken), CborUnsigned.fromInt(1)),
        CborMapEntry(CborText(confidentialToken), CborUnsigned.fromInt(2)),
      ]);

      var threw = false;
      try {
        encodeChecked(badMap);
      } on CborError catch (e) {
        threw = true;
        final msg = e.toString();
        expect(msg).not.toContain(confidentialToken);
        expect(msg.startsWith('canonical-cbor: ')).toBeTruthy();
      }
      if (!threw) {
        throw BootstrapAssertionError('expected encodeChecked to throw');
      }

      // SpannedMapEntry toString() redaction:
      final entry = SpannedMapEntry(
        key: CborText(confidentialToken),
        value: CborText('CONFIDENTIAL_PASSWORD_67890'),
        valueSpan: const Span(2, 10),
      );
      final str = entry.toString();
      expect(str).toContain('<redacted>');
      expect(str).not.toContain(confidentialToken);
      expect(str).not.toContain('CONFIDENTIAL_PASSWORD_67890');
      return const Pass();
    })
    ..add('property/map_permutation_invariance', (ctx) {
      final prng = DeterministicPrng(12345);
      final entries = <CborMapEntry>[
        CborMapEntry(CborText('delta'), CborUnsigned.fromInt(4)),
        CborMapEntry(CborText('alpha'), CborUnsigned.fromInt(1)),
        CborMapEntry(CborText('charlie'), CborUnsigned.fromInt(3)),
        CborMapEntry(CborText('bravo'), CborUnsigned.fromInt(2)),
        CborMapEntry(CborUnsigned.fromInt(10), CborText('num10')),
        CborMapEntry(CborUnsigned.fromInt(1), CborText('num1')),
      ];

      final canonicalEncoding = encodeChecked(CborMap(entries));

      // Test 100 random shuffles of entries:
      for (var iter = 0; iter < 100; iter++) {
        final shuffled = List<CborMapEntry>.from(entries);
        for (var i = shuffled.length - 1; i > 0; i--) {
          final j = prng.nextInt(i + 1);
          final temp = shuffled[i];
          shuffled[i] = shuffled[j];
          shuffled[j] = temp;
        }

        final shuffledEncoding = encodeChecked(CborMap(shuffled));
        expect(shuffledEncoding).toEqual(canonicalEncoding);
      }
      return const Pass();
    })
    ..add('property/round_trip_bijection_random_structured_values', (ctx) {
      final prng = DeterministicPrng(54321);

      for (var i = 0; i < 500; i++) {
        final randType = prng.nextInt(7);
        CborValue val;
        switch (randType) {
          case 0:
            val = CborUnsigned(prng.nextBigInt64());
          case 1:
            val = CborNegative(prng.nextBigInt64());
          case 2:
            val = CborBytes(prng.nextBytes(prng.nextInt(32)));
          case 3:
            val = CborText('text_${prng.nextUint32()}');
          case 4:
            val = CborArray([
              CborUnsigned.fromInt(prng.nextInt(100)),
              CborBool(prng.nextInt(2) == 1),
              const CborNull(),
            ]);
          case 5:
            val = CborTag(
              BigInt.from(prng.nextInt(100)),
              CborUnsigned.fromInt(prng.nextInt(1000)),
            );
          default:
            val = CborBool(prng.nextInt(2) == 0);
        }

        final encoded = encodeChecked(val);
        expect(encoded.length).toBeLessThanOrEqual(maxEncodedBytes);
        final decoded = decode(encoded);
        expect(decoded == val).toBeTruthy();
        final reEncoded = encodeChecked(decoded);
        expect(reEncoded).toEqual(encoded);
      }
      return const Pass();
    })
    ..add('property/adversarial_byte_mutation_fuzz_loop', (ctx) {
      final prng = DeterministicPrng(99999);

      for (var iter = 0; iter < 10000; iter++) {
        final len = prng.nextInt(64);
        final bytes = prng.nextBytes(len);

        try {
          final val = decode(bytes);
          // If decode succeeded:
          if (bytes.length > maxEncodedBytes) {
            _expectCborError(
              () => encodeChecked(val),
              CborErrorId.encodeTooLarge,
            );
          } else {
            final reEncoded = encodeChecked(val);
            expect(reEncoded).toEqual(bytes);
            final val2 = decode(reEncoded);
            expect(val2 == val).toBeTruthy();
          }
        } on CborError catch (e) {
          // Expected rejection: verify stable prefix and closed error id
          expect(e.toString().startsWith('canonical-cbor: ')).toBeTruthy();
          expect(CborErrorId.values.contains(e.id)).toBeTruthy();
        }
      }
      return const Pass();
    });

  exitCode = await runMain(suite, args);
}
