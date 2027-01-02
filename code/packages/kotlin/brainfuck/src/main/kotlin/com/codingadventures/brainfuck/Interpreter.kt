package com.codingadventures.brainfuck

import java.io.ByteArrayOutputStream
import java.util.ArrayDeque

/** Immutable execution result with defensively copied stdout bytes. */
class BrainfuckResult(
    stdout: ByteArray?,
    val pointer: Int,
    val steps: Int,
) {
    private val bytes: ByteArray = stdout?.copyOf() ?: ByteArray(0)

    fun stdoutBytes(): ByteArray = bytes.copyOf()
}

/** Compiled Brainfuck program with strictly private encapsulated jump tables. */
class BrainfuckProgram private constructor(
    private val commands: IntArray,
    private val jumps: IntArray,
) {
    val length: Int
        get() = commands.size

    fun commands(): IntArray = commands.copyOf()

    fun execute(
        input: ByteArray? = ByteArray(0),
        maxSteps: Int = Constants.DEFAULT_MAX_STEPS,
        maxOutputBytes: Int = Constants.DEFAULT_MAX_OUTPUT_BYTES,
    ): BrainfuckResult {
        if (maxSteps < Constants.MIN_BUDGET ||
            maxSteps > Constants.MAX_STEPS_LIMIT ||
            maxOutputBytes < Constants.MIN_OUTPUT_BUDGET ||
            maxOutputBytes > Constants.MAX_OUTPUT_BYTES_LIMIT
        ) {
            throw BrainfuckException.InvalidBudgetException()
        }
        if (input == null) {
            throw BrainfuckException.InvalidInputException()
        }
        val inputBytes = input.copyOf()
        val tape = ByteArray(Constants.TAPE_SIZE)
        val out = ByteArrayOutputStream()

        var ip = Constants.INITIAL_INDEX
        var pointer = Constants.INITIAL_POINTER
        var inputIndex = Constants.INITIAL_INDEX
        var steps = Constants.INITIAL_STEPS

        while (ip < commands.size) {
            if (steps >= maxSteps) {
                throw BrainfuckException.StepLimitExceededException(out.toByteArray())
            }
            steps += Constants.STEP_INCREMENT

            when (commands[ip]) {
                Constants.CMD_RIGHT -> pointer += Constants.STEP_INCREMENT
                Constants.CMD_LEFT -> pointer -= Constants.STEP_INCREMENT
                Constants.CMD_INC -> {
                    requireInBounds(pointer, out)
                    tape[pointer] = ((tape[pointer].toInt() and Constants.CELL_MASK) + Constants.STEP_INCREMENT).toByte()
                }
                Constants.CMD_DEC -> {
                    requireInBounds(pointer, out)
                    tape[pointer] = ((tape[pointer].toInt() and Constants.CELL_MASK) - Constants.STEP_INCREMENT).toByte()
                }
                Constants.CMD_OUT -> {
                    requireInBounds(pointer, out)
                    if (out.size() >= maxOutputBytes) {
                        throw BrainfuckException.OutputLimitExceededException(out.toByteArray())
                    }
                    out.write(tape[pointer].toInt() and Constants.CELL_MASK)
                }
                Constants.CMD_IN -> {
                    requireInBounds(pointer, out)
                    if (inputIndex < inputBytes.size) {
                        tape[pointer] = inputBytes[inputIndex]
                        inputIndex += Constants.STEP_INCREMENT
                    } else {
                        tape[pointer] = Constants.EOF_BYTE_VALUE.toByte()
                    }
                }
                Constants.CMD_OPEN -> {
                    requireInBounds(pointer, out)
                    if ((tape[pointer].toInt() and Constants.CELL_MASK) == 0) {
                        ip = jumps[ip]
                    }
                }
                else -> {
                    requireInBounds(pointer, out)
                    if ((tape[pointer].toInt() and Constants.CELL_MASK) != 0) {
                        ip = jumps[ip]
                    }
                }
            }
            ip += Constants.STEP_INCREMENT
        }

        return BrainfuckResult(out.toByteArray(), pointer, steps)
    }

    companion object {
        fun compile(source: String?): BrainfuckProgram {
            if (source == null) {
                throw BrainfuckException.InvalidInputException()
            }
            val capacity = minOf(source.length, Constants.MAX_SOURCE_RUNES)
            val cmdBuf = IntArray(capacity)
            val jumpBuf = IntArray(capacity)
            var cmdLen = Constants.INITIAL_INDEX
            val stack = ArrayDeque<Int>()

            var line = Constants.INITIAL_LINE
            var column = Constants.INITIAL_COLUMN
            var runeCount = Constants.INITIAL_INDEX

            var i = Constants.INITIAL_INDEX
            val strLen = source.length
            while (i < strLen) {
                val cp = source.codePointAt(i)
                i += Character.charCount(cp)
                runeCount += Constants.STEP_INCREMENT
                if (runeCount > Constants.MAX_SOURCE_RUNES) {
                    throw BrainfuckException.SourceTooLargeException()
                }

                when {
                    cp == Constants.CMD_OPEN -> {
                        if (stack.size >= Constants.MAX_LOOP_NESTING) {
                            throw BrainfuckException.NestingLimitException()
                        }
                        stack.push(cmdLen)
                        cmdBuf[cmdLen] = cp
                        jumpBuf[cmdLen] = Constants.NO_JUMP_TARGET
                        cmdLen += Constants.STEP_INCREMENT
                    }
                    cp == Constants.CMD_CLOSE -> {
                        if (stack.isEmpty()) {
                            throw BrainfuckException.UnmatchedBracketException(line, column)
                        }
                        val openIndex = stack.pop()
                        jumpBuf[openIndex] = cmdLen
                        cmdBuf[cmdLen] = cp
                        jumpBuf[cmdLen] = openIndex
                        cmdLen += Constants.STEP_INCREMENT
                    }
                    isSimpleCommand(cp) -> {
                        cmdBuf[cmdLen] = cp
                        jumpBuf[cmdLen] = Constants.NO_JUMP_TARGET
                        cmdLen += Constants.STEP_INCREMENT
                    }
                }

                if (cp == Constants.NEWLINE_RUNE) {
                    line += Constants.STEP_INCREMENT
                    column = Constants.INITIAL_COLUMN
                } else {
                    column += Constants.STEP_INCREMENT
                }
            }

            if (stack.isNotEmpty()) {
                throw BrainfuckException.UnmatchedBracketException(line, column)
            }

            return BrainfuckProgram(cmdBuf.copyOf(cmdLen), jumpBuf.copyOf(cmdLen))
        }

        private fun isSimpleCommand(cp: Int): Boolean =
            cp == Constants.CMD_RIGHT ||
                cp == Constants.CMD_LEFT ||
                cp == Constants.CMD_INC ||
                cp == Constants.CMD_DEC ||
                cp == Constants.CMD_OUT ||
                cp == Constants.CMD_IN

        private fun requireInBounds(pointer: Int, out: ByteArrayOutputStream) {
            if (pointer < Constants.INITIAL_POINTER || pointer >= Constants.TAPE_SIZE) {
                throw BrainfuckException.TapeBoundsException(out.toByteArray())
            }
        }
    }
}

/** Convenience facade compiling and executing a Brainfuck program in one call. */
object BrainfuckInterpreter {
    fun run(
        source: String?,
        input: ByteArray? = ByteArray(0),
        maxSteps: Int = Constants.DEFAULT_MAX_STEPS,
        maxOutputBytes: Int = Constants.DEFAULT_MAX_OUTPUT_BYTES,
    ): BrainfuckResult = BrainfuckProgram.compile(source).execute(input, maxSteps, maxOutputBytes)
}
