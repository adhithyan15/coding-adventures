package com.codingadventures.dartmouthbasiclexer

enum class ErrorKind {
    NULL_INPUT,
    SOURCE_TOO_LARGE,
    INVALID_SURROGATES,
    LEXICAL_ERROR,
    GRAMMAR_LOAD_FAILED,
}

sealed class DartmouthBasicLexerException(
    val kind: ErrorKind,
    val code: String,
    val diagnostic: String,
) : RuntimeException("${Messages.EXCEPTION_PREFIX}[$code]: $diagnostic") {

    class NullInputException :
        DartmouthBasicLexerException(ErrorKind.NULL_INPUT, Messages.CODE_NULL_INPUT, Messages.MSG_NULL_INPUT)

    class SourceTooLargeException :
        DartmouthBasicLexerException(ErrorKind.SOURCE_TOO_LARGE, Messages.CODE_SOURCE_TOO_LARGE, Messages.MSG_SOURCE_TOO_LARGE)

    class InvalidSurrogatesException :
        DartmouthBasicLexerException(ErrorKind.INVALID_SURROGATES, Messages.CODE_INVALID_SURROGATES, Messages.MSG_INVALID_SURROGATES)

    class LexicalErrorException :
        DartmouthBasicLexerException(ErrorKind.LEXICAL_ERROR, Messages.CODE_LEXICAL_ERROR, Messages.MSG_LEXICAL_ERROR)

    class GrammarLoadFailedException :
        DartmouthBasicLexerException(ErrorKind.GRAMMAR_LOAD_FAILED, Messages.CODE_GRAMMAR_LOAD_FAILED, Messages.MSG_GRAMMAR_LOAD_FAILED)
}
