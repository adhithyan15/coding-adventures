package com.codingadventures.dartmouthbasiclexer

object Messages {
    const val EXCEPTION_PREFIX: String = "DartmouthBasicLexerException"

    const val CODE_NULL_INPUT: String = "DBL-001"
    const val CODE_SOURCE_TOO_LARGE: String = "DBL-002"
    const val CODE_INVALID_SURROGATES: String = "DBL-003"
    const val CODE_LEXICAL_ERROR: String = "DBL-004"
    const val CODE_GRAMMAR_LOAD_FAILED: String = "DBL-005"

    const val MSG_NULL_INPUT: String = "Input must not be null."
    const val MSG_SOURCE_TOO_LARGE: String = "Source length exceeds maximum allowed limit."
    const val MSG_INVALID_SURROGATES: String = "Source contains unpaired UTF-16 surrogates."
    const val MSG_LEXICAL_ERROR: String = "Source contains unrecognized lexical input."
    const val MSG_GRAMMAR_LOAD_FAILED: String = "Failed to load bundled Dartmouth BASIC token grammar."
}
