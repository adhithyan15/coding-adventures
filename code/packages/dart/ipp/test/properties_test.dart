/// Seeded properties for `coding_adventures_ipp`, on the in-lane
/// `pbt` engine: request shape invariants, a URI validity model,
/// decode totality over random and mutated bytes, a field round-trip
/// model, the printer-state code model, and the reasons sort/dedup
/// model.
library;

import 'dart:convert';
import 'dart:io';

import 'package:coding_adventures_ipp/ipp.dart';
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart'
    hide Fail, Pass, Verdict;
import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';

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

/// The URI validity model: byte length, scheme, ASCII, printables.
bool modelValidUri(String uri) {
  final byteLength = utf8.encode(uri).length;
  if (byteLength < 7 || byteLength > 1024) {
    return false;
  }
  if (!uri.startsWith('ipp://')) {
    return false;
  }
  for (final unit in uri.codeUnits) {
    if (unit > 0x7f || unit <= 0x20 || unit == 0x7f) {
      return false;
    }
  }
  return true;
}

/// Canonical verdict string for response decode.
String verdictDecode(List<int> bytes, int id) {
  try {
    final d = decodeGetPrinterAttributesResponse(bytes, id);
    return 'ok:${d.printerName}|${d.printerInfo}|${d.printerLocation}|'
        '${d.printerMakeAndModel}|${d.printerState.code}|'
        '${d.printerStateReasons.join(',')}|${d.printerIsAcceptingJobs}|'
        '${d.queuedJobCount}|${d.printerUpTimeSeconds}';
  } on IppProtocolError catch (e) {
    return 'err:${e.debugName}:$e';
  }
}

List<int> validResponse({
  required int id,
  String name = 'Office',
  String? info = 'Main printer',
  String? location = 'Second floor',
  String make = 'Example Laser 2',
  int state = 3,
  List<String> reasons = const ['none'],
  bool accepting = true,
  int queued = 2,
  int upTime = 90,
}) {
  final bytes = <int>[
    1, 1, 0, 0, //
    (id >> 24) & 0xff,
    (id >> 16) & 0xff,
    (id >> 8) & 0xff,
    id & 0xff,
    0x01,
  ];
  pushAttribute(bytes, 0x47, 'attributes-charset', utf8.encode('utf-8'));
  pushAttribute(
      bytes, 0x48, 'attributes-natural-language', utf8.encode('en-us'));
  bytes.add(0x04);
  pushAttribute(bytes, 0x42, 'printer-name', utf8.encode(name));
  if (info != null) {
    pushAttribute(bytes, 0x41, 'printer-info', utf8.encode(info));
  }
  if (location != null) {
    pushAttribute(bytes, 0x41, 'printer-location', utf8.encode(location));
  }
  pushAttribute(bytes, 0x41, 'printer-make-and-model', utf8.encode(make));
  pushAttribute(bytes, 0x23, 'printer-state', int32(state));
  pushAttribute(bytes, 0x44, 'printer-state-reasons', utf8.encode(reasons[0]));
  for (final extra in reasons.sublist(1)) {
    pushAttribute(bytes, 0x44, '', utf8.encode(extra));
  }
  pushAttribute(bytes, 0x22, 'printer-is-accepting-jobs', [accepting ? 1 : 0]);
  pushAttribute(bytes, 0x21, 'queued-job-count', int32(queued));
  pushAttribute(bytes, 0x21, 'printer-up-time', int32(upTime));
  bytes.add(0x03);
  return bytes;
}

