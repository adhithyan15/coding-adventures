/// Seeded properties for `coding_adventures_knxnet_ip`, on the in-lane
/// `pbt` engine: encode shape and gate modeling, decode totality over
/// random bytes, truncation and mutation totality with determinism,
/// medium round-trips, and a friendly-name model check.
library;

import 'dart:io';

import 'package:coding_adventures_knxnet_ip/knxnet_ip.dart';
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart'
    hide Fail, Pass, Verdict;
import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';

/// The 74-byte valid Search Response (mirrors the unit-test helper).
List<int> response() {
  final bytes = [
    6,
    0x10,
    0x02,
    0x02,
    0,
    74,
    8,
    1,
    192,
    0,
    2,
    10,
    0x0e,
    0x57,
    54,
    1,
    0x02,
    1,
    0x11,
    0x0a,
    0x12,
    0x33,
    1,
    2,
    3,
    4,
    5,
    6,
    224,
    0,
    23,
    12,
    0xaa,
    0xbb,
    0xcc,
    0xdd,
    0xee,
    0xff,
  ];
  final name = List.filled(30, 0);
  const label = 'KNX Interface';
  for (var i = 0; i < label.length; i++) {
    name[i] = label.codeUnitAt(i);
  }
  return [...bytes, ...name, 6, 2, 2, 1, 4, 1];
}

/// The explicit-unicast model: port, unspecified, broadcast, multicast.
bool modelUnicast(int a, int b, int c, int d, int port) =>
    port != 0 &&
    !(a == 0 && b == 0 && c == 0 && d == 0) &&
    !(a == 255 && b == 255 && c == 255 && d == 255) &&
    !(a >= 224 && a <= 239);

/// Canonical verdict string: `ok:...` or `err:<debugName>:<message>`.
String verdict(List<int> bytes) {
  try {
    final decoded = decodeSearchResponse(bytes);
    return 'ok:${decoded.controlEndpoint}/${decoded.medium.asString}/'
        '${decoded.programmingMode}/${decoded.individualAddressString()}/'
        '${decoded.friendlyName}/${decoded.supportedServiceFamilies}';
  } on KnxnetIpError catch (e) {
    return 'err:${e.debugName}:$e';
  }
}

