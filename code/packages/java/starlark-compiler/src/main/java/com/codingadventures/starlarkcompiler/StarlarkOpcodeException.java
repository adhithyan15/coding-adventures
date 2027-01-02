package com.codingadventures.starlarkcompiler;

/** Closed exception hierarchy with static payload-blind diagnostics. */
public abstract sealed class StarlarkOpcodeException extends RuntimeException
    permits StarlarkOpcodeException.InvalidByteException,
        StarlarkOpcodeException.UnknownSymbolException,
        StarlarkOpcodeException.UnknownOperatorException,
        StarlarkOpcodeException.InvalidInputException {

    private static final long serialVersionUID = 1L;
    private final ErrorKind kind;

    protected StarlarkOpcodeException(ErrorKind kind, String message) {
        super(message);
        this.kind = kind;
    }

    public ErrorKind kind() {
        return kind;
    }

    public static final class InvalidByteException extends StarlarkOpcodeException {
        private static final long serialVersionUID = 1L;

        public InvalidByteException() {
            super(ErrorKind.INVALID_BYTE, Messages.INVALID_BYTE);
        }
    }

    public static final class UnknownSymbolException extends StarlarkOpcodeException {
        private static final long serialVersionUID = 1L;

        public UnknownSymbolException() {
            super(ErrorKind.UNKNOWN_SYMBOL, Messages.UNKNOWN_SYMBOL);
        }
    }

    public static final class UnknownOperatorException extends StarlarkOpcodeException {
        private static final long serialVersionUID = 1L;

        public UnknownOperatorException() {
            super(ErrorKind.UNKNOWN_OPERATOR, Messages.UNKNOWN_OPERATOR);
        }
    }

    public static final class InvalidInputException extends StarlarkOpcodeException {
        private static final long serialVersionUID = 1L;

        public InvalidInputException() {
            super(ErrorKind.INVALID_INPUT, Messages.INVALID_INPUT);
        }
    }
}
