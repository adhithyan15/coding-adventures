package com.codingadventures.brainfuck;

/** Convenience facade compiling and executing a Brainfuck program in one call. */
public final class BrainfuckInterpreter {
    private BrainfuckInterpreter() {}

    public static BrainfuckResult run(String source) {
        return run(source, new byte[0], Constants.DEFAULT_MAX_STEPS, Constants.DEFAULT_MAX_OUTPUT_BYTES);
    }

    public static BrainfuckResult run(String source, byte[] input) {
        return run(source, input, Constants.DEFAULT_MAX_STEPS, Constants.DEFAULT_MAX_OUTPUT_BYTES);
    }

    public static BrainfuckResult run(String source, byte[] input, int maxSteps, int maxOutputBytes) {
        return BrainfuckProgram.compile(source).execute(input, maxSteps, maxOutputBytes);
    }
}
