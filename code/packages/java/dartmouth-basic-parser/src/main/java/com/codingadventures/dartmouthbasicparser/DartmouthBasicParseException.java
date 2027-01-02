package com.codingadventures.dartmouthbasicparser;

public sealed class DartmouthBasicParseException extends RuntimeException
        permits DartmouthBasicParseException.NullInputException,
                DartmouthBasicParseException.SourceTooLargeException,
                DartmouthBasicParseException.InvalidSurrogatesException,
                DartmouthBasicParseException.LexicalErrorException,
                DartmouthBasicParseException.TokenCountExceededException,
                DartmouthBasicParseException.NestingTooDeepException,
                DartmouthBasicParseException.SyntaxErrorException,
                DartmouthBasicParseException.GrammarLoadFailedException {

    private static final long serialVersionUID = 1L;

    private final ErrorKind kind;
    private final String code;
    private final String diagnostic;

    protected DartmouthBasicParseException(ErrorKind kind, String code, String diagnostic) {
        super(Messages.EXCEPTION_PREFIX + "[" + code + "]: " + diagnostic);
        this.kind = kind;
        this.code = code;
        this.diagnostic = diagnostic;
    }

    public final ErrorKind getKind() {
        return kind;
    }

    public final String getCode() {
        return code;
    }

    public final String getDiagnostic() {
        return diagnostic;
    }

    public static NullInputException nullInput() {
        return new NullInputException();
    }

    public static SourceTooLargeException sourceTooLarge() {
        return new SourceTooLargeException();
    }

    public static InvalidSurrogatesException invalidSurrogates() {
        return new InvalidSurrogatesException();
    }

    public static LexicalErrorException lexicalError() {
        return new LexicalErrorException();
    }

    public static TokenCountExceededException tokenCountExceeded() {
        return new TokenCountExceededException();
    }

    public static NestingTooDeepException nestingTooDeep() {
        return new NestingTooDeepException();
    }

    public static SyntaxErrorException syntaxError() {
        return new SyntaxErrorException();
    }

    public static GrammarLoadFailedException grammarLoadFailed() {
        return new GrammarLoadFailedException();
    }

    public static final class NullInputException extends DartmouthBasicParseException {
        private static final long serialVersionUID = 1L;

        public NullInputException() {
            super(ErrorKind.NULL_INPUT, Messages.CODE_NULL_INPUT, Messages.MSG_NULL_INPUT);
        }
    }

    public static final class SourceTooLargeException extends DartmouthBasicParseException {
        private static final long serialVersionUID = 1L;

        public SourceTooLargeException() {
            super(ErrorKind.SOURCE_TOO_LARGE, Messages.CODE_SOURCE_TOO_LARGE, Messages.MSG_SOURCE_TOO_LARGE);
        }
    }

    public static final class InvalidSurrogatesException extends DartmouthBasicParseException {
        private static final long serialVersionUID = 1L;

        public InvalidSurrogatesException() {
            super(ErrorKind.INVALID_SURROGATES, Messages.CODE_INVALID_SURROGATES, Messages.MSG_INVALID_SURROGATES);
        }
    }

    public static final class LexicalErrorException extends DartmouthBasicParseException {
        private static final long serialVersionUID = 1L;

        public LexicalErrorException() {
            super(ErrorKind.LEXICAL_ERROR, Messages.CODE_LEXICAL_ERROR, Messages.MSG_LEXICAL_ERROR);
        }
    }

    public static final class TokenCountExceededException extends DartmouthBasicParseException {
        private static final long serialVersionUID = 1L;

        public TokenCountExceededException() {
            super(ErrorKind.TOKEN_COUNT_EXCEEDED, Messages.CODE_TOKEN_COUNT_EXCEEDED, Messages.MSG_TOKEN_COUNT_EXCEEDED);
        }
    }

    public static final class NestingTooDeepException extends DartmouthBasicParseException {
        private static final long serialVersionUID = 1L;

        public NestingTooDeepException() {
            super(ErrorKind.NESTING_TOO_DEEP, Messages.CODE_NESTING_TOO_DEEP, Messages.MSG_NESTING_TOO_DEEP);
        }
    }

    public static final class SyntaxErrorException extends DartmouthBasicParseException {
        private static final long serialVersionUID = 1L;

        public SyntaxErrorException() {
            super(ErrorKind.SYNTAX_ERROR, Messages.CODE_SYNTAX_ERROR, Messages.MSG_SYNTAX_ERROR);
        }
    }

    public static final class GrammarLoadFailedException extends DartmouthBasicParseException {
        private static final long serialVersionUID = 1L;

        public GrammarLoadFailedException() {
            super(ErrorKind.GRAMMAR_LOAD_FAILED, Messages.CODE_GRAMMAR_LOAD_FAILED, Messages.MSG_GRAMMAR_LOAD_FAILED);
        }
    }
}
