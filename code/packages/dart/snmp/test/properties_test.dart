/// Seeded properties for `coding_adventures_snmp`, on the in-lane
/// `pbt` engine: OID text/arc models, encode shape invariants, decode
/// totality over random bytes, mutation totality with determinism, and
/// the subidentifier round-trip.
library;

import 'dart:io';

import 'package:coding_adventures_snmp/snmp.dart';
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart'
    hide Fail, Pass, Verdict;
import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';

/// The arc-validation model.
bool modelValidArcs(List<int> arcs) {
  if (arcs.length < 2 || arcs.length > 128) return false;
  if (arcs[0] > 2 || (arcs[0] < 2 && arcs[1] > 39)) return false;
  if (arcs[0] == 2 && arcs[1] > 4294967295 - 80) return false;
  return true;
}

/// Canonical verdict string for response decode.
String verdict(List<int> bytes) {
  final request = GetRequest.create(4, [
    ObjectIdentifier.parse('1.3.6.1.2.1.1.3.0'),
  ]);
  try {
    final decoded = decodeGetResponse(bytes, 'secret'.codeUnits, request);
    return 'ok:${decoded.requestId}:${decoded.variableBindings}';
  } on SnmpError catch (e) {
    return 'err:${e.debugName}:$e';
  }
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

List<int> oidBer(String text) {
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

Future<void> main(List<String> args) async {
  final suite = Suite()
    ..add('props/oid-arcs-match-model', (_) {
      final gen = Gen.tuple2(
        Gen.integer(BigInt.zero, BigInt.from(4)),
        Gen.list(1, 3, Gen.integer(BigInt.zero, BigInt.from(50))),
      );
      assertProperty(
        gen,
        (t) {
          final arcs = [t.$1.toInt(), ...t.$2.map((v) => v.toInt())];
          var threw = false;
          try {
            ObjectIdentifier(arcs);
          } on InvalidOid {
            threw = true;
          }
          return threw == !modelValidArcs(arcs);
        },
        PbtOptions(numTests: 500, seed: BigInt.from(21301)),
      );
      return const Pass();
    })
    ..add('props/oid-text-roundtrip', (_) {
      assertProperty(
        Gen.tuple2(
          Gen.integer(BigInt.zero, BigInt.from(2)),
          Gen.list(1, 5, Gen.integer(BigInt.zero, BigInt.from(999))),
        ),
        (t) {
          final first = t.$1.toInt();
          final rest = t.$2.map((v) => v.toInt()).toList();
          // Keep the second arc in range for first arcs 0/1.
          if (first < 2 && rest[0] > 39) return true;
          final text = '$first.${rest.join('.')}';
          try {
            return ObjectIdentifier.parse(text).toString() == text;
          } on InvalidOid {
            return false;
          }
        },
        PbtOptions(numTests: 300, seed: BigInt.from(21302)),
      );
      return const Pass();
    })
    ..add('props/encode-shape-invariants', (_) {
      assertProperty(
        Gen.tuple2(
          Gen.integer(BigInt.one, BigInt.from(0x7fffffff)),
          Gen.integer(BigInt.zero, BigInt.from(6)),
        ),
        (t) {
          final id = t.$1.toInt();
          final count = t.$2.toInt() + 1;
          final request = GetRequest.create(
            id,
            List.filled(count, ObjectIdentifier.parse('1.3')),
          );
          final bytes = encodeGetRequest([0x41], request);
          if (bytes[0] != 0x30 || !bytes.contains(0xa0)) return false;
          if (bytes[bytes.length - 2] != 0x05 || bytes[bytes.length - 1] != 0) {
            return false;
          }
          // One NULL terminator per binding.
          var nulls = 0;
          for (var i = 0; i + 1 < bytes.length; i++) {
            if (bytes[i] == 0x05 && bytes[i + 1] == 0) nulls += 1;
          }
          return nulls == count;
        },
        PbtOptions(numTests: 300, seed: BigInt.from(21303)),
      );
      return const Pass();
    })
    ..add('props/decode-totality-over-random-bytes', (_) {
      final request = GetRequest.create(4, [
        ObjectIdentifier.parse('1.3.6.1.2.1.1.3.0'),
        ObjectIdentifier.parse('1.3.6.1.2.1.1.5.0'),
      ]);
      assertProperty(
        Gen.bytes(0, 1600),
        (input) {
          try {
            decodeGetResponse(input, 'secret'.codeUnits, request);
          } on SnmpError {
            // Expected: fail-closed.
          }
          return true;
        },
        PbtOptions(numTests: 500, seed: BigInt.from(21304)),
      );
      return const Pass();
    })
    ..add('props/mutation-totality-and-determinism', (_) {
      final valid = tlv(0x30, [
        ...tlv(0x02, [1]),
        ...tlv(0x04, 'secret'.codeUnits),
        ...tlv(0xa2, [
          ...tlv(0x02, [4]),
          ...tlv(0x02, [0]),
          ...tlv(0x02, [0]),
          ...tlv(0x30, [
            ...tlv(0x30, [
              ...tlv(0x06, oidBer('1.3.6.1.2.1.1.3.0')),
              ...tlv(0x02, [1]),
            ]),
          ]),
        ]),
      ]);
      final gen = Gen.tuple2(
        Gen.integer(BigInt.zero, BigInt.from(valid.length - 1)),
        Gen.u8(),
      );
      assertProperty(
        gen,
        (t) {
          final bytes = List<int>.of(valid);
          bytes[t.$1.toInt()] = t.$2.toInt();
          final first = verdict(bytes);
          final second = verdict(bytes);
          if (first != second) return false;
          return first.startsWith('ok:') || first.startsWith('err:');
        },
        PbtOptions(numTests: 500, seed: BigInt.from(21305)),
      );
      return const Pass();
    })
    ..add('props/signed-integers-roundtrip', (_) {
      assertProperty(
        Gen.integer(
          BigInt.parse('-9223372036854775808'),
          BigInt.parse('9223372036854775807'),
        ),
        (v) {
          final value = v.toInt();
          final frame = tlv(0x30, [
            ...tlv(0x02, [1]),
            ...tlv(0x04, [0x73]),
            ...tlv(0xa2, [
              ...tlv(0x02, [9]),
              ...tlv(0x02, [0]),
              ...tlv(0x02, [0]),
              ...tlv(0x30, [
                ...tlv(0x30, [
                  ...tlv(0x06, oidBer('1.3')),
                  ...tlv(0x02, signedBytes(value)),
                ]),
              ]),
            ]),
          ]);
          final request = GetRequest.create(9, [ObjectIdentifier.parse('1.3')]);
          try {
            final decoded = decodeGetResponse(frame, [0x73], request);
            return decoded.variableBindings[0].value == SnmpInteger(value);
          } on SnmpError {
            return false;
          }
        },
        PbtOptions(numTests: 300, seed: BigInt.from(21306)),
      );
      return const Pass();
    })
    ..add('props/request-validation-matches-model', (_) {
      assertProperty(
        Gen.tuple2(
          Gen.integer(BigInt.from(-5), BigInt.from(5)),
          Gen.integer(BigInt.zero, BigInt.from(35)),
        ),
        (t) {
          final id = t.$1.toInt();
          final count = t.$2.toInt();
          var threw = false;
          try {
            GetRequest.create(
              id,
              List.filled(count, ObjectIdentifier.parse('1.3')),
            );
          } on SnmpError {
            threw = true;
          }
          final modelOk = id > 0 && count >= 1 && count <= 32;
          return threw == !modelOk;
        },
        PbtOptions(numTests: 300, seed: BigInt.from(21307)),
      );
      return const Pass();
    });
  exitCode = await runMain(suite, args);
}
