/// Seeded properties for `coding_adventures_des`, on the in-lane
/// `pbt` engine: block and ECB round-trips, key-schedule shape,
/// padding-length model, ECB length model, 3DES backward
/// compatibility, and decrypt totality over random ciphertext.
library;

import 'dart:io';

import 'package:coding_adventures_des/des.dart';
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart'
    hide Fail, Pass, Verdict;
import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';

bool listsEqual(List<int> a, List<int> b) {
  if (a.length != b.length) return false;
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) return false;
  }
  return true;
}

Future<void> main(List<String> args) async {
  final suite = Suite()
    ..add('props/block-round-trip', (_) {
      final gen = Gen.tuple2(
        Gen.list(8, 8, Gen.u8()),
        Gen.list(8, 8, Gen.u8()),
      );
      assertProperty(
        gen,
        (t) {
          final block = t.$1;
          final key = t.$2;
          return listsEqual(decryptBlock(encryptBlock(block, key), key), block);
        },
        PbtOptions(numTests: 300, seed: BigInt.from(21801)),
      );
      return const Pass();
    })
    ..add('props/ecb-round-trip', (_) {
      final gen = Gen.tuple2(
        Gen.list(8, 8, Gen.u8()),
        Gen.list(0, 64, Gen.u8()),
      );
      assertProperty(
        gen,
        (t) {
          final key = t.$1;
          final plain = t.$2;
          return listsEqual(ecbDecrypt(ecbEncrypt(plain, key), key), plain);
        },
        PbtOptions(numTests: 200, seed: BigInt.from(21802)),
      );
      return const Pass();
    })
    ..add('props/key-schedule-shape', (_) {
      assertProperty(
        Gen.list(8, 8, Gen.u8()),
        (key) {
          final subkeys = expandKey(key);
          if (subkeys.length != 16) return false;
          for (final sk in subkeys) {
            if (sk.length != 6) return false;
            for (final b in sk) {
              if (b < 0 || b > 255) return false;
            }
          }
          return true;
        },
        PbtOptions(numTests: 300, seed: BigInt.from(21803)),
      );
      return const Pass();
    })
    ..add('props/ecb-length-model', (_) {
      final gen = Gen.tuple2(
        Gen.list(8, 8, Gen.u8()),
        Gen.list(0, 64, Gen.u8()),
      );
      assertProperty(
        gen,
        (t) {
          final ct = ecbEncrypt(t.$2, t.$1);
          final padLen = 8 - (t.$2.length % 8);
          return ct.length == t.$2.length + padLen;
        },
        PbtOptions(numTests: 300, seed: BigInt.from(21804)),
      );
      return const Pass();
    })
    ..add('props/tdea-backward-compat', (_) {
      final gen = Gen.tuple2(
        Gen.list(8, 8, Gen.u8()),
        Gen.list(8, 8, Gen.u8()),
      );
      assertProperty(
        gen,
        (t) {
          final block = t.$1;
          final key = t.$2;
          return listsEqual(tdeaEncryptBlock(block, key, key, key),
                  encryptBlock(block, key)) &&
              listsEqual(tdeaDecryptBlock(block, key, key, key),
                  decryptBlock(block, key));
        },
        PbtOptions(numTests: 200, seed: BigInt.from(21805)),
      );
      return const Pass();
    })
    ..add('props/tdea-round-trip', (_) {
      final gen = Gen.tuple2(
        Gen.list(8, 8, Gen.u8()),
        Gen.tuple3(
          Gen.list(8, 8, Gen.u8()),
          Gen.list(8, 8, Gen.u8()),
          Gen.list(8, 8, Gen.u8()),
        ),
      );
      assertProperty(
        gen,
        (t) {
          final block = t.$1;
          final ct = tdeaEncryptBlock(block, t.$2.$1, t.$2.$2, t.$2.$3);
          return listsEqual(
              tdeaDecryptBlock(ct, t.$2.$1, t.$2.$2, t.$2.$3), block);
        },
        PbtOptions(numTests: 150, seed: BigInt.from(21806)),
      );
      return const Pass();
    })
    ..add('props/decrypt-totality', (_) {
      final gen = Gen.tuple2(
        Gen.list(8, 8, Gen.u8()),
        Gen.list(0, 64, Gen.u8()),
      );
      assertProperty(
        gen,
        (t) {
          final key = t.$1;
          final bytes = t.$2;
          String first;
          try {
            first = 'ok:${ecbDecrypt(bytes, key).length}';
          } on DesError catch (e) {
            first = 'err:$e';
          }
          String second;
          try {
            second = 'ok:${ecbDecrypt(bytes, key).length}';
          } on DesError catch (e) {
            second = 'err:$e';
          }
          return first == second &&
              (first.startsWith('ok:') || first.startsWith('err:'));
        },
        PbtOptions(numTests: 500, seed: BigInt.from(21807)),
      );
      return const Pass();
    });
  exitCode = await runMain(suite, args);
}
