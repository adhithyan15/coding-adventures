/// Seeded properties for `coding_adventures_ldpformat`, on the
/// in-lane `pbt` engine: file round-trips, determinism, the exact
/// empty-file bytes, string-dedup and header count models, and
/// language handling — all fixed-seed.
library;

import 'dart:convert';
import 'dart:io';

import 'package:coding_adventures_ldpformat/ldpformat.dart';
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

int u32At(List<int> bytes, int off) =>
    bytes[off] |
    (bytes[off + 1] << 8) |
    (bytes[off + 2] << 16) |
    (bytes[off + 3] << 24);

/// Names: printable ASCII of varying length plus fixed samples
/// (unicode, empty, shared pool entries for dedup pressure).
Gen<String> genName() => Gen.oneOf([
      Gen.list(0, 20, Gen.u8()).map((bytes) =>
          String.fromCharCodes(bytes.map((b) => 32 + (b % 95)).toList())),
      Gen.constant(''),
      Gen.constant('int'),
      Gen.constant('const'),
      Gen.constant('モジュール'),
      Gen.constant('naïve_decode'),
    ]);

/// Counters: small values plus u32/u64 edges (within int range).
Gen<int> genCounter() => Gen.oneOf([
      Gen.integer(BigInt.zero, BigInt.from(1000000)).map((b) => b.toInt()),
      Gen.constant(0),
      Gen.constant(0xFFFFFFFF),
      Gen.constant(0x100000000),
      Gen.constant(0x7FFFFFFFFFFFFFFF),
    ]);

Gen<TypeStatus> genTs() => Gen.oneOf([
      Gen.constant(TypeStatus.fullyTyped),
      Gen.constant(TypeStatus.partiallyTyped),
      Gen.constant(TypeStatus.untyped),
    ]);

Gen<PromotionState> genPs() => Gen.oneOf([
      Gen.constant(PromotionState.interp),
      Gen.constant(PromotionState.jiTted),
      Gen.constant(PromotionState.deopted),
    ]);

Gen<ObservedKind> genKind() => Gen.oneOf([
      Gen.constant(ObservedKind.uninit),
      Gen.constant(ObservedKind.mono),
      Gen.constant(ObservedKind.poly),
      Gen.constant(ObservedKind.mega),
    ]);

