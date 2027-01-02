import 'dart:math';
import 'dart:typed_data';

import 'package:coding_adventures_brainfuck/brainfuck.dart';
import 'package:test/test.dart';

String _describeSealed(BrainfuckError error) => switch (error) {
      UnmatchedBracketError() => 'unmatchedBracket',
      NestingLimitError() => 'nestingLimit',
      SourceTooLargeError() => 'sourceTooLarge',
      InvalidBudgetError() => 'invalidBudget',
      InvalidByteInputError() => 'invalidByteInput',
      TapeBoundsError() => 'tapeBounds',
      StepLimitExceededError() => 'stepLimitExceeded',
      OutputLimitExceededError() => 'outputLimitExceeded',
    };

void main() {
  group('Standing Rule #20 sealed errors and compiled API', () {
    test('all variants are closed and payload-blind', () {
      final variants = <BrainfuckError>[
        const UnmatchedBracketError(1, 2),
        const NestingLimitError(),
        const SourceTooLargeError(),
        const InvalidBudgetError(),
        const InvalidByteInputError(),
        TapeBoundsError(Uint8List.fromList(const [1])),
        StepLimitExceededError(Uint8List.fromList(const [2])),
        OutputLimitExceededError(Uint8List.fromList(const [3])),
      ];
      for (final err in variants) {
        expect(err.toString(), startsWith('$exceptionPrefix[${err.code}]: '));
        expect(_describeSealed(err), equals(err.kind.name));
      }
    });

    test('BrainfuckProgram exposes immutable commands and length', () {
      final program = BrainfuckProgram.compile('+++[.-] // comment');
      expect(program.length, equals(7));
      expect(() => program.commands.clear(), throwsUnsupportedError);
      final result = program.execute();
      expect(result.stdoutBytes, equals(Uint8List.fromList([3, 2, 1])));
      expect(result.pointer, equals(0));
      expect(result.steps, greaterThan(0));
    });
  });

  group('5-Class Security Showcase', () {
    test('1. source rune limit rejects oversized input', () {
      final oversized = ' ' * (maxSourceRunes + 1);
      expect(
        () => BrainfuckProgram.compile(oversized),
        throwsA(isA<SourceTooLargeError>()),
      );
    });

    test('2. input byte range and budget validation', () {
      expect(
        () => BrainfuckInterpreter.run(',.', input: const [-1]),
        throwsA(isA<InvalidByteInputError>()),
      );
      expect(
        () => BrainfuckInterpreter.run(',.', input: const [256]),
        throwsA(isA<InvalidByteInputError>()),
      );
      expect(
        () => BrainfuckInterpreter.run('', maxSteps: 0),
        throwsA(isA<InvalidBudgetError>()),
      );
      expect(
        () => BrainfuckInterpreter.run('', maxSteps: maxStepsLimit + 1),
        throwsA(isA<InvalidBudgetError>()),
      );
      expect(
        () => BrainfuckInterpreter.run('', maxOutputBytes: -1),
        throwsA(isA<InvalidBudgetError>()),
      );
      expect(
        () => BrainfuckInterpreter.run(
          '',
          maxOutputBytes: maxOutputBytesLimit + 1,
        ),
        throwsA(isA<InvalidBudgetError>()),
      );
    });

    test('3. off-tape pointer move allowed, cell touch traps preserving stdout',
        () {
      final safe = BrainfuckInterpreter.run('<<<>>>+.');
      expect(safe.stdoutBytes, equals(Uint8List.fromList([1])));

      try {
        BrainfuckInterpreter.run('+.<.');
        fail('Expected TapeBoundsError');
      } on TapeBoundsError catch (err) {
        final partial = err.partialStdout;
        expect(partial, equals(Uint8List.fromList([1])));
        partial[0] = 99;
        expect(err.partialStdout, equals(Uint8List.fromList([1])));
      }
    });

    test('4. zero payload reflection on compile and runtime errors', () {
      const canary = 'CANARY_BF_SECRET_3391';
      for (final action in [
        () => BrainfuckInterpreter.run('$canary]'),
        () => BrainfuckInterpreter.run(
              '+.[.]',
              maxSteps: 5,
            ),
      ]) {
        try {
          action();
          fail('Expected BrainfuckError');
        } on BrainfuckError catch (err) {
          expect(err.message.contains(canary), isFalse);
          expect(err.toString().contains(canary), isFalse);
        }
      }
    });

    test('5. fresh tape and defensive stdoutBytes copy across executions', () {
      final program = BrainfuckProgram.compile('+.');
      final r1 = program.execute();
      final copy1 = r1.stdoutBytes;
      copy1[0] = 42;
      expect(r1.stdoutBytes, equals(Uint8List.fromList([1])));

      final r2 = program.execute();
      expect(r2.stdoutBytes, equals(Uint8List.fromList([1])));
    });
  });

  group('PRNG property tests & fuzz loop', () {
    test('200-case deterministic PRNG echo/wrap property tests', () {
      final rng = Random(20270106);
      for (var i = 0; i < 200; i += 1) {
        final n = rng.nextInt(16);
        final input = [for (var j = 0; j < n; j += 1) rng.nextInt(256)];
        final res = BrainfuckInterpreter.run(',.' * n, input: input);
        expect(res.stdoutBytes, equals(Uint8List.fromList(input)));

        final incs = rng.nextInt(600);
        final wrap = BrainfuckInterpreter.run('${'+' * incs}.');
        expect(wrap.stdoutBytes, equals(Uint8List.fromList([incs & 255])));
      }
    });

    test('10,000-iteration deterministic mutation fuzz loop', () {
      final rng = Random(515151);
      const ops = <String>['>', '<', '+', '-', '.', ',', '[', ']', 'a', '\n'];
      for (var i = 0; i < 10000; i += 1) {
        final len = rng.nextInt(24);
        final sb = StringBuffer();
        for (var j = 0; j < len; j += 1) {
          sb.write(ops[rng.nextInt(ops.length)]);
        }
        try {
          BrainfuckInterpreter.run(
            sb.toString(),
            input: const [1, 2, 255],
            maxSteps: 64,
            maxOutputBytes: 16,
          );
        } on BrainfuckError catch (err) {
          expect(err.code, isNotEmpty);
        }
      }
    });
  });
}
