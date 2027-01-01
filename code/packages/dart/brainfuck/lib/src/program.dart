import 'dart:typed_data';

import 'constants.dart';
import 'errors.dart';
import 'interpreter.dart';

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
  }) =>
      executeCompiled(
        _commands,
        _jumps,
        input: input,
        maxSteps: maxSteps,
        maxOutputBytes: maxOutputBytes,
      );

  static bool _isSimpleCommand(int rune) =>
      rune == cmdRight ||
      rune == cmdLeft ||
      rune == cmdInc ||
      rune == cmdDec ||
      rune == cmdOut ||
      rune == cmdIn;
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
