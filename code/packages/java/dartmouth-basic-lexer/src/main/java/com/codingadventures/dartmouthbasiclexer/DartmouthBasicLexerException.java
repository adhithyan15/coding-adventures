package com.codingadventures.dartmouthbasiclexer;

public sealed class DartmouthBasicLexerException extends RuntimeException
        permits DartmouthBasicLexerException.NullInputException,
                DartmouthBasicLexerException.SourceTooLargeException,
                DartmouthBasicLexerException.InvalidSurrogatesException,
                DartmouthBasicLexerException.LexicalErrorException,
                DartmouthBasicLexerException.GrammarLoadFailedException {

    private static final long serialVersionUID = 1L;

    private final ErrorKind kind;
    private final String code;
    private final String diagnostic;

    protected DartmouthBasicLexerException(ErrorKind kind, String code, String diagnostic) {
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

    public static GrammarLoadFailedException grammarLoadFailed() {
        return new GrammarLoadFailedException();
    }

    public static final class NullInputException extends DartmouthBasicLexerException {
        private static final long serialVersionUID = 1L;

        public NullInputException() {
            super(ErrorKind.NULL_INPUT, Messages.CODE_NULL_INPUT, Messages.MSG_NULL_INPUT);
        }
    }

    public static final class SourceTooLargeException extends DartmouthBasicLexerException {
        private static final long serialVersionUID = 1L;

        public SourceTooLargeException() {
            super(ErrorKind.SOURCE_TOO_LARGE, Messages.CODE_SOURCE_TOO_LARGE, Messages.MSG_SOURCE_TOO_LARGE);
        }
    }

    public static final class InvalidSurrogatesException extends DartmouthBasicLexerException {
        private static final long serialVersionUID = 1L;

        public InvalidSurrogatesException() {
            super(ErrorKind.INVALID_SURROGATES, Messages.CODE_INVALID_SURROGATES, Messages.MSG_INVALID_SURROGATES);
        }
    }

    public static final class LexicalErrorException extends DartmouthBasicLexerException {
        private static final long serialVersionUID = 1L;

        public LexicalErrorException() {
            super(ErrorKind.LEXICAL_ERROR, Messages.CODE_LEXICAL_ERROR, Messages.MSG_LEXICAL_ERROR);
        }
    }

    public static final class GrammarLoadFailedException extends DartmouthBasicLexerException {
        private static final long serialVersionUID = 1L;

        public GrammarLoadFailedException() {
            super(ErrorKind.GRAMMAR_LOAD_FAILED, Messages.CODE_GRAMMAR_LOAD_FAILED, Messages.MSG_GRAMMAR_LOAD_FAILED);
        }
    }
}
