/// Seeded properties for `coding_adventures_jvmclassfile`, on the
/// in-lane `pbt` engine: build/parse round-trips, determinism,
/// truncation and random-byte totality, mutation determinism, and
/// u16-boundary round-trips — all fixed-seed.
library;

import 'dart:io';

import 'package:coding_adventures_jvmclassfile/jvmclassfile.dart';
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart'
    hide Fail, Pass, Verdict;
import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';

/// Non-empty names: printable ASCII plus fixed samples (unicode,
/// shared pool entries for dedup pressure). Never empty — the
/// build guards reject empty names by design.
Gen<String> genName() => Gen.oneOf([
      Gen.list(1, 20, Gen.u8()).map((bytes) =>
          String.fromCharCodes(bytes.map((b) => 32 + (b % 95)).toList())),
      Gen.constant('C'),
      Gen.constant('Code'),
      Gen.constant('main'),
      Gen.constant('()V'),
      Gen.constant('héllo→world✓'),
    ]);

Gen<List<int>> genCode() => Gen.list(0, 40, Gen.u8());

Gen<int> genU16() => Gen.oneOf([
      Gen.integer(BigInt.zero, BigInt.from(0xFFFF)).map((b) => b.toInt()),
      Gen.constant(0),
      Gen.constant(1),
      Gen.constant(255),
      Gen.constant(256),
      Gen.constant(65534),
      Gen.constant(65535),
    ]);

Gen<int> genI32() => Gen.oneOf([
      Gen.integer(BigInt.from(-0x80000000), BigInt.from(0x7FFFFFFF))
          .map((b) => b.toInt()),
      Gen.constant(0),
      Gen.constant(-1),
      Gen.constant(2147483647),
      Gen.constant(-2147483648),
    ]);

Gen<MinimalClassConstant> genConst() => Gen.oneOf([
      genI32().map((v) => IntegerConstant(v)),
      genName().map((v) => StringConstant(v)),
    ]);

BuildMinimalClassFileParams paramsFor(String cls, String method, String desc) =>
    BuildMinimalClassFileParams(
        className: cls, methodName: method, descriptor: desc);