Future<void> main(List<String> args) async {
  final suite = Suite()
    ..add('props/encode-shape-invariants', (_) {
      final gen = Gen.tuple2(
        Gen.integer(BigInt.one, BigInt.from(0xffffffff)),
        Gen.list(0, 40, Gen.u8()),
      );
      assertProperty(
        gen,
        (t) {
          final id = t.$1.toInt();
          final body = t.$2.map((b) => 0x61 + (b % 26)).toList();
          final uri = 'ipp://host/${String.fromCharCodes(body)}';
          final bytes = encodeGetPrinterAttributes(id, uri);
          if (bytes[0] != 1 || bytes[1] != 1) return false;
          if (bytes[2] != 0 || bytes[3] != 0x0b) return false;
          final roundTrip =
              (bytes[4] << 24) | (bytes[5] << 16) | (bytes[6] << 8) | bytes[7];
          if (roundTrip != id) return false;
          if (bytes[8] != 0x01 || bytes.last != 0x03) return false;
          if (bytes.length > maxMessageBytes) return false;
          // The continuation name rides exactly one window.
          final needle = utf8.encode('requested-attributes');
          var count = 0;
          for (var i = 0; i + needle.length <= bytes.length; i++) {
            var hit = true;
            for (var j = 0; j < needle.length; j++) {
              if (bytes[i + j] != needle[j]) {
                hit = false;
                break;
              }
            }
            if (hit) {
              count++;
            }
          }
          return count == 1;
        },
        PbtOptions(numTests: 300, seed: BigInt.from(21501)),
      );
      return const Pass();
    })
    ..add('props/uri-model-matches-encoder', (_) {
      assertProperty(
        Gen.list(0, 60, Gen.u8()),
        (chars) {
          final uri = String.fromCharCodes(chars);
          var threw = false;
          try {
            encodeGetPrinterAttributes(7, uri);
          } on Validation {
            threw = true;
          }
          return threw == !modelValidUri(uri);
        },
        PbtOptions(numTests: 800, seed: BigInt.from(21502)),
      );
      return const Pass();
    })
    ..add('props/decode-totality-and-determinism', (_) {
      assertProperty(
        Gen.bytes(0, 300),
        (input) {
          final bytes = input.toList();
          final first = verdictDecode(bytes, 1);
          if (verdictDecode(bytes, 1) != first) return false;
          return first.startsWith('ok:') || first.startsWith('err:');
        },
        PbtOptions(numTests: 800, seed: BigInt.from(21503)),
      );
      return const Pass();
    })
    ..add('props/mutation-totality-and-determinism', (_) {
      final gen = Gen.tuple3(
        Gen.integer(BigInt.zero, BigInt.from(2)),
        Gen.integer(BigInt.zero, BigInt.from(400)),
        Gen.u8(),
      );
      assertProperty(
        gen,
        (t) {
          final base = validResponse(id: 9);
          final kind = t.$1.toInt();
          final at = t.$2.toInt() % (base.length + 1);
          final byte = t.$3;
          final mutated = base.toList();
          if (kind == 0 && mutated.isNotEmpty) {
            mutated[at % mutated.length] = byte;
          } else if (kind == 1 && mutated.isNotEmpty) {
            mutated.removeAt(at % mutated.length);
          } else {
            mutated.insert(at, byte);
          }
          final first = verdictDecode(mutated, 9);
          if (verdictDecode(mutated, 9) != first) return false;
          return first.startsWith('ok:') || first.startsWith('err:');
        },
        PbtOptions(numTests: 800, seed: BigInt.from(21504)),
      );
      return const Pass();
    })
    ..add('props/field-round-trip', (_) {
      final gen = Gen.tuple3(
        Gen.list(1, 20, Gen.u8()),
        Gen.tuple2(
          Gen.integer(BigInt.from(3), BigInt.from(200)),
          Gen.boolean(),
        ),
        Gen.tuple2(
          Gen.integer(BigInt.zero, BigInt.from(0x7fffffff)),
          Gen.integer(BigInt.zero, BigInt.from(0x7fffffff)),
        ),
      );
      assertProperty(
        gen,
        (t) {
          final safe = t.$1.map((b) => 0x61 + (b % 26)).toList();
          final word = String.fromCharCodes(safe);
          final state = t.$2.$1.toInt();
          final accepting = t.$2.$2;
          final queued = t.$3.$1.toInt();
          final upTime = t.$3.$2.toInt();
          final decoded = decodeGetPrinterAttributesResponse(
              validResponse(
                id: 5,
                name: 'n$word',
                info: null,
                location: 'l$word',
                make: 'm$word',
                state: state,
                reasons: ['b$word', 'a$word'],
                accepting: accepting,
                queued: queued,
                upTime: upTime,
              ),
              5);
          return decoded.printerName == 'n$word' &&
              decoded.printerInfo == null &&
              decoded.printerLocation == 'l$word' &&
              decoded.printerMakeAndModel == 'm$word' &&
              decoded.printerState == PrinterState.fromCode(state) &&
              decoded.printerStateReasons.length == 2 &&
              decoded.printerStateReasons[0] == 'a$word' &&
              decoded.printerStateReasons[1] == 'b$word' &&
              decoded.printerIsAcceptingJobs == accepting &&
              decoded.queuedJobCount == queued &&
              decoded.printerUpTimeSeconds == upTime;
        },
        PbtOptions(numTests: 300, seed: BigInt.from(21505)),
      );
      return const Pass();
    })
    ..add('props/state-code-model', (_) {
      assertProperty(
        Gen.integer(BigInt.from(-2147483648), BigInt.from(2147483647)),
        (v) {
          final code = v.toInt();
          IppProtocolError? error;
          PrinterState? state;
          try {
            state = decodeGetPrinterAttributesResponse(
                    validResponse(id: 3, state: code), 3)
                .printerState;
          } on IppProtocolError catch (e) {
            error = e;
          }
          if (code < 3) {
            return error ==
                const InvalidValue(
                    attribute: 'printer-state',
                    expected:
                        'a standardized or future positive printer-state enum');
          }
          return error == null && state == PrinterState.fromCode(code);
        },
        PbtOptions(numTests: 500, seed: BigInt.from(21506)),
      );
      return const Pass();
    })
    ..add('props/reasons-dedup-model', (_) {
      assertProperty(
        Gen.list(1, 6, Gen.integer(BigInt.zero, BigInt.from(3))),
        (v) {
          final reasons = [for (final n in v) 'k${n.toInt()}'];
          final sorted = reasons.toList()..sort();
          final unique = sorted.toSet().toList()..sort();
          IppProtocolError? error;
          List<String>? decoded;
          try {
            decoded = decodeGetPrinterAttributesResponse(
                    validResponse(id: 8, reasons: reasons), 8)
                .printerStateReasons;
          } on IppProtocolError catch (e) {
            error = e;
          }
          if (unique.length != reasons.length) {
            return error == const DuplicateAttribute('printer-state-reasons');
          }
          if (error != null || decoded == null) return false;
          if (decoded.length != unique.length) return false;
          for (var i = 0; i < unique.length; i++) {
            if (decoded[i] != unique[i]) return false;
          }
          return true;
        },
        PbtOptions(numTests: 500, seed: BigInt.from(21507)),
      );
      return const Pass();
    });
  exitCode = await runMain(suite, args);
}
