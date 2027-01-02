package com.codingadventures.brainfuck;

import java.util.Arrays;

/** Closed exception hierarchy with static payload-blind diagnostics. */
public abstract sealed class BrainfuckException extends RuntimeException
    permits BrainfuckException.UnmatchedBracketException,
        BrainfuckException.NestingLimitException,
        BrainfuckException.SourceTooLargeException,
        BrainfuckException.InvalidBudgetException,
        BrainfuckException.InvalidInputException,
        BrainfuckException.TapeBoundsException,
        BrainfuckException.StepLimitExceededException,
        BrainfuckException.OutputLimitExceededException {

    private static final long serialVersionUID = 1L;
    private final ErrorKind kind;

    protected BrainfuckException(ErrorKind kind, String message) {
        super(message);
        this.kind = kind;
    }

    public ErrorKind kind() {
        return kind;
    }

    public static final class UnmatchedBracketException extends BrainfuckException {
        private static final long serialVersionUID = 1L;
        private final int line;
        private final int column;

        public UnmatchedBracketException(int line, int column) {
            super(ErrorKind.UNMATCHED_BRACKET, Messages.UNMATCHED_BRACKET);
            this.line = line;
            this.column = column;
        }

        public int line() {
            return line;
        }

        public int column() {
            return column;
        }
    }

    public static final class NestingLimitException extends BrainfuckException {
        private static final long serialVersionUID = 1L;

        public NestingLimitException() {
            super(ErrorKind.NESTING_LIMIT, Messages.NESTING_LIMIT);
        }
    }

    public static final class SourceTooLargeException extends BrainfuckException {
        private static final long serialVersionUID = 1L;

        public SourceTooLargeException() {
            super(ErrorKind.SOURCE_TOO_LARGE, Messages.SOURCE_TOO_LARGE);
        }
    }

    public static final class InvalidBudgetException extends BrainfuckException {
        private static final long serialVersionUID = 1L;

        public InvalidBudgetException() {
            super(ErrorKind.INVALID_BUDGET, Messages.INVALID_BUDGET);
        }
    }

    public static final class InvalidInputException extends BrainfuckException {
        private static final long serialVersionUID = 1L;

        public InvalidInputException() {
            super(ErrorKind.INVALID_INPUT, Messages.INVALID_INPUT);
        }
    }

    public static final class TapeBoundsException extends BrainfuckException {
        private static final long serialVersionUID = 1L;
        private final byte[] partialStdout;

        public TapeBoundsException(byte[] partialStdout) {
            super(ErrorKind.TAPE_BOUNDS, Messages.TAPE_BOUNDS);
            this.partialStdout = partialStdout == null ? new byte[0] : Arrays.copyOf(partialStdout, partialStdout.length);
        }

        public byte[] partialStdout() {
            return Arrays.copyOf(partialStdout, partialStdout.length);
        }
    }

    public static final class StepLimitExceededException extends BrainfuckException {
        private static final long serialVersionUID = 1L;
        private final byte[] partialStdout;

        public StepLimitExceededException(byte[] partialStdout) {
            super(ErrorKind.STEP_LIMIT_EXCEEDED, Messages.STEP_LIMIT_EXCEEDED);
            this.partialStdout = partialStdout == null ? new byte[0] : Arrays.copyOf(partialStdout, partialStdout.length);
        }

        public byte[] partialStdout() {
            return Arrays.copyOf(partialStdout, partialStdout.length);
        }
    }

    public static final class OutputLimitExceededException extends BrainfuckException {
        private static final long serialVersionUID = 1L;
        private final byte[] partialStdout;

        public OutputLimitExceededException(byte[] partialStdout) {
            super(ErrorKind.OUTPUT_LIMIT_EXCEEDED, Messages.OUTPUT_LIMIT_EXCEEDED);
            this.partialStdout = partialStdout == null ? new byte[0] : Arrays.copyOf(partialStdout, partialStdout.length);
        }

        public byte[] partialStdout() {
            return Arrays.copyOf(partialStdout, partialStdout.length);
        }
    }
}
