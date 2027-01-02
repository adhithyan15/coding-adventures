import 'dart:typed_data';

import 'constants.dart';
import 'errors.dart';

final class BrainfuckProgram {
  BrainfuckProgram._(this._commands, this._jumps);

  final List<int> _commands;
  final List<int> _jumps;

  List<int> get commands => List<int>.unmodifiable(_commands);

  int get length => _commands.length;

  static BrainfuckProgram compile(String source) {
    final commands = <int>[];
    final jumps = <int>[];
    final stack = <int>[];

    var line = initialLine;
    var column = initialColumn;
    var runeCount = initialIndex;

    for (final rune in source.runes) {
      runeCount += stepIncrement;
      if (runeCount > maxSourceRunes) {
        throw const SourceTooLargeError();
      }

      if (rune == cmdOpen) {
        if (stack.length >= maxLoopNesting) {
          throw const NestingLimitError();
        }
        stack.add(commands.length);
        commands.add(rune);
        jumps.add(noJumpTarget);
      } else if (rune == cmdClose) {
        if (stack.isEmpty) {
          throw UnmatchedBracketError(line, column);
        }
        final openIndex = stack.removeLast();
        final closeIndex = commands.length;
        jumps[openIndex] = closeIndex;
        commands.add(rune);
        jumps.add(openIndex);
      } else if (_isSimpleCommand(rune)) {
        commands.add(rune);
        jumps.add(noJumpTarget);
      }

      if (rune == newlineRune) {
        line += stepIncrement;
        column = initialColumn;
      } else {
        column += stepIncrement;
      }
    }

    if (stack.isNotEmpty) {
      throw UnmatchedBracketError(line, column);
    }

    return BrainfuckProgram._(
      List<int>.unmodifiable(commands),
      List<int>.unmodifiable(jumps),
    );
  }

  BrainfuckResult execute({
    List<int> input = const <int>[],
    int maxSteps = defaultMaxSteps,
    int maxOutputBytes = defaultMaxOutputBytes,
  }) {
    _validateBudgets(maxSteps, maxOutputBytes);
    final inputBytes = _validateAndCopyInput(input);
    final tape = Uint8List(tapeSize);
    final out = BytesBuilder(copy: false);

    var ip = initialIndex;
    var pointer = initialPointer;
    var inputIndex = initialIndex;
    var steps = initialSteps;
    var outputCount = initialIndex;

    while (ip < _commands.length) {
      if (steps >= maxSteps) {
        throw StepLimitExceededError(out.toBytes());
      }
      steps += stepIncrement;

      final cmd = _commands[ip];
      if (cmd == cmdRight) {
        pointer += stepIncrement;
      } else if (cmd == cmdLeft) {
        pointer -= stepIncrement;
      } else if (cmd == cmdInc) {
        _requireInBounds(pointer, out);
        tape[pointer] = (tape[pointer] + stepIncrement) & cellMask;
      } else if (cmd == cmdDec) {
        _requireInBounds(pointer, out);
        tape[pointer] = (tape[pointer] - stepIncrement) & cellMask;
      } else if (cmd == cmdOut) {
        _requireInBounds(pointer, out);
        if (outputCount >= maxOutputBytes) {
          throw OutputLimitExceededError(out.toBytes());
        }
        out.addByte(tape[pointer]);
        outputCount += stepIncrement;
      } else if (cmd == cmdIn) {
        _requireInBounds(pointer, out);
        if (inputIndex < inputBytes.length) {
          tape[pointer] = inputBytes[inputIndex];
          inputIndex += stepIncrement;
        } else {
          tape[pointer] = eofByteValue;
        }
      } else if (cmd == cmdOpen) {
        _requireInBounds(pointer, out);
        if (tape[pointer] == minByteValue) {
          ip = _jumps[ip];
        }
      } else {
        _requireInBounds(pointer, out);
        if (tape[pointer] != minByteValue) {
          ip = _jumps[ip];
        }
      }

      ip += stepIncrement;
    }

    return BrainfuckResult(
      stdoutBytes: out.toBytes(),
      pointer: pointer,
      steps: steps,
    );
  }

  static bool _isSimpleCommand(int rune) =>
      rune == cmdRight ||
      rune == cmdLeft ||
      rune == cmdInc ||
      rune == cmdDec ||
      rune == cmdOut ||
      rune == cmdIn;

  static Uint8List _validateAndCopyInput(List<int> input) {
    final copied = Uint8List(input.length);
    for (var i = initialIndex; i < input.length; i += stepIncrement) {
      final byte = input[i];
      if (byte < minByteValue || byte > maxByteValue) {
        throw const InvalidByteInputError();
      }
      copied[i] = byte;
    }
    return copied;
  }

  static void _validateBudgets(int maxSteps, int maxOutputBytes) {
    if (maxSteps < minBudget ||
        maxSteps > maxStepsLimit ||
        maxOutputBytes < minOutputBudget ||
        maxOutputBytes > maxOutputBytesLimit) {
      throw const InvalidBudgetError();
    }
  }

  static void _requireInBounds(int pointer, BytesBuilder out) {
    if (pointer < initialPointer || pointer >= tapeSize) {
      throw TapeBoundsError(out.toBytes());
    }
  }
}

final class BrainfuckResult {
  BrainfuckResult({
    required Uint8List stdoutBytes,
    required this.pointer,
    required this.steps,
  }) : _stdoutBytes = Uint8List.fromList(stdoutBytes);

  final Uint8List _stdoutBytes;
  final int pointer;
  final int steps;

  Uint8List get stdoutBytes => Uint8List.fromList(_stdoutBytes);
}
