package com.codingadventures.brainfuck;

import java.io.ByteArrayOutputStream;
import java.util.ArrayDeque;
import java.util.Arrays;
import java.util.Deque;

/** Compiled Brainfuck program with strictly private encapsulated jump tables. */
public final class BrainfuckProgram {
    private final int[] commands;
    private final int[] jumps;

    private BrainfuckProgram(int[] commands, int[] jumps) {
        this.commands = commands;
        this.jumps = jumps;
    }

    public int[] commands() {
        return Arrays.copyOf(commands, commands.length);
    }

    public int length() {
        return commands.length;
    }

    public static BrainfuckProgram compile(String source) {
        if (source == null) {
            throw new BrainfuckException.InvalidInputException();
        }
        int capacity = Math.min(source.length(), Constants.MAX_SOURCE_RUNES);
        int[] cmdBuf = new int[capacity];
        int[] jumpBuf = new int[capacity];
        int cmdLen = Constants.INITIAL_INDEX;
        Deque<Integer> stack = new ArrayDeque<>();

        int line = Constants.INITIAL_LINE;
        int column = Constants.INITIAL_COLUMN;
        int runeCount = Constants.INITIAL_INDEX;

        int i = Constants.INITIAL_INDEX;
        int strLen = source.length();
        while (i < strLen) {
            int cp = source.codePointAt(i);
            i += Character.charCount(cp);
            runeCount += Constants.STEP_INCREMENT;
            if (runeCount > Constants.MAX_SOURCE_RUNES) {
                throw new BrainfuckException.SourceTooLargeException();
            }

            if (cp == Constants.CMD_OPEN) {
                if (stack.size() >= Constants.MAX_LOOP_NESTING) {
                    throw new BrainfuckException.NestingLimitException();
                }
                stack.push(cmdLen);
                cmdBuf[cmdLen] = cp;
                jumpBuf[cmdLen] = Constants.NO_JUMP_TARGET;
                cmdLen += Constants.STEP_INCREMENT;
            } else if (cp == Constants.CMD_CLOSE) {
                if (stack.isEmpty()) {
                    throw new BrainfuckException.UnmatchedBracketException(line, column);
                }
                int openIndex = stack.pop();
                int closeIndex = cmdLen;
                jumpBuf[openIndex] = closeIndex;
                cmdBuf[cmdLen] = cp;
                jumpBuf[cmdLen] = openIndex;
                cmdLen += Constants.STEP_INCREMENT;
            } else if (isSimpleCommand(cp)) {
                cmdBuf[cmdLen] = cp;
                jumpBuf[cmdLen] = Constants.NO_JUMP_TARGET;
                cmdLen += Constants.STEP_INCREMENT;
            }

            if (cp == Constants.NEWLINE_RUNE) {
                line += Constants.STEP_INCREMENT;
                column = Constants.INITIAL_COLUMN;
            } else {
                column += Constants.STEP_INCREMENT;
            }
        }

        if (!stack.isEmpty()) {
            throw new BrainfuckException.UnmatchedBracketException(line, column);
        }

        return new BrainfuckProgram(Arrays.copyOf(cmdBuf, cmdLen), Arrays.copyOf(jumpBuf, cmdLen));
    }

    public BrainfuckResult execute() {
        return execute(new byte[0], Constants.DEFAULT_MAX_STEPS, Constants.DEFAULT_MAX_OUTPUT_BYTES);
    }

    public BrainfuckResult execute(byte[] input, int maxSteps, int maxOutputBytes) {
        if (maxSteps < Constants.MIN_BUDGET || maxSteps > Constants.MAX_STEPS_LIMIT
                || maxOutputBytes < Constants.MIN_OUTPUT_BUDGET
                || maxOutputBytes > Constants.MAX_OUTPUT_BYTES_LIMIT) {
            throw new BrainfuckException.InvalidBudgetException();
        }
        if (input == null) {
            throw new BrainfuckException.InvalidInputException();
        }
        byte[] inputBytes = Arrays.copyOf(input, input.length);
        byte[] tape = new byte[Constants.TAPE_SIZE];
        ByteArrayOutputStream out = new ByteArrayOutputStream();

        int ip = Constants.INITIAL_INDEX;
        int pointer = Constants.INITIAL_POINTER;
        int inputIndex = Constants.INITIAL_INDEX;
        int steps = Constants.INITIAL_STEPS;

        while (ip < commands.length) {
            if (steps >= maxSteps) {
                throw new BrainfuckException.StepLimitExceededException(out.toByteArray());
            }
            steps += Constants.STEP_INCREMENT;

            int cmd = commands[ip];
            if (cmd == Constants.CMD_RIGHT) {
                pointer += Constants.STEP_INCREMENT;
            } else if (cmd == Constants.CMD_LEFT) {
                pointer -= Constants.STEP_INCREMENT;
            } else if (cmd == Constants.CMD_INC) {
                requireInBounds(pointer, out);
                tape[pointer] = (byte) ((tape[pointer] & Constants.CELL_MASK) + Constants.STEP_INCREMENT);
            } else if (cmd == Constants.CMD_DEC) {
                requireInBounds(pointer, out);
                tape[pointer] = (byte) ((tape[pointer] & Constants.CELL_MASK) - Constants.STEP_INCREMENT);
            } else if (cmd == Constants.CMD_OUT) {
                requireInBounds(pointer, out);
                if (out.size() >= maxOutputBytes) {
                    throw new BrainfuckException.OutputLimitExceededException(out.toByteArray());
                }
                out.write(tape[pointer] & Constants.CELL_MASK);
            } else if (cmd == Constants.CMD_IN) {
                requireInBounds(pointer, out);
                if (inputIndex < inputBytes.length) {
                    tape[pointer] = inputBytes[inputIndex];
                    inputIndex += Constants.STEP_INCREMENT;
                } else {
                    tape[pointer] = (byte) Constants.EOF_BYTE_VALUE;
                }
            } else if (cmd == Constants.CMD_OPEN) {
                requireInBounds(pointer, out);
                if ((tape[pointer] & Constants.CELL_MASK) == 0) {
                    ip = jumps[ip];
                }
            } else {
                requireInBounds(pointer, out);
                if ((tape[pointer] & Constants.CELL_MASK) != 0) {
                    ip = jumps[ip];
                }
            }
            ip += Constants.STEP_INCREMENT;
        }

        return new BrainfuckResult(out.toByteArray(), pointer, steps);
    }

    private static boolean isSimpleCommand(int cp) {
        return cp == Constants.CMD_RIGHT
                || cp == Constants.CMD_LEFT
                || cp == Constants.CMD_INC
                || cp == Constants.CMD_DEC
                || cp == Constants.CMD_OUT
                || cp == Constants.CMD_IN;
    }

    private static void requireInBounds(int pointer, ByteArrayOutputStream out) {
        if (pointer < Constants.INITIAL_POINTER || pointer >= Constants.TAPE_SIZE) {
            throw new BrainfuckException.TapeBoundsException(out.toByteArray());
        }
    }
}
