import 'dart:math';

import 'package:coding_adventures_compiler_source_map/compiler_source_map.dart';
import 'package:test/test.dart';

String _describeSealed(CompilerSourceMapException error) => switch (error) {
      InvalidPositionException() => 'invalidPosition',
      InvalidIdentifierException() => 'invalidIdentifier',
      InvalidSpanException() => 'invalidSpan',
      InvalidPassNameException() => 'invalidPassName',
      ConflictingMappingException() => 'conflictingMapping',
      BudgetExceededException() => 'budgetExceeded',
    };

void main() {
  group('Standing Rule #20 sealed exceptions and value semantics', () {
    test('all variants are closed and payload-blind', () {
      const variants = <CompilerSourceMapException>[
        CompilerSourceMapException.invalidPosition(),
        CompilerSourceMapException.invalidIdentifier(),
        CompilerSourceMapException.invalidSpan(),
        CompilerSourceMapException.invalidPassName(),
        CompilerSourceMapException.conflictingMapping(),
        CompilerSourceMapException.budgetExceeded(),
      ];
      for (final err in variants) {
        expect(err.toString(), startsWith('$exceptionPrefix[${err.code}]: '));
        expect(_describeSealed(err), equals(err.kind.name));
      }
    });

    test('model equality and hashCode behave as value types', () {
      final p1 = SourcePosition(file: 'a.bf', line: 1, column: 2, length: 3);
      final p2 = SourcePosition(file: 'a.bf', line: 1, column: 2, length: 3);
      expect(p1, equals(p2));
      expect(p1.hashCode, equals(p2.hashCode));

      const s1 = IrToMachineCodeSpan(mcOffset: 8, mcLength: 4);
      const s2 = IrToMachineCodeSpan(mcOffset: 8, mcLength: 4);
      expect(s1, equals(s2));
      expect(s1.hashCode, equals(s2.hashCode));

      const e1 = IrToMachineCodeEntry(irId: 1, mcOffset: 8, mcLength: 4);
      const e2 = IrToMachineCodeEntry(irId: 1, mcOffset: 8, mcLength: 4);
      expect(e1, equals(e2));
      expect(e1.hashCode, equals(e2.hashCode));
    });
  });

  group('5-Class Security Showcase', () {
    test('1. checked 32-bit integer and span validation', () {
      expect(
        () => SourcePosition(
          file: 'a.bf',
          line: maxSafeInt32 + 1,
          column: 1,
          length: 1,
        ),
        throwsA(isA<InvalidPositionException>()),
      );
      expect(
        () => SourceToAst().lookupByNodeId(-1),
        throwsA(isA<InvalidIdentifierException>()),
      );
      expect(
        () => IrToMachineCode().lookupByMcOffset(maxSafeInt32 + 1),
        throwsA(isA<InvalidSpanException>()),
      );
      expect(
        () => IrToMachineCode().lookupByMcOffset(-1),
        throwsA(isA<InvalidSpanException>()),
      );
    });

    test('2. UTF-16 scalar and NUL byte validation on file and passName', () {
      final validEmoji = SourcePosition(
          file: 'src_\u{1F389}.bf', line: 1, column: 1, length: 1);
      expect(validEmoji.file, contains('\u{1F389}'));

      for (final bad in <String>[
        '',
        'a' * (maxFileLength + 1),
        'bad\x00path.bf',
        'bad\uD800',
        'bad\uD800x',
        'bad\uDC00',
      ]) {
        expect(
          () => SourcePosition(file: bad, line: 1, column: 1, length: 1),
          throwsA(isA<InvalidPositionException>()),
        );
      }

      expect(
        () => IrToIr('bad\x00pass'),
        throwsA(isA<InvalidPassNameException>()),
      );
    });

    test('3. CWE-400 segment, pass, ID-list, and composite fan-out caps', () {
      final pos = SourcePosition(file: 'a.bf', line: 1, column: 1, length: 1);
      final s2a = SourceToAst(maxEntries: 1)..add(pos, 1);
      expect(
        () => s2a.add(pos, 2),
        throwsA(isA<BudgetExceededException>()),
      );

      final a2i = AstToIr(maxEntries: 1, maxIdsPerEntry: 2);
      expect(
        () => a2i.add(1, const [1, 2, 3]),
        throwsA(isA<BudgetExceededException>()),
      );
      a2i.add(1, const [1, 2]);
      expect(
        () => a2i.add(2, const [3]),
        throwsA(isA<BudgetExceededException>()),
      );

      final i2i = IrToIr('p', maxEntries: 2, maxIdsPerEntry: 2);
      i2i.addMapping(1, const [10]);
      i2i.addDeletion(2);
      expect(
        () => i2i.addMapping(3, const [20]),
        throwsA(isA<BudgetExceededException>()),
      );
      expect(
        () => i2i.addDeletion(4),
        throwsA(isA<BudgetExceededException>()),
      );
      expect(i2i.lookupByNewId(99), isNull);

      final mc = IrToMachineCode(maxEntries: 1)..add(10, 0, 4);
      expect(
        () => mc.add(11, 4, 4),
        throwsA(isA<BudgetExceededException>()),
      );
      expect(mc.lookupByIrId(999), isNull);

      // Exponential 1-to-many fan-out capped by maxFanOut.
      final fanChain = SourceMapChain(
        sourceToAst: SourceToAst()..add(pos, 1),
        astToIr: AstToIr()..add(1, const [1]),
        irToMachineCode: IrToMachineCode(),
        maxPasses: 4,
        maxFanOut: 8,
      );
      final split1 = IrToIr('split1')..addMapping(1, const [2, 3, 4, 5]);
      final split2 = IrToIr('split2')
        ..addMapping(2, const [10, 11, 12])
        ..addMapping(3, const [13, 14, 15])
        ..addMapping(4, const [16, 17, 18])
        ..addMapping(5, const [19, 20, 21]);
      fanChain
        ..addOptimizerPass(split1)
        ..addOptimizerPass(split2);
      expect(
        () => fanChain.sourceToMc(pos),
        throwsA(isA<BudgetExceededException>()),
      );

      // maxPasses cap enforced.
      fanChain
        ..addOptimizerPass(IrToIr('p3'))
        ..addOptimizerPass(IrToIr('p4'));
      expect(
        () => fanChain.addOptimizerPass(IrToIr('p5')),
        throwsA(isA<BudgetExceededException>()),
      );

      // Missing source position, empty ast_to_ir, all-deleted pass, missing mc.
      final emptyChain = SourceMapChain();
      expect(emptyChain.mcToSource(0), isNull);
      emptyChain.irToMachineCode = IrToMachineCode()..add(10, 0, 4);
      expect(emptyChain.sourceToMc(pos), isNull);
      emptyChain.sourceToAst.add(pos, 1);
      expect(emptyChain.sourceToMc(pos), isNull);
      emptyChain.astToIr.add(1, const []);
      expect(emptyChain.sourceToMc(pos), isNull);
      expect(emptyChain.mcToSource(0), isNull);

      final delChain = SourceMapChain(
        sourceToAst: SourceToAst()..add(pos, 1),
        astToIr: AstToIr()..add(1, const [10]),
        irToMachineCode: IrToMachineCode()..add(10, 0, 4),
      )..addOptimizerPass(IrToIr('drop')..addDeletion(10));
      expect(delChain.sourceToMc(pos), isNull);
      expect(delChain.mcToSource(0), isNull);
    });

    test('4. zero payload reflection on validation errors', () {
      const secret = 'CANARY_SOURCE_MAP_SECRET_5512';
      for (final action in [
        () => SourcePosition(
              file: '$secret\x00.bf',
              line: 1,
              column: 1,
              length: 1,
            ),
        () => IrToIr('$secret\x00pass'),
      ]) {
        try {
          action();
          fail('Expected CompilerSourceMapException');
        } on CompilerSourceMapException catch (err) {
          expect(err.message.contains(secret), isFalse);
          expect(err.toString().contains(secret), isFalse);
        }
      }
    });

    test('5. defensive immutable copies across all inputs and outputs', () {
      final pos = SourcePosition(file: 'a.bf', line: 1, column: 1, length: 1);
      final s2a = SourceToAst()..add(pos, 1);
      expect(() => s2a.entries.clear(), throwsUnsupportedError);

      final irInput = <int>[10, 11];
      final a2i = AstToIr()..add(1, irInput);
      irInput.add(99);
      expect(a2i.lookupByAstNodeId(1), equals([10, 11]));
      expect(() => a2i.entries.clear(), throwsUnsupportedError);
      expect(() => a2i.lookupByAstNodeId(1)!.clear(), throwsUnsupportedError);

      final newInput = <int>[20];
      final pass = IrToIr('p')
        ..addMapping(10, newInput)
        ..addDeletion(11);
      newInput.add(88);
      expect(pass.lookupByOriginalId(10), equals([20]));
      expect(pass.lookupByOriginalId(999), isNull);
      expect(() => pass.entries.clear(), throwsUnsupportedError);
      expect(() => pass.deleted.clear(), throwsUnsupportedError);

      final mc = IrToMachineCode()..add(20, 0, 4);
      expect(() => mc.entries.clear(), throwsUnsupportedError);

      final chain = SourceMapChain(
        sourceToAst: s2a,
        astToIr: a2i,
        irToMachineCode: mc,
      )..addOptimizerPass(pass);
      expect(() => chain.irToIr.clear(), throwsUnsupportedError);
      expect(() => chain.sourceToMc(pos)!.clear(), throwsUnsupportedError);
      expect(chain.mcToSource(0), equals(pos));
    });
  });

  group('PRNG property tests & fuzz loop', () {
    test('200-case deterministic PRNG round-trip property test', () {
      final rng = Random(20270103);
      for (var i = 0; i < 200; i += 1) {
        final pos = SourcePosition(
          file: 'f$i.bf',
          line: 1 + rng.nextInt(100),
          column: 1 + rng.nextInt(80),
          length: rng.nextInt(10),
        );
        final astId = i + 1;
        final ir1 = astId * 10;
        final ir2 = ir1 + 5;
        final mcOffset = i * 16;
        final mcLen = 1 + rng.nextInt(15);

        final pass = IrToIr('pass_$i')..addMapping(ir1, [ir2]);
        final chain = SourceMapChain(
          sourceToAst: SourceToAst()..add(pos, astId),
          astToIr: AstToIr()..add(astId, [ir1]),
          irToMachineCode: IrToMachineCode()..add(ir2, mcOffset, mcLen),
        )..addOptimizerPass(pass);

        final forward = chain.sourceToMc(pos);
        expect(forward, isNotNull);
        expect(forward!.single.irId, equals(ir2));
        expect(chain.mcToSource(mcOffset), equals(pos));
        expect(chain.mcToSource(mcOffset + mcLen - 1), equals(pos));
        expect(chain.mcToSource(mcOffset + mcLen), isNull);
      }
    });

    test('10,000-iteration deterministic fuzz loop', () {
      final rng = Random(909090);
      final files = <String>['', 'a.bf', 'x\x00y', 'z\uD800', 'ok.bas'];
      for (var i = 0; i < 10000; i += 1) {
        final file = files[rng.nextInt(files.length)];
        final line = rng.nextInt(10) - 2;
        final col = rng.nextInt(10) - 2;
        final len = rng.nextInt(10) - 2;
        try {
          final pos =
              SourcePosition(file: file, line: line, column: col, length: len);
          final id = rng.nextInt(10) - 2;
          final mcOff = rng.nextInt(20) - 5;
          final mcLen = rng.nextInt(20) - 5;
          final pass = IrToIr(file);
          if (rng.nextBool()) {
            pass.addMapping(id, [id + 1]);
            pass.addDeletion(id);
          } else {
            pass.addDeletion(id);
            pass.addMapping(id, [id + 1]);
          }
          IrToMachineCode().add(id, mcOff, mcLen);
          expect(pos.toString(), isNotEmpty);
        } on CompilerSourceMapException catch (err) {
          expect(err.code, isNotEmpty);
        }
      }
    });
  });
}