Future<void> main(List<String> args) async {
  final suite = Suite()
    ..add('props/encode-shape-invariants', (_) {
      final gen = Gen.tuple3(
        Gen.integer(BigInt.zero, BigInt.from(0xffffffff)),
        Gen.integer(BigInt.one, BigInt.from(0xffff)),
        Gen.integer(BigInt.zero, BigInt.from(255)),
      );
      assertProperty(
        gen,
        (t) {
          final ip = t.$1.toInt();
          final a = (ip >> 24) & 0xff;
          final b = (ip >> 16) & 0xff;
          final c = (ip >> 8) & 0xff;
          final d = ip & 0xff;
          final port = t.$2.toInt();
          if (!modelUnicast(a, b, c, d, port)) return true;
          final bytes = encodeSearchRequest(
            KnxSocketAddress(KnxIpv4Address(a, b, c, d), port),
          );
          return bytes.length == 14 &&
              bytes[0] == 6 &&
              bytes[1] == 0x10 &&
              bytes[2] == 0x02 &&
              bytes[3] == 0x01 &&
              bytes[4] == 0 &&
              bytes[5] == 14 &&
              bytes[6] == 8 &&
              bytes[7] == 1 &&
              bytes[8] == a &&
              bytes[9] == b &&
              bytes[10] == c &&
              bytes[11] == d &&
              bytes[12] == ((port >> 8) & 0xff) &&
              bytes[13] == (port & 0xff);
        },
        PbtOptions(numTests: 300, seed: BigInt.from(21101)),
      );
      return const Pass();
    })
    ..add('props/encode-gate-matches-model', (_) {
      final gen = Gen.tuple2(
        Gen.integer(BigInt.zero, BigInt.from(0xffffffff)),
        Gen.integer(BigInt.zero, BigInt.from(0xffff)),
      );
      assertProperty(
        gen,
        (t) {
          final ip = t.$1.toInt();
          final a = (ip >> 24) & 0xff;
          final b = (ip >> 16) & 0xff;
          final c = (ip >> 8) & 0xff;
          final d = ip & 0xff;
          final port = t.$2.toInt();
          final endpoint = KnxSocketAddress(KnxIpv4Address(a, b, c, d), port);
          var threw = false;
          try {
            encodeSearchRequest(endpoint);
          } on InvalidResponseEndpoint {
            threw = true;
          }
          return threw == !modelUnicast(a, b, c, d, port);
        },
        PbtOptions(numTests: 500, seed: BigInt.from(21102)),
      );
      return const Pass();
    })
    ..add('props/decode-totality-over-random-bytes', (_) {
      assertProperty(
        Gen.bytes(0, 1100),
        (input) {
          try {
            decodeSearchResponse(input);
            return true;
          } on KnxnetIpError {
            return true;
          }
        },
        PbtOptions(numTests: 500, seed: BigInt.from(21103)),
      );
      return const Pass();
    })
    ..add('props/truncation-totality-and-short-gate', (_) {
      assertProperty(
        Gen.integer(BigInt.zero, BigInt.from(74)),
        (v) {
          final n = v.toInt();
          final bytes = response().sublist(0, n);
          try {
            decodeSearchResponse(bytes);
            // Truncations below the minimum gate can never parse.
            return n >= 16;
          } on DatagramTooShort catch (e) {
            return n < 16 && e.actual == n;
          } on KnxnetIpError {
            return n >= 16;
          }
        },
        PbtOptions(numTests: 300, seed: BigInt.from(21104)),
      );
      return const Pass();
    })
    ..add('props/mutation-totality-and-determinism', (_) {
      final gen = Gen.tuple3(
        Gen.integer(BigInt.zero, BigInt.from(73)),
        Gen.u8(),
        Gen.integer(BigInt.zero, BigInt.from(2)),
      );
      assertProperty(
        gen,
        (t) {
          final bytes = response();
          final index = t.$1.toInt();
          // Total-length bytes stay consistent unless the seed says so.
          if ((index == 4 || index == 5) && t.$3.toInt() != 0) return true;
          bytes[index] = t.$2.toInt();
          if (t.$3.toInt() == 1) {
            bytes[4] = (bytes.length >> 8) & 0xff;
            bytes[5] = bytes.length & 0xff;
          }
          final first = verdict(bytes);
          final second = verdict(bytes);
          if (first != second) return false;
          return first.startsWith('ok:') || first.startsWith('err:');
        },
        PbtOptions(numTests: 500, seed: BigInt.from(21105)),
      );
      return const Pass();
    })
    ..add('props/medium-roundtrip-and-rejection', (_) {
      assertProperty(
        Gen.integer(BigInt.zero, BigInt.from(255)),
        (v) {
          final code = v.toInt();
          try {
            final medium = KnxMedium.fromCode(code);
            return medium.asCode == code &&
                KnxMedium.fromCode(medium.asCode) == medium;
          } on UnsupportedMedium catch (e) {
            return e.actual == code &&
                code != 0x02 &&
                code != 0x04 &&
                code != 0x10 &&
                code != 0x20;
          }
        },
        PbtOptions(numTests: 300, seed: BigInt.from(21106)),
      );
      return const Pass();
    })
    ..add('props/friendly-name-model', (_) {
      assertProperty(
        Gen.list(30, 30, Gen.u8()),
        (name) {
          final bytes = response();
          bytes.setRange(38, 68, name);
          final end = name.indexOf(0);
          final stop = end == -1 ? 30 : end;
          var modelOk = true;
          for (var i = stop; i < 30; i++) {
            if (name[i] != 0) modelOk = false;
          }
          for (var i = 0; i < stop; i++) {
            if (name[i] < 0x20 || name[i] == 0x7f) modelOk = false;
          }
          try {
            final decoded = decodeSearchResponse(bytes);
            if (!modelOk) return false;
            return decoded.friendlyName.length == stop &&
                decoded.friendlyName.codeUnits.every(
                  (unit) => name.contains(unit),
                );
          } on FriendlyName {
            return !modelOk;
          } on KnxnetIpError {
            return false;
          }
        },
        PbtOptions(numTests: 300, seed: BigInt.from(21107)),
      );
      return const Pass();
    });
  exitCode = await runMain(suite, args);
}
