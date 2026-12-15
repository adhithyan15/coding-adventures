/// Reference mirrors and edge census for `coding_adventures_ipp`.
///
/// The `ref/` group transcribes the eight Rust `#[test]`s one by one
/// (same fixture, same mutations, same assertions, strengthened to
/// exact error equality where the source uses `matches!`). The
/// remaining groups pin the request shape, URI boundaries, every
/// header/group/name gate, the operation-group vocabulary, every
/// typed getter rule, precedence between gates, all 12 error messages
/// byte-for-byte, and the value semantics of every type.
library;

import 'dart:convert';
import 'dart:io';

import 'package:coding_adventures_ipp/ipp.dart';
import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';

/// The Rust `push_attribute` helper, for building fixtures.
void pushAttribute(List<int> out, int tag, String name, List<int> value) {
  final nameBytes = utf8.encode(name);
  out
    ..add(tag)
    ..add((nameBytes.length >> 8) & 0xff)
    ..add(nameBytes.length & 0xff)
    ..addAll(nameBytes)
    ..add((value.length >> 8) & 0xff)
    ..add(value.length & 0xff)
    ..addAll(value);
}

List<int> int32(int value) => [
      (value >> 24) & 0xff,
      (value >> 16) & 0xff,
      (value >> 8) & 0xff,
      value & 0xff,
    ];

/// The Rust `response` test helper, transcribed value-for-value.
List<int> response(int requestId) {
  final bytes = <int>[
    1,
    1,
    0,
    0,
    (requestId >> 24) & 0xff,
    (requestId >> 16) & 0xff,
    (requestId >> 8) & 0xff,
    requestId & 0xff,
    0x01,
  ];
  pushAttribute(bytes, 0x47, 'attributes-charset', utf8.encode('utf-8'));
  pushAttribute(
      bytes, 0x48, 'attributes-natural-language', utf8.encode('en-us'));
  bytes.add(0x04);
  pushAttribute(bytes, 0x42, 'printer-name', utf8.encode('Office'));
  pushAttribute(bytes, 0x41, 'printer-info', utf8.encode('Main printer'));
  pushAttribute(bytes, 0x41, 'printer-location', utf8.encode('Second floor'));
  pushAttribute(
      bytes, 0x41, 'printer-make-and-model', utf8.encode('Example Laser 2'));
  pushAttribute(bytes, 0x23, 'printer-state', int32(3));
  pushAttribute(bytes, 0x44, 'printer-state-reasons', utf8.encode('none'));
  pushAttribute(bytes, 0x22, 'printer-is-accepting-jobs', [1]);
  pushAttribute(bytes, 0x21, 'queued-job-count', int32(2));
  pushAttribute(bytes, 0x21, 'printer-up-time', int32(90));
  bytes.add(0x03);
  return bytes;
}

/// One fixture attribute: syntax tag, name, and raw value bytes.
class FixtureAttr {
  const FixtureAttr(this.tag, this.name, this.value);

  final int tag;
  final String name;
  final List<int> value;
}

List<FixtureAttr> defaultOpAttrs() => [
      FixtureAttr(0x47, 'attributes-charset', utf8.encode('utf-8')),
      FixtureAttr(0x48, 'attributes-natural-language', utf8.encode('en-us')),
    ];

List<FixtureAttr> defaultPrinterAttrs() => [
      FixtureAttr(0x42, 'printer-name', utf8.encode('Office')),
      FixtureAttr(0x41, 'printer-info', utf8.encode('Main printer')),
      FixtureAttr(0x41, 'printer-location', utf8.encode('Second floor')),
      FixtureAttr(
          0x41, 'printer-make-and-model', utf8.encode('Example Laser 2')),
      const FixtureAttr(0x23, 'printer-state', [0, 0, 0, 3]),
      FixtureAttr(0x44, 'printer-state-reasons', utf8.encode('none')),
      const FixtureAttr(0x22, 'printer-is-accepting-jobs', [1]),
      const FixtureAttr(0x21, 'queued-job-count', [0, 0, 0, 2]),
      const FixtureAttr(0x21, 'printer-up-time', [0, 0, 0, 90]),
    ];

/// A response with caller-chosen attribute sets in each group.
List<int> customResponse(int requestId,
    {List<FixtureAttr>? op, List<FixtureAttr>? printer}) {
  final bytes = <int>[
    1,
    1,
    0,
    0,
    (requestId >> 24) & 0xff,
    (requestId >> 16) & 0xff,
    (requestId >> 8) & 0xff,
    requestId & 0xff,
    0x01,
  ];
  for (final attr in op ?? defaultOpAttrs()) {
    pushAttribute(bytes, attr.tag, attr.name, attr.value);
  }
  bytes.add(0x04);
  for (final attr in printer ?? defaultPrinterAttrs()) {
    pushAttribute(bytes, attr.tag, attr.name, attr.value);
  }
  bytes.add(0x03);
  return bytes;
}

/// Index of the first [needle] window in [haystack], or -1.
int windowIndex(List<int> haystack, List<int> needle) {
  for (var i = 0; i + needle.length <= haystack.length; i++) {
    var hit = true;
    for (var j = 0; j < needle.length; j++) {
      if (haystack[i + j] != needle[j]) {
        hit = false;
        break;
      }
    }
    if (hit) {
      return i;
    }
  }
  return -1;
}

bool hasWindow(List<int> haystack, List<int> needle) =>
    windowIndex(haystack, needle) != -1;