Future<void> main(List<String> args) async {
  final suite = Suite()
    ..add('props/round-trip', (_) {
      final genInstr = Gen.tuple3(
        Gen.tuple2(genName(), genName()),
        Gen.tuple2(genCounter(), genCounter()),
        Gen.tuple2(
            genKind(), Gen.list(0, 3, Gen.tuple2(genName(), genCounter()))),
      );
      final genFunc = Gen.tuple3(
        Gen.tuple2(genName(), Gen.list(0, 3, genName())),
        Gen.tuple2(genCounter(), genCounter()),
        Gen.tuple2(genTs(), genPs()),
      );
      assertProperty(
        Gen.list(
            0,
            3,
            Gen.tuple2(
              genName(),
              Gen.list(0, 3, Gen.tuple2(genFunc, Gen.list(0, 3, genInstr))),
            )),
        (modules) {
          // NOTE: version is always (1, 0) here — the write side
          // ignores it (pinned by edge tests), so other versions
          // would not round-trip by design.
          final file = LdpFile(
              header: Header(version: (1, 0), language: 'twig', flags: 0),
              modules: [
                for (final m in modules)
                  ModuleRecord(name: m.$1, functions: [
                    for (final f in m.$2)
                      FunctionRecord(
                        name: f.$1.$1.$1,
                        params: f.$1.$1.$2,
                        callCount: f.$1.$2.$1,
                        totalSelfTimeNs: f.$1.$2.$2,
                        typeStatus: f.$1.$3.$1,
                        promotionState: f.$1.$3.$2,
                        instructions: [
                          for (final i in f.$2)
                            InstructionRecord(
                              instrIndex: 0,
                              opcode: i.$1.$1,
                              observationCount: 1,
                              observedKind: i.$3.$1,
                              observationCountAtPromotion: 0,
                              timeToFirstObservationNs: i.$2.$1,
                              timeToPromotionNs: i.$2.$2,
                              typesSeen: [
                                for (final t in i.$3.$2)
                                  (t.$1, t.$2 > 0xFFFFFFFF ? 1 : t.$2),
                              ],
                            ),
                        ],
                      ),
                  ]),
              ]);
          return readLdp(writeLdp(file)) == file;
        },
        PbtOptions(numTests: 200, seed: BigInt.from(22101)),
      );
      return const Pass();
    })
    ..add('props/determinism', (_) {
      assertProperty(
        Gen.tuple2(genName(), genCounter()),
        (t) {
          final file = LdpFile(
            header: Header(version: (1, 0), language: 'twig', flags: 7),
            modules: [
              ModuleRecord(name: t.$1, functions: [
                FunctionRecord(
                  name: 'f',
                  params: [t.$1],
                  callCount: t.$2,
                  totalSelfTimeNs: t.$2,
                  typeStatus: TypeStatus.partiallyTyped,
                  promotionState: PromotionState.deopted,
                  instructions: [],
                ),
              ]),
            ],
          );
          return listsEqual(writeLdp(file), writeLdp(file));
        },
        PbtOptions(numTests: 200, seed: BigInt.from(22102)),
      );
      return const Pass();
    })
    ..add('props/empty-file-exact', (_) {
      assertProperty(
        Gen.constant(0),
        (_) {
          final bytes = writeLdp(LdpFile(
            header: Header(version: (1, 0), language: 'twig', flags: 0),
            modules: [],
          ));
          final expected = [
            0x4C, 0x44, 0x50, 0x00, // magic
            1, 0, 0, 0, // version (1, 0)
            ...utf8.encode('twig'),
            ...List.filled(12, 0), // language pad
            0, 0, 0, 0, // flags
            0, 0, 0, 0, // record_count
            0, 0, 0, 0, // reserved
            0, 0, 0, 0, // str_count
          ];
          return listsEqual(bytes, expected);
        },
        PbtOptions(numTests: 5, seed: BigInt.from(22103)),
      );
      return const Pass();
    })
    ..add('props/count-model', (_) {
      assertProperty(
        Gen.list(
            0,
            4,
            Gen.list(
                0, 3, Gen.list(0, 2, Gen.constant(0)).map((l) => l.length))),
        (shape) {
          var seed = 0;
          final file = LdpFile(
              header: Header(version: (1, 0), language: 'twig', flags: 0),
              modules: [
                for (final funcs in shape)
                  ModuleRecord(name: 'm${seed++}', functions: [
                    for (final inCount in funcs)
                      FunctionRecord(
                        name: 'f$seed',
                        params: [],
                        callCount: 0,
                        totalSelfTimeNs: 0,
                        typeStatus: TypeStatus.untyped,
                        promotionState: PromotionState.interp,
                        instructions: [
                          for (var k = 0; k < inCount; k++)
                            InstructionRecord(
                              instrIndex: k,
                              opcode: 'const',
                              observationCount: 0,
                              observedKind: ObservedKind.uninit,
                              observationCountAtPromotion: 0,
                              timeToFirstObservationNs: 0,
                              timeToPromotionNs: 0,
                              typesSeen: [],
                            ),
                        ],
                      ),
                  ]),
              ]);
          final bytes = writeLdp(file);
          if (u32At(bytes, 28) != shape.length) return false;
          return readLdp(bytes) == file;
        },
        PbtOptions(numTests: 200, seed: BigInt.from(22104)),
      );
      return const Pass();
    })
    ..add('props/dedup-model', (_) {
      assertProperty(
        Gen.list(0, 5, genName()),
        (names) {
          final file = LdpFile(
            header: Header(version: (1, 0), language: 'twig', flags: 0),
            modules: [
              for (final name in names) ModuleRecord(name: name, functions: []),
            ],
          );
          final bytes = writeLdp(file);
          final unique = names.toSet().length;
          return u32At(bytes, 36) == unique;
        },
        PbtOptions(numTests: 200, seed: BigInt.from(22105)),
      );
      return const Pass();
    })
    ..add('props/language-model', (_) {
      assertProperty(
        Gen.list(0, 16, Gen.u8()).map((bytes) =>
            String.fromCharCodes(bytes.map((b) => 32 + (b % 95)).toList())),
        (language) {
          final file = LdpFile(
            header: Header(version: (1, 0), language: language, flags: 0),
            modules: [],
          );
          final bytes = writeLdp(file);
          if (!listsEqual(
              bytes.sublist(8, 8 + language.length), utf8.encode(language))) {
            return false;
          }
          if (!bytes.sublist(8 + language.length, 24).every((b) => b == 0)) {
            return false;
          }
          return readLdp(bytes).header.language == language;
        },
        PbtOptions(numTests: 200, seed: BigInt.from(22106)),
      );
      return const Pass();
    });
  exitCode = await runMain(suite, args);
}
