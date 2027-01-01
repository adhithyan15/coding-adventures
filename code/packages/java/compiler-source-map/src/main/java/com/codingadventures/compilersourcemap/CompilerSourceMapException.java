package com.codingadventures.compilersourcemap;

/** Closed exception hierarchy with static payload-blind diagnostics. */
public abstract sealed class CompilerSourceMapException extends RuntimeException
    permits CompilerSourceMapException.InvalidPositionException,
        CompilerSourceMapException.InvalidIdentifierException,
        CompilerSourceMapException.InvalidSpanException,
        CompilerSourceMapException.InvalidPassNameException,
        CompilerSourceMapException.ConflictingMappingException,
        CompilerSourceMapException.BudgetExceededException {

    private static final long serialVersionUID = 1L;
    private final ErrorKind kind;

    protected CompilerSourceMapException(ErrorKind kind, String message) {
        super(message);
        this.kind = kind;
    }

    public ErrorKind kind() {
        return kind;
    }

    public static final class InvalidPositionException extends CompilerSourceMapException {
        private static final long serialVersionUID = 1L;

        public InvalidPositionException() {
            super(ErrorKind.INVALID_POSITION, Messages.INVALID_POSITION);
        }
    }

    public static final class InvalidIdentifierException extends CompilerSourceMapException {
        private static final long serialVersionUID = 1L;

        public InvalidIdentifierException() {
            super(ErrorKind.INVALID_IDENTIFIER, Messages.INVALID_IDENTIFIER);
        }
    }

    public static final class InvalidSpanException extends CompilerSourceMapException {
        private static final long serialVersionUID = 1L;

        public InvalidSpanException() {
            super(ErrorKind.INVALID_SPAN, Messages.INVALID_SPAN);
        }
    }

    public static final class InvalidPassNameException extends CompilerSourceMapException {
        private static final long serialVersionUID = 1L;

        public InvalidPassNameException() {
            super(ErrorKind.INVALID_PASS_NAME, Messages.INVALID_PASS_NAME);
        }
    }

    public static final class ConflictingMappingException extends CompilerSourceMapException {
        private static final long serialVersionUID = 1L;

        public ConflictingMappingException() {
            super(ErrorKind.CONFLICTING_MAPPING, Messages.CONFLICTING_MAPPING);
        }
    }

    public static final class BudgetExceededException extends CompilerSourceMapException {
        private static final long serialVersionUID = 1L;

        public BudgetExceededException() {
            super(ErrorKind.BUDGET_EXCEEDED, Messages.BUDGET_EXCEEDED);
        }
    }
}