Future<void> main(List<String> args) async {
  final suite = Suite()
    ..add('props/build-parse-round-trip', (_) {
      assertProperty(
        Gen.tuple3(
            Gen.tuple3(genName(), genName(), genName()),
            Gen.tuple2(genCode(), Gen.list(0, 4, genConst())),
            Gen.tuple3(genU16(), genU16(), genU16())),
        (t) {
          final params = BuildMinimalClassFileParams(
              className: t.$1.$1,
              methodName: t.$1.$2,
              descriptor: t.$1.$3,
              code: t.$2.$1,
              maxStack: t.$3.$1,
              maxLocals: t.$3.$2,
              constants: t.$2.$2,
              majorVersion: t.$3.$3,
              minorVersion: t.$3.$1,
              classAccessFlags: t.$3.$2,
              methodAccessFlags: t.$3.$3);
          final parsed = parseClassFile(buildMinimalClassFile(params));
          if (parsed.thisClassName != params.className) return false;
          if (parsed.superClassName != 'java/lang/Object') {
            return false;
          }
          if (parsed.version.major != params.majorVersion ||
              parsed.version.minor != params.minorVersion) {
            return false;
          }
          if (parsed.accessFlags != params.classAccessFlags) {
            return false;
          }
          final method =
              parsed.findMethod(params.methodName, params.descriptor);
          if (method == null) return false;
          final code = method.codeAttribute();
          if (code == null) return false;
          if (code.code.length != params.code.length) return false;
          for (var i = 0; i < code.code.length; i++) {
            if (code.code[i] != params.code[i]) return false;
          }
          if (code.maxStack != params.maxStack ||
              code.maxLocals != params.maxLocals) {
            return false;
          }
          // Dedup collapses repeats, so containment (not count).
          final resolved = <ResolvedConstant>[];
          for (var i = 0; i < parsed.constantPool.length; i++) {
            final e = parsed.constantPool[i];
            if (e is CpInteger || e is CpString) {
              resolved.add(parsed.resolveConstant(i));
            }
          }
          for (final c in params.constants) {
            if (c is IntegerConstant &&
                !resolved.contains(ResolvedInteger(c.value))) {
              return false;
            }
            if (c is StringConstant &&
                !resolved.contains(ResolvedString(c.value))) {
              return false;
            }
          }
          return true;
        },
        PbtOptions(numTests: 200, seed: BigInt.from(22201)),
      );
      return const Pass();
    })
    ..add('props/build-deterministic', (_) {
      assertProperty(
        Gen.tuple2(Gen.tuple3(genName(), genName(), genName()),
            Gen.list(0, 4, genConst())),
        (t) {
          final params = BuildMinimalClassFileParams(
              className: t.$1.$1,
              methodName: t.$1.$2,
              descriptor: t.$1.$3,
              code: const [0xB1, 0xB1],
              constants: t.$2);
          final a = buildMinimalClassFile(params);
          final b = buildMinimalClassFile(params);
          if (a.length != b.length) return false;
          for (var i = 0; i < a.length; i++) {
            if (a[i] != b[i]) return false;
          }
          return true;
        },
        PbtOptions(numTests: 200, seed: BigInt.from(22202)),
      );
      return const Pass();
    })
    ..add('props/truncation-totality', (_) {
      assertProperty(
        Gen.tuple2(genCode(), Gen.list(0, 3, genConst())),
        (t) {
          final bytes = buildMinimalClassFile(BuildMinimalClassFileParams(
              className: 'C',
              methodName: 'm',
              descriptor: '()V',
              code: t.$1,
              constants: t.$2));
          for (var cut = 0; cut < bytes.length; cut++) {
            try {
              parseClassFile(bytes.sublist(0, cut));
              // A strict prefix may still parse (e.g. empty
              // trailing sections) — success is allowed.
            } on ClassFileFormatError {
              // Expected.
            }
          }
          // The full bytes always parse.
          parseClassFile(bytes);
          return true;
        },
        PbtOptions(numTests: 100, seed: BigInt.from(22203)),
      );
      return const Pass();
    })
    ..add('props/random-bytes-totality', (_) {
      assertProperty(
        Gen.list(0, 120, Gen.u8()),
        (bytes) {
          try {
            parseClassFile(bytes);
          } on ClassFileFormatError {
            // Expected.
          }
          // Any other throw fails the property.
          return true;
        },
        PbtOptions(numTests: 500, seed: BigInt.from(22204)),
      );
      return const Pass();
    })
    ..add('props/mutation-determinism', (_) {
      String outcome(List<int> input) {
        try {
          final f = parseClassFile(input);
          return 'OK:${f.version.major}.${f.version.minor}:'
              '${f.thisClassName}:${f.methods.length}';
        } on ClassFileFormatError catch (e) {
          return 'ERR:$e';
        }
      }

      assertProperty(
        Gen.tuple3(genCode(), Gen.u8(), Gen.u8()),
        (t) {
          final valid = buildMinimalClassFile(BuildMinimalClassFileParams(
              className: 'C', methodName: 'm', descriptor: '()V', code: t.$1));
          final mode = t.$2 % 3;
          List<int> mutated;
          if (mode == 0 && valid.isNotEmpty) {
            mutated = [...valid];
            final at = t.$3 % mutated.length;
            mutated[at] = (mutated[at] + 1) & 0xFF;
          } else if (mode == 1 && valid.isNotEmpty) {
            mutated = valid.sublist(0, t.$3 % valid.length);
          } else {
            mutated = [...valid, t.$3];
          }
          return outcome(mutated) == outcome(mutated);
        },
        PbtOptions(numTests: 300, seed: BigInt.from(22205)),
      );
      return const Pass();
    })
    ..add('props/u16-boundaries', (_) {
      assertProperty(
        Gen.tuple3(genU16(), genU16(), genU16()),
        (t) {
          final parsed = parseClassFile(buildMinimalClassFile(
              BuildMinimalClassFileParams(
                  className: 'C',
                  methodName: 'm',
                  descriptor: '()V',
                  maxStack: t.$1,
                  maxLocals: t.$2,
                  majorVersion: t.$3,
                  minorVersion: t.$1,
                  classAccessFlags: t.$2,
                  methodAccessFlags: t.$3)));
          return parsed.version.major == t.$3 &&
              parsed.version.minor == t.$1 &&
              parsed.accessFlags == t.$2 &&
              parsed.methods[0].accessFlags == t.$3 &&
              parsed.methods[0].codeAttribute()!.maxStack == t.$1 &&
              parsed.methods[0].codeAttribute()!.maxLocals == t.$2;
        },
        PbtOptions(numTests: 200, seed: BigInt.from(22206)),
      );
      return const Pass();
    });
  exitCode = await runMain(suite, args);
}
