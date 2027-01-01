import 'dart:typed_data';

import 'constants.dart';
import 'errors.dart';
import 'program.dart';

Uint8List _validateAndCopyInput(List<int> input) {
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

void _validateBudgets(int maxSteps, int maxOutputBytes) {
  if (maxSteps < minBudget ||
      maxSteps > maxStepsLimit ||
      maxOutputBytes < minOutputBudget ||
      maxOutputBytes > maxOutputBytesLimit) {
    throw const InvalidBudgetError();
  }
}

void _requireInBounds(int pointer, BytesBuilder out) {
  if (pointer < initialPointer || pointer >= tapeSize) {
    throw TapeBoundsError(out.toBytes());
  }
}

BrainfuckResult executeCompiled(
  List<int> commands,
  List<int> jumps, {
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

  while (ip < commands.length) {
    if (steps >= maxSteps) {
      throw StepLimitExceededError(out.toBytes());
    }
    steps += stepIncrement;

    final cmd = commands[ip];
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
        ip = jumps[ip];
      }
    } else {
      _requireInBounds(pointer, out);
      if (tape[pointer] != minByteValue) {
        ip = jumps[ip];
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

abstract final class BrainfuckInterpreter {
  static BrainfuckResult run(
    String source, {
    List<int> input = const <int>[],
    int maxSteps = defaultMaxSteps,
    int maxOutputBytes = defaultMaxOutputBytes,
  }) =>
      BrainfuckProgram.compile(source).execute(
        input: input,
        maxSteps: maxSteps,
        maxOutputBytes: maxOutputBytes,
      );
}
