/// Brainfuck on the GenericVM: the source-to-bytecode translator, the
/// tape-machine executor with its own dispatch loop, and the
/// source-to-result one-shot.
library;

import 'dart:convert';

import 'package:coding_adventures_virtual_machine/virtual_machine.dart';

// ─── Section 1: opcodes ───────────────────────────────────────────────

/// Move the data pointer one cell to the right.
const int opRight = 0x01;

/// Move the data pointer one cell to the left.
const int opLeft = 0x02;

/// Increment the byte at the data pointer (wrapping at 255 -> 0).
const int opInc = 0x03;

/// Decrement the byte at the data pointer (wrapping at 0 -> 255).
const int opDec = 0x04;

/// Output the byte at the data pointer as an ASCII character.
const int opOutput = 0x05;

/// Read one byte of input into the cell at the data pointer.
const int opInput = 0x06;

/// If the current cell is zero, jump past the matching `]`.
const int opLoopStart = 0x07;

/// If the current cell is non-zero, jump back to the matching `[`.
const int opLoopEnd = 0x08;

/// Stop execution.
const int opHalt = 0xFF;

/// The standard Brainfuck tape size: 30,000 cells.
const int tapeSize = 30000;

// ─── Section 2: translator (source -> bytecode) ───────────────────────

/// Translates Brainfuck source code into a [CodeObject].
///
/// Non-instruction characters are silently ignored (comments). Loop
/// brackets are paired with a stack: each `LOOP_START` jumps past its
/// `LOOP_END`, each `LOOP_END` jumps back. A `HALT` is appended.
///
/// Throws a [FormatException] with the reference's exact message when
/// brackets are unmatched.
CodeObject translate(String source) {
  final instructions = <Instruction>[];
  final bracketStack = <int>[];
  // Map from instruction index -> its matching instruction index.
  final bracketMap = <int, int>{};

  for (final rune in source.runes) {
    int? opcode;
    switch (rune) {
      case 0x3E: // >
        opcode = opRight;
      case 0x3C: // <
        opcode = opLeft;
      case 0x2B: // +
        opcode = opInc;
      case 0x2D: // -
        opcode = opDec;
      case 0x2E: // .
        opcode = opOutput;
      case 0x2C: // ,
        opcode = opInput;
      case 0x5B: // [
        bracketStack.add(instructions.length);
        opcode = opLoopStart;
      case 0x5D: // ]
        if (bracketStack.isEmpty) {
          throw const FormatException(
              "Unmatched ']' — found a closing bracket without a matching '['");
        }
        final startIdx = bracketStack.removeLast();
        final endIdx = instructions.length;
        bracketMap[startIdx] = endIdx + 1; // LOOP_START jumps past LOOP_END
        bracketMap[endIdx] = startIdx; // LOOP_END jumps back to LOOP_START
        opcode = opLoopEnd;
      default:
        break; // All other characters are comments.
    }
    if (opcode != null) {
      // Loop operands are filled in below.
      instructions.add(Instruction(opcode: opcode));
    }
  }

  if (bracketStack.isNotEmpty) {
    throw FormatException(
        "Unmatched '[' — found ${bracketStack.length} opening bracket(s) without matching ']'");
  }

  // Second pass: fill in the jump targets for loop instructions.
  for (final entry in bracketMap.entries) {
    instructions[entry.key] = Instruction(
      opcode: instructions[entry.key].opcode,
      operand: IndexOperand(entry.value),
    );
  }

  // Append a HALT instruction to stop execution cleanly.
  instructions.add(const Instruction(opcode: opHalt));

  return CodeObject(instructions: instructions, constants: [], names: []);
}

// ─── Section 3: BrainfuckVM ───────────────────────────────────────────

/// A virtual machine specialized for executing Brainfuck bytecode.
///
/// Like the reference, this implements its own execution loop with a
/// `switch` on opcodes (the tape, data pointer, and input buffer live
/// here, next to the wrapped [GenericVM] that carries pc/halted/output
/// state) rather than dispatching through the generic handler table.
class BrainfuckVM {
  /// Creates a new VM whose `,` instructions read from [inputData].
  BrainfuckVM(String inputData)
      : vm = GenericVM(),
        tape = List<int>.filled(tapeSize, 0),
        dp = 0,
        inputBuffer = utf8.encode(inputData),
        inputPos = 0;

  /// The underlying GenericVM, used for pc/halted/output state.
  final GenericVM vm;

  /// The tape: 30,000 byte cells, all initialized to zero.
  final List<int> tape;

  /// The data pointer: index into the tape.
  int dp;

  /// Pre-loaded input bytes (from the input string).
  final List<int> inputBuffer;

  /// Current position in the input buffer.
  int inputPos;

