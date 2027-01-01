import 'dart:math';

import 'package:coding_adventures_compiler_ir/coding_adventures_compiler_ir.dart';
import 'package:test/test.dart';

void main() {
  group('Domain Helpers, Immutability & ID Generator', () {
    test('isValidCoreName and isValidCoreText enforce exact BF03 domains', () {
      expect(isValidCoreName('_start'), isTrue);
      expect(isValidCoreName('ADD'), isTrue);
      expect(isValidCoreName('NOP'), isTrue);
      expect(isValidCoreName('v'), isTrue);
      expect(isValidCoreName('v0a'), isTrue);
      expect(isValidCoreName('a' * maxLabelLength), isTrue);

      expect(isValidCoreName(''), isFalse);
      expect(isValidCoreName('a' * (maxLabelLength + 1)), isFalse);
      expect(isValidCoreName('v0'), isFalse);
      expect(isValidCoreName('v42'), isFalse);
      expect(isValidCoreName('9abc'), isFalse);

      expect(isValidCoreText('note'), isTrue);
      expect(isValidCoreText('a' * maxCommentLength), isTrue);
      expect(isValidCoreText(''), isFalse);
      expect(isValidCoreText('a' * (maxCommentLength + 1)), isFalse);
      expect(isValidCoreText(' lead'), isFalse);
      expect(isValidCoreText('trail '), isFalse);
      expect(isValidCoreText('#hash'), isFalse);
      expect(isValidCoreText('semi;colon'), isFalse);
      expect(isValidCoreText('co:lon'), isFalse);
      expect(isValidCoreText('tab\there'), isFalse);
      expect(isValidCoreText('nl\nhere'), isFalse);
    });

    test('Defensive ownership and value equality/hashCode on IR records', () {
      final rawOps = <IrOperand>[const IrRegister(0), const IrImmediate(42)];
      final ins = IrInstruction(op: IrOp.loadImm, operands: rawOps, id: 1);
      rawOps.add(const IrImmediate(99));
      expect(ins.operands, hasLength(2));
      expect(
          () => ins.operands.add(const IrImmediate(1)), throwsUnsupportedError);

      final rawData = <IrDataDecl>[
        const IrDataDecl(label: 'buf', size: 16, init: 0),
      ];
      final rawIns = <IrInstruction>[ins];
      final prog = IrProgram(
        entryLabel: '_start',
        data: rawData,
        instructions: rawIns,
      );
      rawData.clear();
      rawIns.clear();
      expect(prog.data, hasLength(1));
      expect(prog.instructions, hasLength(1));
      expect(
        () => prog.data.add(const IrDataDecl(label: 'x', size: 1, init: 0)),
        throwsUnsupportedError,
      );
      expect(() => prog.instructions.add(ins), throwsUnsupportedError);

      final withData =
          prog.addingData(const IrDataDecl(label: 'buf2', size: 8, init: 1));
      final withIns = withData.addingInstruction(
        IrInstruction(op: IrOp.halt, id: 2),
      );
      expect(prog.data, hasLength(1));
      expect(withData.data, hasLength(2));
      expect(withIns.instructions, hasLength(2));

      final reg = const IrRegister(3);
      final imm = const IrImmediate(-5);
      final lbl = const IrLabel('loop');
      final txt = const IrText('hello');
      expect(reg.toString(), equals('v3'));
      expect(imm.toString(), equals('-5'));
      expect(lbl.toString(), equals('loop'));
      expect(txt.toString(), equals('hello'));
      expect(reg, equals(const IrRegister(3)));
      expect(imm, equals(const IrImmediate(-5)));
      expect(lbl, equals(const IrLabel('loop')));
      expect(txt, equals(const IrText('hello')));
      expect(reg.hashCode, equals(const IrRegister(3).hashCode));
      expect(imm.hashCode, equals(const IrImmediate(-5).hashCode));
      expect(lbl.hashCode, equals(const IrLabel('loop').hashCode));
      expect(txt.hashCode, equals(const IrText('hello').hashCode));
      expect(
        const IrDataDecl(label: 'buf', size: 16, init: 0).hashCode,
        equals(prog.data.first.hashCode),
      );
      expect(ins.hashCode, equals(prog.instructions.first.hashCode));
      expect(
        prog.hashCode,
        equals(
          IrProgram(
            entryLabel: '_start',
            data: const <IrDataDecl>[
              IrDataDecl(label: 'buf', size: 16, init: 0),
            ],
            instructions: <IrInstruction>[
              IrInstruction(
                op: IrOp.loadImm,
                operands: const <IrOperand>[IrRegister(0), IrImmediate(42)],
                id: 1,
              ),
            ],
          ).hashCode,
        ),
      );
      expect(
        IrInstruction(
          op: IrOp.loadImm,
          operands: const <IrOperand>[IrRegister(0)],
          id: 1,
        ),
        isNot(equals(ins)),
      );
    });

    test('IdGenerator and coreIdSequence enforce atomic exhaustion', () {
      final gen = IdGenerator();
      expect(gen.current, equals(0));
      expect(gen.next(), equals(0));
      expect(gen.next(), equals(1));
      expect(gen.current, equals(2));

      final last = IdGenerator(maxOrdinaryId);
      expect(last.next(), equals(maxOrdinaryId));
      expect(last.current, equals(exhaustedNextId));
      expect(
        () => last.next(),
        throwsA(
          isA<CompilerIrException>().having(
            (e) => e.errorCode,
            'errorCode',
            equals(CompilerIrErrorCode.invalidIdSequence),
          ),
        ),
      );
      expect(last.current, equals(exhaustedNextId));

      expect(
        () => IdGenerator(-1),
        throwsA(isA<CompilerIrException>()),
      );
      expect(
        () => coreIdSequence(maxOrdinaryId, 2),
        throwsA(isA<CompilerIrException>()),
      );
      expect(
        () => coreIdSequence(0, maxIdSequenceCount + 1),
        throwsA(isA<CompilerIrException>()),
      );
    });
  });

  group('Standing Rule #20 & 5-Class Security Showcase', () {
    test('Class 1 (CWE-400): Rejects oversized text, lines, data, and ops', () {
      expect(
        () => parseCoreProfile('a' * (maxTextBytes + 1)),
        throwsA(
          isA<CompilerIrException>().having(
            (e) => e.errorCode,
            'errorCode',
            equals(CompilerIrErrorCode.budgetExceeded),
          ),
        ),
      );
      expect(
        () => parseCoreProfile('\n' * (maxTextLines + 1)),
        throwsA(isA<CompilerIrException>()),
      );
      final tooManyData = IrProgram(
        entryLabel: '_start',
        data: List<IrDataDecl>.generate(
          maxDataDecls + 1,
          (i) => IrDataDecl(label: 'd$i', size: 1, init: 0),
        ),
      );
      expect(
        () => validateCoreProfile(tooManyData),
        throwsA(
          isA<CompilerIrException>().having(
            (e) => e.errorCode,
            'errorCode',
            equals(CompilerIrErrorCode.budgetExceeded),
          ),
        ),
      );

      final tooBigComments = IrProgram(
        entryLabel: '_start',
        instructions: List<IrInstruction>.generate(
          maxInstructions,
          (_) => IrInstruction(
            op: IrOp.comment,
            operands: <IrOperand>[IrText('x' * maxCommentLength)],
            id: metadataSentinelId,
          ),
        ),
      );
      expect(
        () => validateCoreProfile(tooBigComments),
        throwsA(
          isA<CompilerIrException>().having(
            (e) => e.errorCode,
            'errorCode',
            equals(CompilerIrErrorCode.budgetExceeded),
          ),
        ),
      );

      expect(
        () => parseCoreProfile(
          '.version 1\n\n.entry _start\n  ADD        v0, v1, v2, v3  ; #0\n',
        ),
        throwsA(
          isA<CompilerIrException>().having(
            (e) => e.errorCode,
            'errorCode',
            equals(CompilerIrErrorCode.budgetExceeded),
          ),
        ),
      );
      expect(
        () => parseCoreProfile(
          '.version 1\n${'\n.data d 1 0\n' * (maxDataDecls + 1)}\n.entry _start\n',
        ),
        throwsA(isA<CompilerIrException>()),
      );
      expect(
        () => parseCoreProfile(
          '.version 1\n\n.entry _start\n${'  NOP  ; #0\n' * (maxInstructions + 1)}',
        ),
        throwsA(isA<CompilerIrException>()),
      );
    });

    test(
        'Class 2 (CWE-190): Rejects non-canonical ints and out-of-range values',
        () {
      for (final bad in const <String>[
        '.version 2\n\n.entry _start\n',
        '.version +1\n\n.entry _start\n',
        '.version 99999999999999999999999\n\n.entry _start\n',
        '.version 1\n\n.data d 1\n\n.entry _start\n',
        '.version 1\n\n.entry _start\n  LOAD_IMM   v99999, 0  ; #0\n',
        '.version 1\n\n.entry _start\n  LOAD_IMM   v0, 2147483648  ; #0\n',
        '.version 1\n\n.entry _start\n  LOAD_IMM   v0  ; #0\n',
        '.version 1\n\n.entry _start\n  LOAD_IMM   v0, 1, 2  ; #0\n',
        '.version 1\n\n.entry _start\n  LOAD_IMM   , 1  ; #0\n',
        '.version 1\n\n.entry _start\n  LOAD_IMM   1, 1  ; #0\n',
        '.version 1\n\n.entry _start\n  JUMP       v0  ; #0\n',
        '.version 1\n\n.entry _start\n  JUMP  ; #0\n',
        '.version 1\n\n.entry _start\n  NOP        v0  ; #0\n',
        '.version 1\n\n.entry _start\n  LABEL      x  ; #-1\n',
        '.version 1\n\n.entry _start\n  HALT\n',
        '.version 1\n\n.entry _start\n\n',
        '.version 1\n\n.entry _start\n\nv0:\n',
        '.version 1\n\n.entry _start\n\nno_colon\n',
        '.version 1\n\n.entry _start\n  ;  bad\n',
        '.version 1\n\n.entry _start\nbad_indent\n',
        '.version 1\n\n.bad _start\n',
        '.version 1\n',
        '.version 1\n\n',
        '.version 1\nbad\n',
        '',
        'bad\n',
        '.version 1\n\n.entry _start',
        '.version 1\r\n\n.entry _start\n',
      ]) {
        expect(
          () => parseCoreProfile(bad),
          throwsA(isA<CompilerIrException>()),
          reason: 'Expected rejection for text: ${bad.replaceAll('\n', r'\n')}',
        );
      }
    });

    test('Class 3 (CWE-116): Strict JSON admission rejects bad shapes & depth',
        () {
      expect(
        () => decodeCoreProgramJson(null),
        throwsA(isA<CompilerIrException>()),
      );
      expect(
        () => decodeCoreProgramJson(<String, Object?>{'version': 1}),
        throwsA(isA<CompilerIrException>()),
      );
      expect(
        () => decodeCoreProgramJson(<Object?, Object?>{
          1: 2,
          'entry': '_start',
          'data': const <Object?>[],
          'instructions': const <Object?>[],
        }),
        throwsA(isA<CompilerIrException>()),
      );
      expect(
        () => decodeCoreProgramJson(<String, Object?>{
          'version': true,
          'entry': '_start',
          'data': const <Object?>[],
          'instructions': const <Object?>[],
        }),
        throwsA(isA<CompilerIrException>()),
      );
      expect(
        () => decodeCoreProgramJson(<String, Object?>{
          'version': 1,
          'entry': 123,
          'data': const <Object?>[],
          'instructions': const <Object?>[],
        }),
        throwsA(isA<CompilerIrException>()),
      );
      expect(
        () => decodeCoreProgramJson(<String, Object?>{
          'version': 1,
          'entry': '_start',
          'data': 'not-list',
          'instructions': const <Object?>[],
        }),
        throwsA(isA<CompilerIrException>()),
      );
      expect(
        () => decodeCoreProgramJson(<String, Object?>{
          'version': 1,
          'entry': '_start',
          'data': const <Object?>[],
          'instructions': <Object?>[
            <String, Object?>{
              'op': 'LOAD_IMM',
              'id': 0,
              'operands': <Object?>['not-map'],
            },
          ],
        }),
        throwsA(isA<CompilerIrException>()),
      );
      expect(
        () => decodeCoreProgramJson(<String, Object?>{
          'version': 1,
          'entry': '_start',
          'data': const <Object?>[],
          'instructions': <Object?>[
            <String, Object?>{
              'op': 'LOAD_IMM',
              'id': 0,
              'operands': <Object?>[
                <String, Object?>{'kind': 123},
              ],
            },
          ],
        }),
        throwsA(isA<CompilerIrException>()),
      );
      expect(
        () => decodeCoreProgramJson(<String, Object?>{
          'version': 1,
          'entry': '_start',
          'data': const <Object?>[],
          'instructions': <Object?>[
            <String, Object?>{
              'op': 'LOAD_IMM',
              'id': 0,
              'operands': <Object?>[
                <String, Object?>{'kind': 'callback'},
              ],
            },
          ],
        }),
        throwsA(isA<CompilerIrException>()),
      );
      expect(
        () => decodeCoreProgramJson(<String, Object?>{
          'version': 1,
          'entry': '_start',
          'data': const <Object?>[],
          'instructions': <Object?>[
            <String, Object?>{
              'op': 'ADD',
              'id': 0,
              'operands': const <Object?>[1, 2, 3, 4],
            },
          ],
        }),
        throwsA(
          isA<CompilerIrException>().having(
            (e) => e.errorCode,
            'errorCode',
            equals(CompilerIrErrorCode.budgetExceeded),
          ),
        ),
      );
      expect(
        () => decodeCoreProgramJson(<String, Object?>{
          'version': 1,
          'entry': '_start',
          'data':
              List<Object?>.filled(maxDataDecls + 1, const <String, Object?>{}),
          'instructions': const <Object?>[],
        }),
        throwsA(
          isA<CompilerIrException>().having(
            (e) => e.errorCode,
            'errorCode',
            equals(CompilerIrErrorCode.budgetExceeded),
          ),
        ),
      );
      Object? deep = 0;
      for (var i = 0; i < maxJsonDepth + 2; i++) {
        deep = <Object?>[deep];
      }
      expect(
        () => decodeCoreProgramJson(deep),
        throwsA(
          isA<CompilerIrException>().having(
            (e) => e.errorCode,
            'errorCode',
            equals(CompilerIrErrorCode.budgetExceeded),
          ),
        ),
      );

      // 10-way depth-14 shared-reference DAG (10^14 virtual leaves, depth <= 16)
      // must trip maxJsonVisitedValues immediately instead of hanging.
      Object dagNode = 'x';
      for (var i = 0; i < 14; i++) {
        dagNode = List<Object?>.filled(10, dagNode);
      }
      expect(
        () => decodeCoreProgramJson(dagNode),
        throwsA(
          isA<CompilerIrException>().having(
            (e) => e.errorCode,
            'errorCode',
            equals(CompilerIrErrorCode.budgetExceeded),
          ),
        ),
      );

      // Oversized cumulative UTF-8 string bytes (2-byte, 3-byte, 4-byte scalars).
      final hugeAscii = <String, Object?>{
        'version': 1,
        'entry': 'a' * (maxCorpusBytes + 1),
        'data': const <Object?>[],
        'instructions': const <Object?>[],
      };
      expect(
        () => decodeCoreProgramJson(hugeAscii),
        throwsA(
          isA<CompilerIrException>().having(
            (e) => e.errorCode,
            'errorCode',
            equals(CompilerIrErrorCode.budgetExceeded),
          ),
        ),
      );
      expect(
        () => decodeCoreProgramJson(<String, Object?>{
          'version': 1,
          'entry': '\u00E9\u20AC\u{1F600}',
          'data': const <Object?>[],
          'instructions': const <Object?>[],
        }),
        throwsA(
          isA<CompilerIrException>().having(
            (e) => e.errorCode,
            'errorCode',
            equals(CompilerIrErrorCode.invalidIdentifier),
          ),
        ),
      );

      // Lone UTF-16 surrogates (high at end, high + non-low, lone low) rejected.
      for (final bad in <String>[
        String.fromCharCode(0xD800),
        '${String.fromCharCode(0xD800)}x',
        String.fromCharCode(0xDC00),
      ]) {
        expect(
          () => decodeCoreProgramJson(<String, Object?>{
            'version': 1,
            'entry': bad,
            'data': const <Object?>[],
            'instructions': const <Object?>[],
          }),
          throwsA(
            isA<CompilerIrException>().having(
              (e) => e.errorCode,
              'errorCode',
              equals(CompilerIrErrorCode.invalidCorpus),
            ),
          ),
        );
      }
    });

    test('Class 4 (CWE-209): All 12 error variants are payload-blind', () {
      const variants = <CompilerIrException>[
        CompilerIrException.invalidProgram(),
        CompilerIrException.invalidVersion(),
        CompilerIrException.invalidIdentifier(),
        CompilerIrException.invalidDataDecl(),
        CompilerIrException.invalidOpcode(),
        CompilerIrException.invalidOperand(),
        CompilerIrException.invalidInstructionId(),
        CompilerIrException.duplicateLabel(),
        CompilerIrException.budgetExceeded(),
        CompilerIrException.invalidText(),
        CompilerIrException.invalidIdSequence(),
        CompilerIrException.invalidCorpus(),
      ];
      expect(variants, hasLength(CompilerIrErrorCode.values.length));
      for (final ex in variants) {
        expect(ex.errorId, equals(ex.errorCode.errorId));
        expect(ex.toString(), equals(ex.message));
        expect(ex.toString(), isNotEmpty);
      }
      expect(redactedPlaceholder, equals('<redacted>'));
      expect(invalidPlaceholder, equals('<invalid>'));
      expect(compilerIrPackageVersion, equals('0.1.0'));

      try {
        parseCoreProfile(
            '.version 1\n\n.entry SECRET_LABEL_99\n  MUL v0  ; #0\n');
        fail('Expected CompilerIrException');
      } on CompilerIrException catch (e) {
        expect(e.toString(), isNot(contains('SECRET_LABEL_99')));
        expect(e.toString(), isNot(contains('MUL')));
      }
    });

    test('Class 5: 200-case deterministic PRNG round-trip property test', () {
      final rng = Random(20270101);
      final ops = IrOp.values;
      for (var trial = 0; trial < 200; trial++) {
        final dataCount = rng.nextInt(4);
        final data = <IrDataDecl>[
          for (var d = 0; d < dataCount; d++)
            IrDataDecl(
              label: 'buf_${trial}_$d',
              size: rng.nextInt(maxDataSize + 1),
              init: rng.nextInt(maxDataInit + 1),
            ),
        ];

        final gen = IdGenerator(rng.nextInt(1000));
        final insCount = rng.nextInt(16);
        final instructions = <IrInstruction>[];
        for (var j = 0; j < insCount; j++) {
          final op = ops[rng.nextInt(ops.length)];
          final operands = <IrOperand>[
            for (final role in op.roles)
              switch (role) {
                IrOperandRole.register => IrRegister(rng.nextInt(64)),
                IrOperandRole.immediate =>
                  IrImmediate(rng.nextInt(20000) - 10000),
                IrOperandRole.registerOrImmediate => rng.nextBool()
                    ? IrRegister(rng.nextInt(64))
                    : IrImmediate(rng.nextInt(2000) - 1000),
                IrOperandRole.label => IrLabel('lbl_${trial}_$j'),
                IrOperandRole.text => IrText('note $trial $j'),
              },
          ];
          instructions.add(
            IrInstruction(
              op: op,
              operands: operands,
              id: op.usesSentinelId ? metadataSentinelId : gen.next(),
            ),
          );
        }

        final program = IrProgram(
          entryLabel: '_start_$trial',
          data: data,
          instructions: instructions,
        );
        final rendered = printCoreProfile(program);
        final reparsed = parseCoreProfile(rendered);
        expect(reparsed, equals(program));
        expect(printCoreProfile(reparsed), equals(rendered));
      }
    });

    test('10,000-iteration hostile mutation fuzz loop', () {
      final rng = Random(0xbf03f00d);
      const alphabet =
          'abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789 _.,;:#-+\n\t\r';
      for (var i = 0; i < 10000; i++) {
        final len = rng.nextInt(64);
        final buf = StringBuffer();
        for (var j = 0; j < len; j++) {
          buf.write(alphabet[rng.nextInt(alphabet.length)]);
        }
        try {
          final parsed = parseCoreProfile(buf.toString());
          expect(printCoreProfile(parsed), equals(buf.toString()));
        } on CompilerIrException {
          // Expected for malformed text inputs.
        }
      }
    });
  });
}
