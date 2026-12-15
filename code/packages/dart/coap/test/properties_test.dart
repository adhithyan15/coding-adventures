/// Seeded properties for `coding_adventures_coap`, on the in-lane `pbt`
/// engine: encode header invariants, path echo, empty-ACK model,
/// truncation and random-byte fail-closed behavior, token-mismatch
/// modeling, and duplicate injection.
library;

import 'dart:io';

import 'package:coding_adventures_coap/coap.dart';
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart'
    hide Fail, Pass, Verdict;
import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';

Future<void> main(List<String> args) async {
  final suite = Suite()
    ..add('props/encode-header-invariants', (_) {
      final gen = Gen.tuple3(
        Gen.integer(BigInt.zero, BigInt.from(0xffff)),
        Gen.integer(BigInt.one, BigInt.from(8)),
        Gen.integer(BigInt.zero, BigInt.from(2)),
      );
      assertProperty(
        gen,
        (t) {
          final mid = t.$1.toInt();
          final token =
              List<int>.generate(t.$2.toInt(), (i) => (i * 37 + 11) & 0xff);
          var request = GetRequest.create('/sensors/t${t.$3}');
          if (t.$3.toInt() == 1) request = request.withAccept(50);
          final bytes = encodeConfirmableGet(
            RequestContext.create(mid, token),
            request,
          );
          return bytes[0] == (0x40 | token.length) &&
              bytes[1] == 1 &&
              bytes[2] == ((mid >> 8) & 0xff) &&
              bytes[3] == (mid & 0xff) &&
              bytes.sublist(4, 4 + token.length).join(',') == token.join(',');
        },
        PbtOptions(numTests: 300, seed: BigInt.from(21001)),
      );
      return const Pass();
    })
    ..add('props/path-echo-and-empty-ack-model', (_) {
      assertProperty(
        Gen.integer(BigInt.zero, BigInt.from(999)),
        (v) {
          final n = v.toInt();
          return GetRequest.create('/seg$n/x').path == '/seg$n/x';
        },
        PbtOptions(numTests: 200, seed: BigInt.from(21002)),
      );
      assertProperty(
        Gen.integer(BigInt.zero, BigInt.from(0xffff)),
        (v) {
          final mid = v.toInt();
          final ack = encodeEmptyAck(mid);
          return ack.length == 4 &&
              ack[0] == 0x60 &&
              ack[1] == 0 &&
              ack[2] == (mid >> 8) & 0xff &&
              ack[3] == mid & 0xff;
        },
        PbtOptions(numTests: 200, seed: BigInt.from(21003)),
      );
      return const Pass();
    })
    ..add('props/truncation-fails-closed', (_) {
      final valid = [
        0x62,
        0x45,
        0x7d,
        0x38,
        0x53,
        0x19,
        0xc1,
        50,
        0xff,
        123,
        125
      ];
      final context = RequestContext.create(0x7d38, [0x53, 0x19]);
      assertProperty(
        Gen.integer(BigInt.zero, BigInt.from(valid.length)),
        (cut) {
          try {
            // Unlike framed protocols, a truncated CoAP response can
            // itself be valid (options complete, payload cut away), so
            // this pins totality: parse or CoapError, never anything else.
            decodeResponse(valid.sublist(0, cut.toInt()), context);
            return true;
          } on CoapError {
            return true;
          } catch (_) {
            return false;
          }
        },
        PbtOptions(numTests: 100, seed: BigInt.from(21004)),
      );
      return const Pass();
    })
    ..add('props/random-bytes-only-raise-coap-errors', (_) {
      final gen = Gen.tuple2(
        Gen.bytes(0, 200),
        Gen.integer(BigInt.zero, BigInt.from(0xffff)),
      );
      assertProperty(
        gen,
        (t) {
          try {
            decodeResponse(
              t.$1,
              RequestContext.unchecked(t.$2.toInt(), [0x53, 0x19]),
            );
            return true;
          } on CoapError {
            return true;
          } catch (_) {
            return false;
          }
        },
        PbtOptions(numTests: 2000, seed: BigInt.from(21005)),
      );
      return const Pass();
    })
    ..add('props/random-paths-only-raise-coap-errors', (_) {
      assertProperty(
        Gen.bytes(0, 60),
        (bytes) {
          try {
            // Latin-1 text exercises controls, DEL, and C1 bytes.
            GetRequest.create(String.fromCharCodes(bytes));
            return true;
          } on CoapError {
            return true;
          } catch (_) {
            return false;
          }
        },
        PbtOptions(numTests: 2000, seed: BigInt.from(21006)),
      );
      return const Pass();
    })
    ..add('props/wrong-token-always-mismatches', (_) {
      final gen = Gen.tuple2(
        Gen.integer(BigInt.zero, BigInt.from(255)),
        Gen.integer(BigInt.zero, BigInt.from(255)),
      );
      assertProperty(
        gen,
        (t) {
          final wire = [t.$1.toInt(), t.$2.toInt()];
          try {
            decodeResponse(
              [0x42, 0x45, 0, 1, ...wire],
              RequestContext.create(0x7d38, [0x53, 0x19]),
            );
            return wire[0] == 0x53 && wire[1] == 0x19;
          } on TokenMismatch {
            return wire[0] != 0x53 || wire[1] != 0x19;
          } on CoapError {
            return false; // shape is valid; only correlation may fail
          }
        },
        PbtOptions(numTests: 500, seed: BigInt.from(21007)),
      );
      return const Pass();
    })
    ..add('props/duplicating-content-format-always-dups', (_) {
      assertProperty(
        Gen.integer(BigInt.zero, BigInt.from(255)),
        (v) {
          final first = v.toInt();
          try {
            decodeResponse(
              [0x62, 0x45, 0x7d, 0x38, 0x53, 0x19, 0xc1, first, 0x01, 2],
              RequestContext.create(0x7d38, [0x53, 0x19]),
            );
            return false;
          } on DuplicateContentFormat {
            return true;
          } on CoapError {
            return false;
          }
        },
        PbtOptions(numTests: 100, seed: BigInt.from(21008)),
      );
      return const Pass();
    });
  exitCode = await runMain(suite, args);
}