  /// Executes [code] (produced by [translate]) to completion,
  /// returning one trace per executed instruction.
  List<VMTrace> execute(CodeObject code) {
    final traces = <VMTrace>[];
    while (!vm.halted && vm.pc < code.instructions.length) {
      traces.add(_step(code));
    }
    return traces;
  }

  /// Executes a single instruction, returning its trace.
  VMTrace _step(CodeObject code) {
    final pcBefore = vm.pc;
    final stackBefore = List<Value>.of(vm.stack);

    if (vm.pc < 0 || vm.pc >= code.instructions.length) {
      throw InvalidOpcodeError('PC ${vm.pc} out of bounds');
    }
    final instr = code.instructions[vm.pc];
    String? outputStr;
    var jumped = false;

    final String description;
    switch (instr.opcode) {
      case opRight:
        dp = (dp + 1) % tapeSize;
        description = 'RIGHT: dp is now $dp';
      case opLeft:
        if (dp == 0) {
          dp = tapeSize - 1;
        } else {
          dp -= 1;
        }
        description = 'LEFT: dp is now $dp';
      case opInc:
        tape[dp] = (tape[dp] + 1) & 0xFF;
        description = 'INC: tape[$dp] is now ${tape[dp]}';
      case opDec:
        tape[dp] = (tape[dp] - 1) & 0xFF;
        description = 'DEC: tape[$dp] is now ${tape[dp]}';
      case opOutput:
        final byte = tape[dp];
        final s = String.fromCharCode(byte);
        vm.output.add(s);
        outputStr = s;
        description = "OUTPUT: '$s' ($byte)";
      case opInput:
        final int byte;
        if (inputPos < inputBuffer.length) {
          byte = inputBuffer[inputPos];
          inputPos += 1;
        } else {
          byte = 0; // EOF
        }
        tape[dp] = byte;
        description =
            "INPUT: tape[$dp] = $byte ('${String.fromCharCode(byte)}')";
      case opLoopStart:
        if (tape[dp] == 0) {
          final operand = instr.operand;
          if (operand is! IndexOperand) {
            throw const InvalidOperandError(
                'LOOP_START requires a jump target');
          }
          vm.pc = operand.index;
          jumped = true;
          description = 'LOOP_START: cell is 0, jumping to ${operand.index}';
        } else {
          description = 'LOOP_START: cell is ${tape[dp]}, entering loop';
        }
      case opLoopEnd:
        if (tape[dp] != 0) {
          final operand = instr.operand;
          if (operand is! IndexOperand) {
            throw const InvalidOperandError('LOOP_END requires a jump target');
          }
          vm.pc = operand.index;
          jumped = true;
          description = 'LOOP_END: cell is ${tape[dp]}, '
              'jumping back to ${operand.index}';
        } else {
          description = 'LOOP_END: cell is 0, exiting loop';
        }
      case opHalt:
        vm.halted = true;
        description = 'HALT';
      default:
        throw InvalidOpcodeError(
            'Unknown Brainfuck opcode: 0x${instr.opcode.toRadixString(16).toUpperCase().padLeft(2, '0')}');
    }

    // Advance PC if we didn't jump.
    if (!jumped) {
      vm.pc += 1;
    }

    return VMTrace(
      pc: pcBefore,
      instruction: instr,
      stackBefore: stackBefore,
      stackAfter: List<Value>.of(vm.stack),
      variables: Map<String, Value>.of(vm.variables),
      output: outputStr,
      description: description,
    );
  }
}

// ─── Section 4: high-level API ────────────────────────────────────────

/// The result of executing a Brainfuck program.
final class BrainfuckResult {
  const BrainfuckResult({
    required this.output,
    required this.tape,
    required this.dp,
    required this.traces,
    required this.steps,
  });

  /// The concatenated output from all `.` instructions.
  final String output;

  /// The final state of the tape.
  final List<int> tape;

  /// The final data pointer position.
  final int dp;

  /// Execution traces (one per instruction executed).
  final List<VMTrace> traces;

  /// Total number of instructions executed.
  final int steps;
}

/// Executes a Brainfuck program from source code: translates, then runs.
///
/// Throws [FormatException] when brackets are unmatched (the
/// reference's `translate` error strings, verbatim) and propagates
/// [VMError] execution failures unwrapped (the reference folds them
/// into `"Execution error: {e}"`; Dart lanes keep the structured
/// error).
BrainfuckResult executeBrainfuck(String source, String inputData) {
  // Step 1: Translate source to bytecode.
  final code = translate(source);

  // Step 2: Create a VM with the input data.
  final bfVm = BrainfuckVM(inputData);

  // Step 3: Execute the bytecode.
  final traces = bfVm.execute(code);

  // Step 4: Collect results.
  return BrainfuckResult(
    output: bfVm.vm.output.join(),
    tape: bfVm.tape,
    dp: bfVm.dp,
    traces: traces,
    steps: traces.length,
  );
}