/// Throws unless [fn] raises the [IppProtocolError] equal to [want].
void expectError(void Function() fn, IppProtocolError want) {
  try {
    fn();
  } on IppProtocolError catch (e) {
    expect(e == want).toBeTruthy();
    expect(e.hashCode == want.hashCode).toBeTruthy();
    expect(e.debugName == want.debugName).toBeTruthy();
    expect(e.toString() == want.toString()).toBeTruthy();
    return;
  }
  throw StateError('expected $want, completed cleanly');
}

Future<void> main(List<String> args) async {
  final suite = Suite()
    ..add('ref/encodes-fixed-get-printer-attributes-request', (_) {
      final bytes =
          encodeGetPrinterAttributes(7, 'ipp://127.0.0.1:631/ipp/print');
      expect(bytes.sublist(0, 8)).toEqual([1, 1, 0, 11, 0, 0, 0, 7]);
      expect(bytes.last == 0x03).toBeTruthy();
      for (final name in requestedAttributes) {
        expect(hasWindow(bytes, utf8.encode(name))).toBeTruthy();
      }
      expect(hasWindow(bytes, utf8.encode('Print-Job'))).toEqual(false);
      return const Pass();
    })
    ..add('ref/decodes-correlated-printer-status', (_) {
      final decoded = decodeGetPrinterAttributesResponse(response(9), 9);
      expect(decoded.printerName == 'Office').toBeTruthy();
      expect(decoded.printerInfo == 'Main printer').toBeTruthy();
      expect(decoded.printerLocation == 'Second floor').toBeTruthy();
      expect(decoded.printerMakeAndModel == 'Example Laser 2').toBeTruthy();
      expect(decoded.printerState == const PrinterStateIdle()).toBeTruthy();
      expect(decoded.printerStateReasons).toEqual(['none']);
      expect(decoded.printerIsAcceptingJobs).toBeTruthy();
      expect(decoded.queuedJobCount == 2).toBeTruthy();
      expect(decoded.printerUpTimeSeconds == 90).toBeTruthy();
      return const Pass();
    })
    ..add('ref/preserves-future-printer-state', (_) {
      final bytes = response(4);
      final position = windowIndex(bytes, utf8.encode('printer-state'));
      expect(position != -1).toBeTruthy();
      final valueOffset = position + 'printer-state'.length + 2;
      bytes.setRange(valueOffset, valueOffset + 4, int32(99));
      final decoded = decodeGetPrinterAttributesResponse(bytes, 4);
      expect(decoded.printerState == const PrinterStateUnknown(99))
          .toBeTruthy();
      expect(decoded.printerState.code == 99).toBeTruthy();
      return const Pass();
    })
    ..add('ref/rejects-mismatched-request-and-non-success-status', (_) {
      expectError(
        () => decodeGetPrinterAttributesResponse(response(1), 2),
        const RequestIdMismatch(expected: 2, actual: 1),
      );
      final bytes = response(1);
      bytes.setRange(2, 4, [0x04, 0x01]);
      expectError(
        () => decodeGetPrinterAttributesResponse(bytes, 1),
        const Status(0x0401),
      );
      return const Pass();
    })
    ..add('ref/rejects-wrong-type-duplicate-unknown-and-trailing-data', (_) {
      final wrongType = response(1);
      final position = windowIndex(wrongType, utf8.encode('queued-job-count'));
      expect(position != -1).toBeTruthy();
      wrongType[position - 3] = 0x44;
      expectError(
        () => decodeGetPrinterAttributesResponse(wrongType, 1),
        const InvalidValue(
            attribute: 'queued-job-count', expected: 'one four-byte integer'),
      );

      final duplicate = response(1);
      final end = duplicate.removeLast();
      pushAttribute(duplicate, 0x42, 'printer-name', utf8.encode('Other'));
      duplicate.add(end);
      expectError(
        () => decodeGetPrinterAttributesResponse(duplicate, 1),
        const DuplicateAttribute('printer-name'),
      );

      final unknown = response(1);
      final end2 = unknown.removeLast();
      pushAttribute(unknown, 0x44, 'job-state', utf8.encode('pending'));
      unknown.add(end2);
      expectError(
        () => decodeGetPrinterAttributesResponse(unknown, 1),
        const UnexpectedAttribute('job-state'),
      );

      final trailing = [...response(1), 0];
      expectError(
        () => decodeGetPrinterAttributesResponse(trailing, 1),
        const TrailingData(),
      );
      return const Pass();
    })
    ..add('ref/rejects-missing-and-malformed-values', (_) {
      final truncated = response(1)..removeLast();
      expectError(
        () => decodeGetPrinterAttributesResponse(truncated, 1),
        const Truncated(),
      );

      final negative = response(1);
      final position = windowIndex(negative, utf8.encode('queued-job-count'));
      expect(position != -1).toBeTruthy();
      final valueOffset = position + 'queued-job-count'.length + 2;
      negative.setRange(valueOffset, valueOffset + 4, int32(-1));
      expectError(
        () => decodeGetPrinterAttributesResponse(negative, 1),
        const InvalidValue(
            attribute: 'queued-job-count', expected: 'a non-negative integer'),
      );

      final invalidState = response(1);
      final statePosition =
          windowIndex(invalidState, utf8.encode('printer-state'));
      expect(statePosition != -1).toBeTruthy();
      final stateOffset = statePosition + 'printer-state'.length + 2;
      invalidState.setRange(stateOffset, stateOffset + 4, int32(2));
      expectError(
        () => decodeGetPrinterAttributesResponse(invalidState, 1),
        const InvalidValue(
            attribute: 'printer-state',
            expected: 'a standardized or future positive printer-state enum'),
      );
      return const Pass();
    })
    ..add('ref/rejects-missing-repeated-or-out-of-order-groups', (_) {
      final printerFirst = response(1);
      printerFirst[8] = 0x04;
      expectError(
        () => decodeGetPrinterAttributesResponse(printerFirst, 1),
        const UnexpectedGroup(0x04),
      );

      final repeatedOperation = response(1);
      final printerGroup = repeatedOperation.indexOf(0x04);
      expect(printerGroup != -1).toBeTruthy();
      repeatedOperation[printerGroup] = 0x01;
      expectError(
        () => decodeGetPrinterAttributesResponse(repeatedOperation, 1),
        const UnexpectedGroup(0x01),
      );

      final missingPrinter = response(1).sublist(0, printerGroup)..add(0x03);
      expectError(
        () => decodeGetPrinterAttributesResponse(missingPrinter, 1),
        const MissingAttribute('printer-name'),
      );
      return const Pass();
    })
    ..add('ref/rejects-unbounded-or-unsafe-requests', (_) {
      expectError(
        () => encodeGetPrinterAttributes(0, 'ipp://127.0.0.1/ipp/print'),
        const Validation('request id must be non-zero'),
      );
      expectError(
        () => encodeGetPrinterAttributes(1, 'http://127.0.0.1/ipp/print'),
        const Validation('printer URI must be a bounded printable ipp URI'),
      );
      expectError(
        () => encodeGetPrinterAttributes(1, 'ipp://127.0.0.1/ipp/\r\nprint'),
        const Validation('printer URI must be a bounded printable ipp URI'),
      );
      return const Pass();
    })
    ..add('edge/encode-uri-boundaries', (_) {
      const badUri =
          Validation('printer URI must be a bounded printable ipp URI');
      // Seven bytes is the shortest encodable URI.
      final min = encodeGetPrinterAttributes(1, 'ipp://a');
      expect(min.length == 337 - 29 + 7).toBeTruthy();
      expectError(() => encodeGetPrinterAttributes(1, 'ipp://'), badUri);
      expectError(() => encodeGetPrinterAttributes(1, ''), badUri);
      // 1024 bytes encodes; 1025 does not.
      final long = 'ipp://${'a' * 1018}';
      expect(utf8.encode(long).length == 1024).toBeTruthy();
      expect(encodeGetPrinterAttributes(1, long).length == 337 - 29 + 1024)
          .toBeTruthy();
      expectError(() => encodeGetPrinterAttributes(1, '${long}a'), badUri);
      // One multibyte character breaks ASCII-only and the length cap.
      expectError(
          () => encodeGetPrinterAttributes(1, 'ipp://caf\u00e9/print'), badUri);
      expectError(
          () => encodeGetPrinterAttributes(1, 'ipp://x/y\u007fz'), badUri);
      expectError(
          () => encodeGetPrinterAttributes(1, 'ipp://host/a b'), badUri);
      expectError(
          () => encodeGetPrinterAttributes(1, 'IPP://host/print'), badUri);
      expectError(
          () => encodeGetPrinterAttributes(1, 'ipp:/host/print'), badUri);
      return const Pass();
    })
    ..add('edge/encode-request-id-range', (_) {
      final max = encodeGetPrinterAttributes(0xffffffff, 'ipp://a');
      expect(max.sublist(4, 8)).toEqual([0xff, 0xff, 0xff, 0xff]);
      expectError(
        () => encodeGetPrinterAttributes(-1, 'ipp://a'),
        const Validation('request id must be a 32-bit value'),
      );
      expectError(
        () => encodeGetPrinterAttributes(0x100000000, 'ipp://a'),
        const Validation('request id must be a 32-bit value'),
      );
      // Zero is rejected even with a bad URI: the id gate runs first.
      expectError(
        () => encodeGetPrinterAttributes(0, 'http://x'),
        const Validation('request id must be non-zero'),
      );
      return const Pass();
    })
    ..add('edge/encode-request-shape', (_) {
      final bytes =
          encodeGetPrinterAttributes(7, 'ipp://127.0.0.1:631/ipp/print');
      // Oracle length: the elided continuation values keep it at 337.
      expect(bytes.length == 337).toBeTruthy();
      expect(bytes[8] == 0x01).toBeTruthy();
      // The requested-attributes name appears exactly once; the other
      // eight values ride nameless continuations.
      final nameBytes = utf8.encode('requested-attributes');
      var count = 0;
      for (var i = 0; i + nameBytes.length <= bytes.length; i++) {
        var hit = true;
        for (var j = 0; j < nameBytes.length; j++) {
          if (bytes[i + j] != nameBytes[j]) {
            hit = false;
            break;
          }
        }
        if (hit) {
          count++;
        }
      }
      expect(count == 1).toBeTruthy();
      return const Pass();
    })
    ..add('edge/decode-header-gates', (_) {
      expectError(
          () => decodeGetPrinterAttributesResponse([], 1), const Truncated());
      expectError(
          () => decodeGetPrinterAttributesResponse([1], 1), const Truncated());
      // Two bytes are enough to fail the version gate.
      expectError(() => decodeGetPrinterAttributesResponse([2, 0], 1),
          const UnsupportedVersion(major: 2, minor: 0));
      expectError(() => decodeGetPrinterAttributesResponse([1, 0], 1),
          const UnsupportedVersion(major: 1, minor: 0));
      // Three bytes: the version passes, the status read truncates.
      expectError(() => decodeGetPrinterAttributesResponse([1, 1, 0], 1),
          const Truncated());
      // A bad status beats a short request id.
      expectError(() => decodeGetPrinterAttributesResponse([1, 1, 4, 1], 1),
          const Status(0x0401));
      expectError(
          () => decodeGetPrinterAttributesResponse([1, 1, 0, 0, 0, 0, 0], 1),
          const Truncated());
      expectError(
          () => decodeGetPrinterAttributesResponse(List.filled(65537, 0), 1),
          const MessageTooLarge(limit: 65536));
      // Exactly at the ceiling, the version gate runs instead.
      expectError(
          () => decodeGetPrinterAttributesResponse(List.filled(65536, 0), 1),
          const UnsupportedVersion(major: 0, minor: 0));
      return const Pass();
    })
    ..add('edge/decode-group-order', (_) {
      // A value tag before any group tag names its own tag.
      expectError(
          () => decodeGetPrinterAttributesResponse(
              [1, 1, 0, 0, 0, 0, 0, 1, 0x41, 0, 1, 0x61, 0, 1, 0x62], 1),
          const UnexpectedGroup(0x41));
      for (final tag in [0x02, 0x05, 0x0f]) {
        expectError(
            () => decodeGetPrinterAttributesResponse(
                [1, 1, 0, 0, 0, 0, 0, 1, tag], 1),
            UnexpectedGroup(tag));
      }
      // Operation after printer, and printer twice, both fail.
      final opAfter = response(1);
      opAfter.insert(opAfter.indexOf(0x04) + 1, 0x01);
      expectError(() => decodeGetPrinterAttributesResponse(opAfter, 1),
          const UnexpectedGroup(0x01));
      final printerTwice = response(1);
      final end = printerTwice.removeLast();
      printerTwice.add(0x04);
      printerTwice.add(end);
      expectError(() => decodeGetPrinterAttributesResponse(printerTwice, 1),
          const UnexpectedGroup(0x04));
      // Header plus end tag only: the operation group never delivers
      // the charset, so the missing attribute names it, not TrailingData.
      expectError(
          () => decodeGetPrinterAttributesResponse(
              [1, 1, 0, 0, 0, 0, 0, 1, 0x01, 0x03], 1),
          const MissingAttribute('attributes-charset'));
      return const Pass();
    })
    ..add('edge/decode-attribute-names', (_) {
      // A nameless value with no preceding name names the placeholder.
      expectError(
          () => decodeGetPrinterAttributesResponse(
              customResponse(1, op: [
                const FixtureAttr(0x47, '', [0x75]),
              ]),
              1),
          const InvalidValue(
              attribute: '<additional-value>',
              expected: 'preceded by a named attribute'));
      // Names must be bounded printable ASCII.
      for (final bad in [
        'bad name',
        'tab\tname',
        'del\x7fname',
        'caf\u00e9',
        'x' * 256,
      ]) {
        expectError(
            () => decodeGetPrinterAttributesResponse(
                customResponse(1, op: [
                  FixtureAttr(0x47, bad, utf8.encode('utf-8')),
                  FixtureAttr(0x48, 'attributes-natural-language',
                      utf8.encode('en-us')),
                ]),
                1),
            const InvalidValue(
                attribute: '<attribute-name>',
                expected: 'bounded printable ASCII'));
      }
      // A 255-byte printable name parses (then fails the vocabulary).
      final longName = 'n' * 255;
      expectError(
          () => decodeGetPrinterAttributesResponse(
              customResponse(1, op: [
                FixtureAttr(0x47, longName, utf8.encode('utf-8')),
                FixtureAttr(
                    0x48, 'attributes-natural-language', utf8.encode('en-us')),
              ]),
              1),
          UnexpectedAttribute(longName));
      return const Pass();
    })
    ..add('edge/decode-operation-group', (_) {
      // Unknown operation attributes fail in sorted order.
      expectError(
          () => decodeGetPrinterAttributesResponse(
              customResponse(1, op: [
                ...defaultOpAttrs(),
                FixtureAttr(0x44, 'zebra', utf8.encode('z')),
                FixtureAttr(0x44, 'apple', utf8.encode('a')),
              ]),
              1),
          const UnexpectedAttribute('apple'));
      // The charset match is ASCII case-insensitive.
      final upper = decodeGetPrinterAttributesResponse(
          customResponse(1, op: [
            FixtureAttr(0x47, 'attributes-charset', utf8.encode('UTF-8')),
            ...defaultOpAttrs().sublist(1),
          ]),
          1);
      expect(upper.printerName == 'Office').toBeTruthy();
      expectError(
          () => decodeGetPrinterAttributesResponse(
              customResponse(1, op: [
                FixtureAttr(0x47, 'attributes-charset', utf8.encode('latin-1')),
                ...defaultOpAttrs().sublist(1),
              ]),
              1),
          const InvalidValue(
              attribute: 'attributes-charset', expected: 'utf-8'));
      expectError(
          () => decodeGetPrinterAttributesResponse(
              customResponse(1, op: [defaultOpAttrs()[1]]), 1),
          const MissingAttribute('attributes-charset'));
      // The language tag is bounded alphanumeric-plus-dash ASCII.
      for (final bad in [
        'en us',
        'en_us',
        'en-us!',
        'x' * 36,
        'en-\u00e9',
      ]) {
        expectError(
            () => decodeGetPrinterAttributesResponse(
                customResponse(1, op: [
                  defaultOpAttrs()[0],
                  FixtureAttr(
                      0x48, 'attributes-natural-language', utf8.encode(bad)),
                ]),
                1),
            const InvalidValue(
                attribute: 'attributes-natural-language',
                expected: 'a bounded language tag'));
      }
      final lang35 = decodeGetPrinterAttributesResponse(
          customResponse(1, op: [
            defaultOpAttrs()[0],
            FixtureAttr(0x48, 'attributes-natural-language',
                utf8.encode('${'a' * 33}-b')),
          ]),
          1);
      expect(lang35.printerName == 'Office').toBeTruthy();
      expectError(
          () => decodeGetPrinterAttributesResponse(
              customResponse(1, op: [defaultOpAttrs()[0]]), 1),
          const MissingAttribute('attributes-natural-language'));
      // Optional status messages are validated when present.
      final withStatus = decodeGetPrinterAttributesResponse(
          customResponse(1, op: [
            ...defaultOpAttrs(),
            FixtureAttr(0x41, 'status-message', utf8.encode('all good')),
            FixtureAttr(0x41, 'detailed-status-message',
                utf8.encode('nothing pending')),
          ]),
          1);
      expect(withStatus.queuedJobCount == 2).toBeTruthy();
      expectError(
          () => decodeGetPrinterAttributesResponse(
              customResponse(1, op: [
                ...defaultOpAttrs(),
                FixtureAttr(0x44, 'status-message', utf8.encode('all good')),
              ]),
              1),
          const InvalidValue(
              attribute: 'status-message',
              expected: 'the standardized string syntax'));
      expectError(
          () => decodeGetPrinterAttributesResponse(
              customResponse(1, op: [
                ...defaultOpAttrs(),
                FixtureAttr(0x41, 'status-message', utf8.encode('one')),
                const FixtureAttr(0x41, '', [0x6f]),
              ]),
              1),
          const DuplicateAttribute('status-message'));
      // A named repeat in the operation group fails at read time.
      expectError(
          () => decodeGetPrinterAttributesResponse(
              customResponse(1, op: [...defaultOpAttrs(), defaultOpAttrs()[0]]),
              1),
          const DuplicateAttribute('attributes-charset'));
      return const Pass();
    })
    ..add('edge/decode-printer-text', (_) {
      List<FixtureAttr> withName(FixtureAttr name) {
        final attrs = defaultPrinterAttrs();
        attrs[0] = name;
        return attrs;
      }

      // The name demands the name syntax; info accepts the text syntax.
      expectError(
          () => decodeGetPrinterAttributesResponse(
              customResponse(1,
                  printer: withName(FixtureAttr(
                      0x41, 'printer-name', utf8.encode('Office')))),
              1),
          const InvalidValue(
              attribute: 'printer-name',
              expected: 'the standardized string syntax'));
      for (final bad in <List<int>>[
        [],
        [0x41, 0x0a],
        [0x7f],
        List.filled(256, 0x61),
        [0xff],
        [0xc3],
      ]) {
        final malformed = bad.length == 1 && (bad[0] == 0xff || bad[0] == 0xc3);
        final expected = malformed
            ? 'UTF-8 text'
            : 'non-empty bounded UTF-8 text without control characters';
        expectError(
            () => decodeGetPrinterAttributesResponse(
                customResponse(1,
                    printer: withName(FixtureAttr(0x42, 'printer-name', bad))),
                1),
            InvalidValue(attribute: 'printer-name', expected: expected));
      }
      // Multibyte UTF-8 without controls decodes.
      final cafe = decodeGetPrinterAttributesResponse(
          customResponse(1,
              printer: withName(
                  FixtureAttr(0x42, 'printer-name', utf8.encode('caf\u00e9')))),
          1);
      expect(cafe.printerName == 'caf\u00e9').toBeTruthy();
      // Info and location are optional; a second value duplicates.
      final sparse = decodeGetPrinterAttributesResponse(
          customResponse(1,
              printer: defaultPrinterAttrs()
                  .where((attr) =>
                      attr.name != 'printer-info' &&
                      attr.name != 'printer-location')
                  .toList()),
          1);
      expect(sparse.printerInfo == null).toBeTruthy();
      expect(sparse.printerLocation == null).toBeTruthy();
      final infoTwice = defaultPrinterAttrs();
      infoTwice.insert(2, FixtureAttr(0x41, '', utf8.encode('second')));
      expectError(
          () => decodeGetPrinterAttributesResponse(
              customResponse(1, printer: infoTwice), 1),
          const DuplicateAttribute('printer-info'));
      expectError(
          () => decodeGetPrinterAttributesResponse(
              customResponse(1,
                  printer: defaultPrinterAttrs()
                      .where((attr) => attr.name != 'printer-name')
                      .toList()),
              1),
          const MissingAttribute('printer-name'));
      return const Pass();
    })
    ..add('edge/decode-numbers', (_) {
      List<FixtureAttr> withQueued(List<int> value, {int tag = 0x21}) {
        final attrs = defaultPrinterAttrs();
        attrs[7] = FixtureAttr(tag, 'queued-job-count', value);
        return attrs;
      }

      // Wrong tag or wrong width both name the four-byte integer.
      for (final probe in [
        ([0, 0, 0, 2], 0x44),
        ([0, 0, 2], 0x21),
        ([0, 0, 0, 2, 0], 0x21),
      ]) {
        expectError(
            () => decodeGetPrinterAttributesResponse(
                customResponse(1, printer: withQueued(probe.$1, tag: probe.$2)),
                1),
            const InvalidValue(
                attribute: 'queued-job-count',
                expected: 'one four-byte integer'));
      }
      expectError(
          () => decodeGetPrinterAttributesResponse(
              customResponse(1, printer: withQueued(int32(-1))), 1),
          const InvalidValue(
              attribute: 'queued-job-count',
              expected: 'a non-negative integer'));
      final ceiling = decodeGetPrinterAttributesResponse(
          customResponse(1, printer: withQueued(int32(0x7fffffff))), 1);
      expect(ceiling.queuedJobCount == 0x7fffffff).toBeTruthy();
      // Up time follows the same rules.
      final upAttrs = defaultPrinterAttrs();
      upAttrs[8] = FixtureAttr(0x21, 'printer-up-time', int32(-1));
      expectError(
          () => decodeGetPrinterAttributesResponse(
              customResponse(1, printer: upAttrs), 1),
          const InvalidValue(
              attribute: 'printer-up-time',
              expected: 'a non-negative integer'));
      // Every named state plus the unknown boundary.
      for (final probe in [(3, 'idle'), (4, 'processing'), (5, 'stopped')]) {
        final attrs = defaultPrinterAttrs();
        attrs[4] = FixtureAttr(0x23, 'printer-state', int32(probe.$1));
        final decoded = decodeGetPrinterAttributesResponse(
            customResponse(1, printer: attrs), 1);
        expect(decoded.printerState.asString == probe.$2).toBeTruthy();
        expect(decoded.printerState.code == probe.$1).toBeTruthy();
      }
      final futureAttrs = defaultPrinterAttrs();
      futureAttrs[4] = FixtureAttr(0x23, 'printer-state', int32(6));
      final future = decodeGetPrinterAttributesResponse(
          customResponse(1, printer: futureAttrs), 1);
      expect(future.printerState == const PrinterStateUnknown(6)).toBeTruthy();
      expect(future.printerState.asString == 'unknown').toBeTruthy();
      expect(future.printerState.code == 6).toBeTruthy();
      // Each numeric getter names its own absence.
      for (final name in [
        'printer-state',
        'printer-is-accepting-jobs',
        'queued-job-count',
        'printer-up-time',
      ]) {
        final attrs =
            defaultPrinterAttrs().where((attr) => attr.name != name).toList();
        expectError(
            () => decodeGetPrinterAttributesResponse(
                customResponse(1, printer: attrs), 1),
            MissingAttribute(name));
      }
      for (final code in [0, -3, -2147483648]) {
        final attrs = defaultPrinterAttrs();
        attrs[4] = FixtureAttr(0x23, 'printer-state', int32(code));
        expectError(
            () => decodeGetPrinterAttributesResponse(
                customResponse(1, printer: attrs), 1),
            const InvalidValue(
                attribute: 'printer-state',
                expected:
                    'a standardized or future positive printer-state enum'));
      }
      // The boolean is one canonical octet.
      for (final probe in [
        ([1], true),
        ([0], false),
      ]) {
        final attrs = defaultPrinterAttrs();
        attrs[6] = FixtureAttr(0x22, 'printer-is-accepting-jobs', probe.$1);
        final decoded = decodeGetPrinterAttributesResponse(
            customResponse(1, printer: attrs), 1);
        expect(decoded.printerIsAcceptingJobs == probe.$2).toBeTruthy();
      }
      for (final bad in <List<int>>[
        [2],
        [0xff],
        [],
        [1, 0],
      ]) {
        final attrs = defaultPrinterAttrs();
        attrs[6] = FixtureAttr(0x22, 'printer-is-accepting-jobs', bad);
        expectError(
            () => decodeGetPrinterAttributesResponse(
                customResponse(1, printer: attrs), 1),
            const InvalidValue(
                attribute: 'printer-is-accepting-jobs',
                expected: 'one canonical boolean octet'));
      }
      return const Pass();
    })
    ..add('edge/decode-state-reasons', (_) {
      // Reasons are required: absence names the attribute.
      expectError(
          () => decodeGetPrinterAttributesResponse(
              customResponse(1,
                  printer: defaultPrinterAttrs()
                      .where((attr) => attr.name != 'printer-state-reasons')
                      .toList()),
              1),
          const MissingAttribute('printer-state-reasons'));
      // 32 values decode; the 33rd breaks the cardinality.
      List<FixtureAttr> reasons(List<String> values) {
        final attrs = defaultPrinterAttrs();
        final index =
            attrs.indexWhere((attr) => attr.name == 'printer-state-reasons');
        final head = attrs.sublist(0, index);
        final tail = attrs.sublist(index + 1);
        return [
          ...head,
          FixtureAttr(0x44, 'printer-state-reasons', utf8.encode(values[0])),
          for (final extra in values.sublist(1))
            FixtureAttr(0x44, '', utf8.encode(extra)),
          ...tail,
        ];
      }

      final full = decodeGetPrinterAttributesResponse(
          customResponse(1,
              printer: reasons([for (var i = 0; i < 32; i++) 'r$i'])),
          1);
      expect(full.printerStateReasons.length == 32).toBeTruthy();
      expectError(
          () => decodeGetPrinterAttributesResponse(
              customResponse(1,
                  printer: reasons([for (var i = 0; i < 33; i++) 'r$i'])),
              1),
          const InvalidValue(
              attribute: 'printer-state-reasons',
              expected: '1..=32 keyword values'));
      // Each value must be bounded printable ASCII without spaces.
      for (final bad in <List<int>>[
        [],
        [0x61, 0x20],
        [0x09],
        [0x80],
        List.filled(256, 0x61),
      ]) {
        final attrs = defaultPrinterAttrs();
        attrs[5] = FixtureAttr(0x44, 'printer-state-reasons', bad);
        expectError(
            () => decodeGetPrinterAttributesResponse(
                customResponse(1, printer: attrs), 1),
            const InvalidValue(
                attribute: 'printer-state-reasons',
                expected: 'bounded printable ASCII keywords'));
      }
      final wrongTag = defaultPrinterAttrs();
      wrongTag[5] =
          FixtureAttr(0x41, 'printer-state-reasons', utf8.encode('none'));
      expectError(
          () => decodeGetPrinterAttributesResponse(
              customResponse(1, printer: wrongTag), 1),
          const InvalidValue(
              attribute: 'printer-state-reasons',
              expected: 'bounded printable ASCII keywords'));
      // Repeats duplicate; distinct values come back sorted.
      expectError(
          () => decodeGetPrinterAttributesResponse(
              customResponse(1, printer: reasons(['a', 'b', 'a'])), 1),
          const DuplicateAttribute('printer-state-reasons'));
      final sorted = decodeGetPrinterAttributesResponse(
          customResponse(1, printer: reasons(['b', 'a'])), 1);
      expect(sorted.printerStateReasons).toEqual(['a', 'b']);
      return const Pass();
    })
    ..add('edge/decode-precedence', (_) {
      // A read-time duplicate beats trailing data after the end tag.
      final duplicate = response(1);
      final end = duplicate.removeLast();
      pushAttribute(duplicate, 0x42, 'printer-name', utf8.encode('Other'));
      duplicate.add(end);
      duplicate.add(0);
      expectError(() => decodeGetPrinterAttributesResponse(duplicate, 1),
          const DuplicateAttribute('printer-name'));
      // A truncated value beats a later duplicate: the cursor fails first.
      final cut = response(1).sublist(0, 40);
      expectError(
          () => decodeGetPrinterAttributesResponse(cut, 1), const Truncated());
      // The operation group is validated before the printer group.
      final both = customResponse(1, op: [
        defaultOpAttrs()[1]
      ], printer: [
        ...defaultPrinterAttrs(),
        FixtureAttr(0x44, 'job-state', utf8.encode('pending')),
      ]);
      expectError(() => decodeGetPrinterAttributesResponse(both, 1),
          const MissingAttribute('attributes-charset'));
      // Constructor order: the name gate runs before the queued gate.
      final sparse = customResponse(1,
          printer: defaultPrinterAttrs()
              .where((attr) =>
                  attr.name != 'printer-name' &&
                  attr.name != 'queued-job-count')
              .toList());
      expectError(() => decodeGetPrinterAttributesResponse(sparse, 1),
          const MissingAttribute('printer-name'));
      return const Pass();
    })
    ..add('edge/error-messages', (_) {
      final probes = <IppProtocolError, String>{
        const Validation('request id must be non-zero'):
            'invalid IPP input: request id must be non-zero',
        const Truncated(): 'truncated IPP message',
        const MessageTooLarge(limit: 65536): 'IPP message exceeds 65536 bytes',
        const UnsupportedVersion(major: 2, minor: 0):
            'unsupported IPP version 2.0',
        const Status(0x0401): 'IPP response returned status 0x0401',
        const Status(0x0005): 'IPP response returned status 0x0005',
        const RequestIdMismatch(expected: 2, actual: 1):
            'IPP response request id 1 does not match 2',
        const UnexpectedGroup(0x04): 'unexpected IPP group tag 0x04',
        const UnexpectedAttribute('job-state'):
            'unexpected IPP attribute `job-state`',
        const InvalidValue(
                attribute: 'printer-state-reasons',
                expected: '1..=32 keyword values'):
            'IPP attribute `printer-state-reasons` must be 1..=32 keyword values',
        const DuplicateAttribute('printer-name'):
            'duplicate IPP attribute `printer-name`',
        const MissingAttribute('printer-name'):
            'IPP response is missing `printer-name`',
        const TrailingData(): 'IPP response contains trailing data',
      };
      for (final entry in probes.entries) {
        expect(entry.key.toString() == entry.value).toBeTruthy();
      }
      // Twelve variants plus the status-padding probe.
      expect(probes.length == 13).toBeTruthy();
      return const Pass();
    })
    ..add('edge/value-semantics', (_) {
      expect(getPrinterAttributesOperation == 0x000b).toBeTruthy();
      expect(successfulOkStatus == 0).toBeTruthy();
      expect(maxMessageBytes == 65536).toBeTruthy();
      expect(maxTextBytes == 255).toBeTruthy();
      expect(maxStateReasons == 32).toBeTruthy();
      expect(requestedAttributes.length == 9).toBeTruthy();
      expect(requestedAttributes.first == 'printer-name').toBeTruthy();
      expect(requestedAttributes.last == 'printer-up-time').toBeTruthy();
      expect(ippVersion == '0.1.0').toBeTruthy();
      // Error equality is structural; neighbors stay unequal.
      expect(const Status(1) == const Status(1)).toBeTruthy();
      expect(const Status(1) == const Status(2)).toEqual(false);
      expect(const Status(1).hashCode == const Status(1).hashCode).toBeTruthy();
      expect(const Truncated() == const TrailingData()).toEqual(false);
      expect(const MissingAttribute('a') == const DuplicateAttribute('a'))
          .toEqual(false);
      expect(const Validation('x') == const Validation('x')).toBeTruthy();
      expect(const Validation('x') == const Validation('y')).toEqual(false);
      expect(const RequestIdMismatch(expected: 1, actual: 2) ==
              const RequestIdMismatch(expected: 1, actual: 2))
          .toBeTruthy();
      expect(const RequestIdMismatch(expected: 1, actual: 2) ==
              const RequestIdMismatch(expected: 2, actual: 2))
          .toEqual(false);
      expect(const UnsupportedVersion(major: 1, minor: 1) ==
              const UnsupportedVersion(major: 1, minor: 1))
          .toBeTruthy();
      expect(const InvalidValue(attribute: 'a', expected: 'b') ==
              const InvalidValue(attribute: 'a', expected: 'b'))
          .toBeTruthy();
      expect(const InvalidValue(attribute: 'a', expected: 'b') ==
              const InvalidValue(attribute: 'a', expected: 'c'))
          .toEqual(false);
      expect(const MessageTooLarge(limit: 1) == const MessageTooLarge(limit: 2))
          .toEqual(false);
      expect(const UnexpectedGroup(1) == const UnexpectedGroup(2))
          .toEqual(false);
      expect(const UnexpectedAttribute('a') == const UnexpectedAttribute('b'))
          .toEqual(false);
      // Printer states round-trip through codes and names.
      expect(PrinterState.fromCode(3) == const PrinterStateIdle()).toBeTruthy();
      expect(PrinterState.fromCode(4) == const PrinterStateProcessing())
          .toBeTruthy();
      expect(PrinterState.fromCode(5) == const PrinterStateStopped())
          .toBeTruthy();
      expect(PrinterState.fromCode(99) == const PrinterStateUnknown(99))
          .toBeTruthy();
      expect(const PrinterStateIdle().toString() == 'PrinterState.idle')
          .toBeTruthy();
      expect(const PrinterStateProcessing().toString() ==
              'PrinterState.processing')
          .toBeTruthy();
      expect(const PrinterStateStopped().toString() == 'PrinterState.stopped')
          .toBeTruthy();
      expect(const PrinterStateUnknown(7).toString() ==
              'PrinterState.unknown(7)')
          .toBeTruthy();
      expect(const PrinterStateIdle() == const PrinterStateStopped())
          .toEqual(false);
      expect(const PrinterStateUnknown(7) == const PrinterStateUnknown(8))
          .toEqual(false);
      expect(const PrinterStateIdle().hashCode == 3).toBeTruthy();
      expect(const PrinterStateProcessing().hashCode == 4).toBeTruthy();
      expect(const PrinterStateStopped().hashCode == 5).toBeTruthy();
      expect(const PrinterStateUnknown(7).hashCode == 7.hashCode).toBeTruthy();
      // Attribute records compare field by field.
      PrinterAttributes office() => PrinterAttributes(
            printerName: 'Office',
            printerInfo: 'Main printer',
            printerLocation: 'Second floor',
            printerMakeAndModel: 'Example Laser 2',
            printerState: const PrinterStateIdle(),
            printerStateReasons: ['none'],
            printerIsAcceptingJobs: true,
            queuedJobCount: 2,
            printerUpTimeSeconds: 90,
          );
      expect(office() == office()).toBeTruthy();
      expect(office().hashCode == office().hashCode).toBeTruthy();
      expect(office().toString() ==
              'PrinterAttributes(Office, PrinterState.idle, 2 queued)')
          .toBeTruthy();
      final renamed = office();
      final other = PrinterAttributes(
        printerName: 'Other',
        printerInfo: renamed.printerInfo,
        printerLocation: renamed.printerLocation,
        printerMakeAndModel: renamed.printerMakeAndModel,
        printerState: renamed.printerState,
        printerStateReasons: renamed.printerStateReasons,
        printerIsAcceptingJobs: renamed.printerIsAcceptingJobs,
        printerUpTimeSeconds: renamed.printerUpTimeSeconds,
        queuedJobCount: renamed.queuedJobCount,
      );
      expect(office() == other).toEqual(false);
      expect(office() == 'Office').toEqual(false);
      final relabeled = PrinterAttributes(
        printerName: renamed.printerName,
        printerInfo: renamed.printerInfo,
        printerLocation: renamed.printerLocation,
        printerMakeAndModel: renamed.printerMakeAndModel,
        printerState: renamed.printerState,
        printerStateReasons: ['none', 'media-low'],
        printerIsAcceptingJobs: renamed.printerIsAcceptingJobs,
        printerUpTimeSeconds: renamed.printerUpTimeSeconds,
        queuedJobCount: renamed.queuedJobCount,
      );
      expect(office() == relabeled).toEqual(false);
      return const Pass();
    });
  exitCode = await runMain(suite, args);
}
