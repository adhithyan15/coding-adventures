package com.codingadventures.dartmouthbasicparser

enum class ErrorKind {
    NULL_INPUT,
    SOURCE_TOO_LARGE,
    INVALID_SURROGATES,
    LEXICAL_ERROR,
    TOKEN_COUNT_EXCEEDED,
    NESTING_TOO_DEEP,
    SYNTAX_ERROR,
    GRAMMAR_LOAD_FAILED,
}

sealed class DartmouthBasicParseException(
    val kind: ErrorKind,
    val code: String,
    val diagnostic: String,
) : RuntimeException("${Messages.EXCEPTION_PREFIX}[$code]: $diagnostic") {

    class NullInputException :
        DartmouthBasicParseException(ErrorKind.NULL_INPUT, Messages.CODE_NULL_INPUT, Messages.MSG_NULL_INPUT)

    class SourceTooLargeException :
        DartmouthBasicParseException(ErrorKind.SOURCE_TOO_LARGE, Messages.CODE_SOURCE_TOO_LARGE, Messages.MSG_SOURCE_TOO_LARGE)

    class InvalidSurrogatesException :
        DartmouthBasicParseException(ErrorKind.INVALID_SURROGATES, Messages.CODE_INVALID_SURROGATES, Messages.MSG_INVALID_SURROGATES)

    class LexicalErrorException :
        DartmouthBasicParseException(ErrorKind.LEXICAL_ERROR, Messages.CODE_LEXICAL_ERROR, Messages.MSG_LEXICAL_ERROR)

    class TokenCountExceededException :
        DartmouthBasicParseException(ErrorKind.TOKEN_COUNT_EXCEEDED, Messages.CODE_TOKEN_COUNT_EXCEEDED, Messages.MSG_TOKEN_COUNT_EXCEEDED)

    class NestingTooDeepException :
        DartmouthBasicParseException(ErrorKind.NESTING_TOO_DEEP, Messages.CODE_NESTING_TOO_DEEP, Messages.MSG_NESTING_TOO_DEEP)

    class SyntaxErrorException :
        DartmouthBasicParseException(ErrorKind.SYNTAX_ERROR, Messages.CODE_SYNTAX_ERROR, Messages.MSG_SYNTAX_ERROR)

    class GrammarLoadFailedException :
        DartmouthBasicParseException(ErrorKind.GRAMMAR_LOAD_FAILED, Messages.CODE_GRAMMAR_LOAD_FAILED, Messages.MSG_GRAMMAR_LOAD_FAILED)
}
