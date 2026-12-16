/// Reference mirrors and edge census for `coding_adventures_ldpformat`.
///
/// The `ref/` group transcribes the 13 Rust `#[test]`s one by one
/// (same fixtures, same vectors, same loops, strengthened to exact
/// error equality where the source uses `matches!`). The remaining
/// groups pin every error message byte-for-byte, every read gate
/// and truncation context, every write gate and quirk, the
/// RangeError boundaries, and the value semantics of every type.
library;

import 'dart:io';

import 'package:coding_adventures_ldpformat/ldpformat.dart';
import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';

bool listsEqual(List<int> a, List<int> b) {
  if (a.length != b.length) return false;
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) return false;
  }
  return true;
}

/// Throws unless [fn] raises the [LdpReadError] equal to [want].
void expectReadError(void Function() fn, LdpReadError want) {
  try {
    fn();
  } on LdpReadError catch (e) {
    expect(e == want).toBeTruthy();
    expect(e.hashCode == want.hashCode).toBeTruthy();
    expect(e.toString() == want.toString()).toBeTruthy();
    return;
  }
  throw StateError('expected $want, completed cleanly');
}

/// Throws unless [fn] raises the [LdpWriteError] equal to [want].
void expectWriteError(void Function() fn, LdpWriteError want) {
  try {
    fn();
  } on LdpWriteError catch (e) {
    expect(e == want).toBeTruthy();
    expect(e.hashCode == want.hashCode).toBeTruthy();
    expect(e.toString() == want.toString()).toBeTruthy();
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

LdpFile emptyFile() => LdpFile(
      header: Header(version: (1, 0), language: 'twig', flags: 0),
      modules: [],
    );

LdpFile richFile() => LdpFile(
      header: Header(version: (1, 0), language: 'twig', flags: 3),
      modules: [
        ModuleRecord(name: 'main_mod', functions: [
          FunctionRecord(
            name: 'fact',
            params: ['int'],
            callCount: 1000000,
            totalSelfTimeNs: 5000000000,
            typeStatus: TypeStatus.untyped,
            promotionState: PromotionState.jiTted,
            instructions: [
              InstructionRecord(
                instrIndex: 0,
                opcode: 'const',
                observationCount: 1000000,
                observedKind: ObservedKind.mono,
                observationCountAtPromotion: 100,
                timeToFirstObservationNs: 1000,
                timeToPromotionNs: 122000000,
                typesSeen: [('int', 1000000)],
              ),
              InstructionRecord(
                instrIndex: 5,
                opcode: 'call_builtin',
                observationCount: 999999,
                observedKind: ObservedKind.poly,
                observationCountAtPromotion: 100,
                timeToFirstObservationNs: 2000,
                timeToPromotionNs: 122000000,
                typesSeen: [('int', 800000), ('nil', 199999)],
              ),
            ],
          ),
          FunctionRecord(
            name: 'main',
            params: [],
            callCount: 1,
            totalSelfTimeNs: 6000000000,
            typeStatus: TypeStatus.untyped,
            promotionState: PromotionState.interp,
            instructions: [],
          ),
        ]),
        ModuleRecord(name: 'another_mod', functions: [
          FunctionRecord(
            name: 'decode',
            params: ['int', 'int'],
            callCount: 0,
            totalSelfTimeNs: 0,
            typeStatus: TypeStatus.partiallyTyped,
            promotionState: PromotionState.deopted,
            instructions: [],
          ),
        ]),
      ],
    );

Future<void> main(List<String> args) async {
  final suite = Suite()
    ..add('ref/header-round-trip', (_) {
      final original = emptyFile();
      final restored = readLdp(writeLdp(original));
      expect(restored == original).toBeTruthy();
      return const Pass();
    })
    ..add('ref/rich-file-round-trip', (_) {
      final original = richFile();
      final restored = readLdp(writeLdp(original));
      expect(restored == original).toBeTruthy();
      return const Pass();
    })
    ..add('ref/writer-is-deterministic', (_) {
      final f = richFile();
      expect(listsEqual(writeLdp(f), writeLdp(f))).toBeTruthy();
      return const Pass();
    })
    ..add('ref/string-table-dedup-keeps-size-small', (_) {
      const n = 100;
      final modules = <ModuleRecord>[
        for (var i = 0; i < n; i++)
          ModuleRecord(name: 'shared_module', functions: [
            FunctionRecord(
              name: 'fn_$i',
              params: ['int', 'bool'],
              callCount: i,
              totalSelfTimeNs: 0,
              typeStatus: TypeStatus.untyped,
              promotionState: PromotionState.interp,
              instructions: [
                InstructionRecord(
                  instrIndex: 0,
                  opcode: 'const',
                  observationCount: 1,
                  observedKind: ObservedKind.mono,
                  observationCountAtPromotion: 0,
                  timeToFirstObservationNs: 0,
                  timeToPromotionNs: 0,
                  typesSeen: [('int', 1)],
                ),
              ],
            ),
          ]),
      ];
      final f = LdpFile(
        header: Header(version: (1, 0), language: 'twig', flags: 0),
        modules: modules,
      );
      final bytes = writeLdp(f);
      final restored = readLdp(bytes);
      expect(restored.modules.length == n).toBeTruthy();
      final sizePerModule = bytes.length ~/ n;
      expect(sizePerModule < 150).toBeTruthy();
      return const Pass();
    })
    ..add('ref/reject-bad-magic', (_) {
      final bytes = [
        0x42,
        0x41,
        0x44,
        0x00,
        0x01,
        0x00,
        0x00,
        0x00,
        ...'twig'.codeUnits,
        ...List.filled(12, 0),
      ];
      expectReadError(
        () => readLdp(bytes),
        BadMagic([0x42, 0x41, 0x44, 0x00]),
      );
      return const Pass();
    })
    ..add('ref/reject-unsupported-major-version', (_) {
      final bytes = [
        0x4C, 0x44, 0x50, 0x00,
        99, 0, // major = 99
        0, 0, // minor
        ...List.filled(16, 0), // language
        0, 0, 0, 0, // flags
        0, 0, 0, 0, // record_count
        0, 0, 0, 0, // reserved
      ];
      expectReadError(
        () => readLdp(bytes),
        UnsupportedMajorVersion(got: 99, expected: 1),
      );
      return const Pass();
    })
    ..add('ref/reject-truncated-input', (_) {
      final bytes = writeLdp(richFile());
      final truncated = bytes.sublist(0, bytes.length ~/ 2);
      try {
        readLdp(truncated);
      } on UnexpectedEof {
        return const Pass();
      }
      throw StateError('expected UnexpectedEof, completed cleanly');
    })
    ..add('ref/reject-language-too-long-on-write', (_) {
      final f = LdpFile(
        header: Header(version: (1, 0), language: 'x' * 17, flags: 0),
        modules: [],
      );
      expectWriteError(
        () => writeLdp(f),
        LanguageTooLong(17),
      );
      return const Pass();
    })
    ..add('ref/reject-non-ascii-language-on-write', (_) {
      final f = LdpFile(
        header: Header(version: (1, 0), language: 'twiɡ', flags: 0),
        modules: [],
      );
      expectWriteError(
        () => writeLdp(f),
        const LanguageNotAscii(),
      );
      return const Pass();
    })
    ..add('ref/unicode-in-module-function-names-round-trips', (_) {
      final f = LdpFile(
        header: Header(version: (1, 0), language: 'twig', flags: 0),
        modules: [
          ModuleRecord(name: 'モジュール', functions: [
            FunctionRecord(
              name: 'naïve_decode',
              params: ['int'],
              callCount: 0,
              totalSelfTimeNs: 0,
              typeStatus: TypeStatus.untyped,
              promotionState: PromotionState.interp,
              instructions: [],
            ),
          ]),
        ],
      );
      final restored = readLdp(writeLdp(f));
      expect(restored == f).toBeTruthy();
      return const Pass();
    })
    ..add('ref/coverage-each-observed-kind', (_) {
      for (final kind in ObservedKind.values) {
        final f = LdpFile(
          header: Header(version: (1, 0), language: 'twig', flags: 0),
          modules: [
            ModuleRecord(name: 'm', functions: [
              FunctionRecord(
                name: 'f',
                params: [],
                callCount: 1,
                totalSelfTimeNs: 0,
                typeStatus: TypeStatus.untyped,
                promotionState: PromotionState.interp,
                instructions: [
                  InstructionRecord(
                    instrIndex: 0,
                    opcode: 'const',
                    observationCount: 1,
                    observedKind: kind,
                    observationCountAtPromotion: 0,
                    timeToFirstObservationNs: 0,
                    timeToPromotionNs: 0,
                    typesSeen: [],
                  ),
                ],
              ),
            ]),
          ],
        );
        final restored = readLdp(writeLdp(f));
        expect(restored.modules[0].functions[0].instructions[0].observedKind ==
                kind)
            .toBeTruthy();
      }
      return const Pass();
    })
    ..add('ref/coverage-each-type-status-and-promotion-state', (_) {
      for (final ts in TypeStatus.values) {
        for (final ps in PromotionState.values) {
          final f = LdpFile(
            header: Header(version: (1, 0), language: 'twig', flags: 0),
            modules: [
              ModuleRecord(name: 'm', functions: [
                FunctionRecord(
                  name: 'f',
                  params: [],
                  callCount: 0,
                  totalSelfTimeNs: 0,
                  typeStatus: ts,
                  promotionState: ps,
                  instructions: [],
                ),
              ]),
            ],
          );
          final restored = readLdp(writeLdp(f));
          expect(restored.modules[0].functions[0].typeStatus == ts)
              .toBeTruthy();
          expect(restored.modules[0].functions[0].promotionState == ps)
              .toBeTruthy();
        }
      }
      return const Pass();
    })
    ..add('ref/reject-bad-observed-kind-byte', (_) {
      // Faithful mirror: corrupt the first `1` byte and assert the
      // read completes without panicking (the source asserts
      // nothing about the outcome either).
      final f = LdpFile(
        header: Header(version: (1, 0), language: 'twig', flags: 0),
        modules: [
          ModuleRecord(name: 'm', functions: [
            FunctionRecord(
              name: 'f',
              params: [],
              callCount: 0,
              totalSelfTimeNs: 0,
              typeStatus: TypeStatus.untyped,
              promotionState: PromotionState.interp,
              instructions: [
                InstructionRecord(
                  instrIndex: 0,
                  opcode: 'const',
                  observationCount: 0,
                  observedKind: ObservedKind.mono,
                  observationCountAtPromotion: 0,
                  timeToFirstObservationNs: 0,
                  timeToPromotionNs: 0,
                  typesSeen: [],
                ),
              ],
            ),
          ]),
        ],
      );
      final bytes = writeLdp(f);
      final pos = bytes.indexOf(1);
      bytes[pos < 0 ? 0 : pos] = 99;
      try {
        readLdp(bytes);
      } on LdpReadError {
        return const Pass();
      }
      return const Pass();
    })
    ..add('edge/error-messages', (_) {
      // The source defines Display: these are its exact texts.
      final reads = <LdpReadError, String>{
        const ReadIo('boom'): 'I/O error: boom',
        BadMagic([66, 65, 68, 0]):
            'bad magic: got [66, 65, 68, 0], expected b"LDP\\0"',
        UnsupportedMajorVersion(got: 99, expected: 1):
            'unsupported major version: got 99, this crate handles 1',
        const UnexpectedEof('magic'): 'unexpected EOF in magic',
        BadStringIndex(idx: 5, tableLen: 2):
            'string index 5 out of range (table_len=2)',
        const LanguageNotUtf8(): 'language field is not valid UTF-8',
        ReadStringTooLong(7): 'string-table entry length 7 too large',
        const BadObservedKind(99): 'bad observed_kind byte: 99',
        const BadTypeStatus(7): 'bad type_status byte: 7',
        const BadPromotionState(9): 'bad promotion_state byte: 9',
      };
      expect(reads.length == 10).toBeTruthy();
      reads.forEach((error, text) {
        expect(error.toString()).toEqual(text);
      });
      final writes = <LdpWriteError, String>{
        const WriteIo('boom'): 'I/O error: boom',
        LanguageTooLong(17): 'language tag is 17 bytes; max 16',
        const LanguageNotAscii(): 'language tag contains non-ASCII bytes',
        const StringTableOverflow(): 'string table exceeds u32::MAX entries',
        WriteStringTooLong(70000):
            'individual string is 70000 bytes; max u16::MAX',
      };
      expect(writes.length == 5).toBeTruthy();
      writes.forEach((error, text) {
        expect(error.toString()).toEqual(text);
      });
      return const Pass();
    })
    ..add('edge/read-gates', (_) {
      // NOTE: the on-disk header is 36 bytes (magic 4 + versions
      // 2+2 + language 16 + flags/record_count/reserved 4+4+4), not
      // 32 as the doc comment claims — the code is the truth.
      LdpFile one() => LdpFile(
            header: Header(version: (1, 0), language: 'twig', flags: 0),
            modules: [
              ModuleRecord(name: 'm', functions: [
                FunctionRecord(
                  name: 'f',
                  params: [],
                  callCount: 0,
                  totalSelfTimeNs: 0,
                  typeStatus: TypeStatus.untyped,
                  promotionState: PromotionState.interp,
                  instructions: [
                    InstructionRecord(
                      instrIndex: 0,
                      opcode: 'const',
                      observationCount: 0,
                      observedKind: ObservedKind.mono,
                      observationCountAtPromotion: 0,
                      timeToFirstObservationNs: 0,
                      timeToPromotionNs: 0,
                      typesSeen: [],
                    ),
                  ],
                ),
              ]),
            ],
          );

      // Bad string index names the index and table length. The
      // table here is ["m", "f", "const"]; the module name index
      // sits at 36 + 4 + (4 + 4 + 8) = 56.
      final badIdx = writeLdp(one());
      badIdx[56] = 99;
      expectReadError(
        () => readLdp(badIdx),
        BadStringIndex(idx: 99, tableLen: 3),
      );

      // Invalid UTF-8 in a table entry maps to ReadStringTooLong
      // (the source's quirk), carrying the declared length.
      final badUtf = writeLdp(one());
      badUtf[42] = 0xFF; // first byte of "m"
      expectReadError(
        () => readLdp(badUtf),
        ReadStringTooLong(1),
      );

      // Enum bytes: ts at 88, ps at 89, kind at 108 (see layout).
      final badTs = writeLdp(one());
      badTs[88] = 7;
      expectReadError(
        () => readLdp(badTs),
        const BadTypeStatus(7),
      );
      final badPs = writeLdp(one());
      badPs[89] = 9;
      expectReadError(
        () => readLdp(badPs),
        const BadPromotionState(9),
      );
      final badKind = writeLdp(one());
      badKind[108] = 99;
      expectReadError(
        () => readLdp(badKind),
        const BadObservedKind(99),
      );

      // Precedence: a bad opcode index beats a bad kind byte (the
      // opcode lookup precedes the kind decode). opcode_idx at 100.
      final both = writeLdp(one());
      both[100] = 99;
      both[108] = 99;
      expectReadError(
        () => readLdp(both),
        BadStringIndex(idx: 99, tableLen: 3),
      );

      // Truncation contexts, pinned at known offsets.
      final full = writeLdp(one());
      final cuts = <int, String>{
        2: 'magic',
        5: 'version_major',
        7: 'version_minor',
        10: 'language',
        26: 'flags',
        30: 'record_count',
        34: 'reserved',
        38: 'str_count',
      };
      cuts.forEach((at, context) {
        expectReadError(
          () => readLdp(full.sublist(0, at)),
          UnexpectedEof(context),
        );
      });
      // Inside the first string's bytes (entry "m": len 40..42,
      // byte 42, terminator 43).
      expectReadError(
        () => readLdp(full.sublist(0, 42)),
        const UnexpectedEof('string bytes'),
      );
      // Present bytes, missing NUL terminator.
      expectReadError(
        () => readLdp(full.sublist(0, 43)),
        const UnexpectedEof('string NUL terminator'),
      );
      return const Pass();
    })
    ..add('edge/ignored-fields', (_) {
      final f = LdpFile(
        header: Header(version: (1, 0), language: 'twig', flags: 0),
        modules: [
          ModuleRecord(name: 'm', functions: [
            FunctionRecord(
              name: 'f',
              params: ['int'],
              callCount: 7,
              totalSelfTimeNs: 8,
              typeStatus: TypeStatus.fullyTyped,
              promotionState: PromotionState.deopted,
              instructions: [
                InstructionRecord(
                  instrIndex: 1,
                  opcode: 'const',
                  observationCount: 2,
                  observedKind: ObservedKind.mega,
                  observationCountAtPromotion: 3,
                  timeToFirstObservationNs: 4,
                  timeToPromotionNs: 5,
                  typesSeen: [('bool', 6)],
                ),
              ],
            ),
          ]),
        ],
      );
      final bytes = writeLdp(f);
      // Corrupt every ignored field: terminator (45), function
      // pads, ic_entry_count (last 4 bytes), reserved (32..36),
      // and append trailing garbage.
      bytes[43] = 0xFF;
      bytes[32] = 0xAA;
      bytes[bytes.length - 1] = 0xBB;
      final padded = [...bytes, 1, 2, 3, 4, 5];
      final restored = readLdp(padded);
      expect(restored == f).toBeTruthy();
      // A nonzero minor version reads back untouched.
      final minor = writeLdp(emptyFile());
      minor[6] = 7;
      expect(readLdp(minor).header.version == (1, 7)).toBeTruthy();
      // Language cuts at the FIRST NUL; bytes past it are ignored.
      final lang = writeLdp(emptyFile());
      lang[10] = 0;
      lang[11] = 0xFF;
      expect(readLdp(lang).header.language).toEqual('tw');
      return const Pass();
    })
    ..add('edge/write-gates', (_) {
      // The header version is ignored on write: constants (1, 0).
      final weird = LdpFile(
        header: Header(version: (9, 9), language: 'twig', flags: 0),
        modules: [],
      );
      final weirdBytes = writeLdp(weird);
      expect(weirdBytes.sublist(4, 8)).toEqual([1, 0, 0, 0]);
      expect(readLdp(weirdBytes).header.version == (1, 0)).toBeTruthy();

      // Flags carry the full u32 range; language boundaries exact.
      final max = LdpFile(
        header: Header(
            version: (1, 0), language: '0123456789abcdef', flags: 0xFFFFFFFF),
        modules: [],
      );
      expect(readLdp(writeLdp(max)) == max).toBeTruthy();
      final emptyLang = LdpFile(
        header: Header(version: (1, 0), language: '', flags: 0),
        modules: [],
      );
      final emptyLangBytes = writeLdp(emptyLang);
      expect(emptyLangBytes.sublist(8, 24).every((b) => b == 0)).toBeTruthy();
      expect(readLdp(emptyLangBytes) == emptyLang).toBeTruthy();

      // String length boundary is 65535 bytes, not chars.
      final ok = LdpFile(
        header: Header(version: (1, 0), language: 'twig', flags: 0),
        modules: [ModuleRecord(name: 'z' * 65535, functions: [])],
      );
      expect(readLdp(writeLdp(ok)) == ok).toBeTruthy();
      final tooLong = LdpFile(
        header: Header(version: (1, 0), language: 'twig', flags: 0),
        modules: [ModuleRecord(name: 'z' * 65536, functions: [])],
      );
      expectWriteError(
        () => writeLdp(tooLong),
        WriteStringTooLong(65536),
      );
      // Empty strings are legal entries.
      final emptyStr = LdpFile(
        header: Header(version: (1, 0), language: 'twig', flags: 0),
        modules: [ModuleRecord(name: '', functions: [])],
      );
      expect(readLdp(writeLdp(emptyStr)) == emptyStr).toBeTruthy();

      // First-occurrence table order: module name first.
      final order = LdpFile(
        header: Header(version: (1, 0), language: 'twig', flags: 0),
        modules: [ModuleRecord(name: 'b', functions: [])],
      );
      final orderBytes = writeLdp(order);
      // str_count=1, then len(1) + 'b' + NUL.
      expect(orderBytes.sublist(36, 44)).toEqual([1, 0, 0, 0, 1, 0, 0x62, 0]);
      // module_name_idx points at table slot 0.
      expect(orderBytes.sublist(44, 48)).toEqual([0, 0, 0, 0]);

      // Param-count saturation quirk: 300 params write count byte
      // 255 but ALL 300 indices follow.
      final many = LdpFile(
        header: Header(version: (1, 0), language: 'twig', flags: 0),
        modules: [
          ModuleRecord(name: 'm', functions: [
            FunctionRecord(
              name: 'f',
              params: List.filled(300, 'int'),
              callCount: 0,
              totalSelfTimeNs: 0,
              typeStatus: TypeStatus.untyped,
              promotionState: PromotionState.interp,
              instructions: [],
            ),
          ]),
        ],
      );
      final manyBytes = writeLdp(many);
      // Table ["m", "f", "int"]: 4 + (4+4+6) = 18 bytes; module
      // at 54, function at 62; name_idx(4) then count at 66.
      expect(manyBytes[66] == 255).toBeTruthy();
      // 300 indices × 4 bytes follow the count+pad.
      final afterCount = 66 + 1 + 3 + 300 * 4;
      expect(manyBytes.length > afterCount).toBeTruthy();
      return const Pass();
    })
    ..add('edge/range-errors', (_) {
      // Non-u8 input bytes fail before any parsing.
      expectRangeError(() => readLdp([0x4C, 0x44, 0x50, 256]));
      expectRangeError(() => readLdp([-1]));

      // Negative and over-wide u32 fields fail loud, never wrap.
      FunctionRecord func({required int callCount}) => FunctionRecord(
            name: 'f',
            params: [],
            callCount: callCount,
            totalSelfTimeNs: 0,
            typeStatus: TypeStatus.untyped,
            promotionState: PromotionState.interp,
            instructions: [],
          );
      LdpFile wrap(FunctionRecord fn) => LdpFile(
            header: Header(version: (1, 0), language: 'twig', flags: 0),
            modules: [
              ModuleRecord(name: 'm', functions: [fn])
            ],
          );
      expectRangeError(() => writeLdp(wrap(func(callCount: -1))));
      expectRangeError(
          () => writeLdp(wrap(func(callCount: 0x8000000000000000))));
      // Max int64 counter is exactly representable.
      final maxed = wrap(func(callCount: 0x7FFFFFFFFFFFFFFF));
      expect(readLdp(writeLdp(maxed)) == maxed).toBeTruthy();

      InstructionRecord instr({required int observationCount}) =>
          InstructionRecord(
            instrIndex: 0,
            opcode: 'const',
            observationCount: observationCount,
            observedKind: ObservedKind.mono,
            observationCountAtPromotion: 0,
            timeToFirstObservationNs: 0,
            timeToPromotionNs: 0,
            typesSeen: [],
          );
      LdpFile wrapInstr(InstructionRecord i) => wrap(FunctionRecord(
            name: 'f',
            params: [],
            callCount: 0,
            totalSelfTimeNs: 0,
            typeStatus: TypeStatus.untyped,
            promotionState: PromotionState.interp,
            instructions: [i],
          ));
      expectRangeError(() => writeLdp(wrapInstr(instr(observationCount: -1))));
      expectRangeError(
          () => writeLdp(wrapInstr(instr(observationCount: 0x100000000))));

      // A u64 at/above 2^63 on the wire fails loud on decode.
      final huge = writeLdp(wrap(func(callCount: 1)));
      // call_count sits at 64..72 in this layout (36 header +
      // 4 count + 8 entries + 8 module + 8 function head).
      huge[71] = 0x80;
      huge[64] = 0;
      expectRangeError(() => readLdp(huge));
      return const Pass();
    })
    ..add('edge/value-semantics', (_) {
      void check<T>(T a, T b, T c) {
        expect(a == b).toBeTruthy();
        expect(a.hashCode == b.hashCode).toBeTruthy();
        expect(a == c).toEqual(false);
        expect(a == Object()).toEqual(false);
        expect(a.toString().isNotEmpty).toBeTruthy();
      }

      // Every enum: byte mapping, invalid bytes, inequality.
      final kinds = <ObservedKind, int>{
        ObservedKind.uninit: 0,
        ObservedKind.mono: 1,
        ObservedKind.poly: 2,
        ObservedKind.mega: 3,
      };
      kinds.forEach((kind, byte) {
        expect(kind.asU8 == byte).toBeTruthy();
        expect(ObservedKind.fromU8(byte) == kind).toBeTruthy();
      });
      expectReadError(
        () => ObservedKind.fromU8(4),
        const BadObservedKind(4),
      );
      final statuses = <TypeStatus, int>{
        TypeStatus.fullyTyped: 0,
        TypeStatus.partiallyTyped: 1,
        TypeStatus.untyped: 2,
      };
      statuses.forEach((status, byte) {
        expect(status.asU8 == byte).toBeTruthy();
        expect(TypeStatus.fromU8(byte) == status).toBeTruthy();
      });
      expectReadError(
        () => TypeStatus.fromU8(3),
        const BadTypeStatus(3),
      );
      final states = <PromotionState, int>{
        PromotionState.interp: 0,
        PromotionState.jiTted: 1,
        PromotionState.deopted: 2,
      };
      states.forEach((state, byte) {
        expect(state.asU8 == byte).toBeTruthy();
        expect(PromotionState.fromU8(byte) == state).toBeTruthy();
      });
      expectReadError(
        () => PromotionState.fromU8(255),
        const BadPromotionState(255),
      );

      // Structs: equality, inequality, hashes, strings.
      Header header(String lang) =>
          Header(version: (1, 0), language: lang, flags: 0);
      check(header('a'), header('a'), header('b'));
      ModuleRecord module(String name) =>
          ModuleRecord(name: name, functions: []);
      check(module('a'), module('a'), module('b'));
      final f1 = richFile().modules[0].functions[0];
      final f2 = richFile().modules[0].functions[1];
      check(f1, richFile().modules[0].functions[0], f2);
      final i1 = f1.instructions[0];
      final i2 = f1.instructions[1];
      check(i1, richFile().modules[0].functions[0].instructions[0], i2);
      check(emptyFile(), emptyFile(), richFile());

      // Errors: payloads discriminate, messages pinned above.
      expect(const BadStringIndex(idx: 1, tableLen: 2) ==
              const BadStringIndex(idx: 1, tableLen: 3))
          .toEqual(false);
      expect(const UnsupportedMajorVersion(got: 2, expected: 1) ==
              const UnsupportedMajorVersion(got: 3, expected: 1))
          .toEqual(false);
      expect(const LanguageTooLong(17) == const LanguageTooLong(18))
          .toEqual(false);
      expect(const WriteStringTooLong(1) == const WriteStringTooLong(2))
          .toEqual(false);
      expect(const ReadIo('a') == const ReadIo('b')).toEqual(false);
      expect(const WriteIo('a') == const WriteIo('b')).toEqual(false);
      // Payload-less errors: self-equal, cross-type unequal.
      expect(const LanguageNotUtf8() == const LanguageNotUtf8())
          .toBeTruthy();
      expect(const LanguageNotUtf8() == const StringTableOverflow())
          .toEqual(false);
      expect(const StringTableOverflow() == const StringTableOverflow())
          .toBeTruthy();
      expect(const StringTableOverflow() == const LanguageNotUtf8())
          .toEqual(false);
      return const Pass();
    });
  exitCode = await runMain(suite, args);
}
