package com.codingadventures.brainfuck;

import java.util.Arrays;

/** Immutable execution result with defensively copied stdout bytes. */
public final class BrainfuckResult {
    private final byte[] stdout;
    private final int pointer;
    private final int steps;

    public BrainfuckResult(byte[] stdout, int pointer, int steps) {
        this.stdout = stdout == null ? new byte[0] : Arrays.copyOf(stdout, stdout.length);
        this.pointer = pointer;
        this.steps = steps;
    }

    public byte[] stdoutBytes() {
        return Arrays.copyOf(stdout, stdout.length);
    }

    public int pointer() {
        return pointer;
    }

    public int steps() {
        return steps;
    }
}
