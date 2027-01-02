package com.codingadventures.dartmouthbasicparser

object Messages {
    const val EXCEPTION_PREFIX: String = "DartmouthBasicParseException"

    const val CODE_NULL_INPUT: String = "DBP-001"
    const val CODE_SOURCE_TOO_LARGE: String = "DBP-002"
    const val CODE_INVALID_SURROGATES: String = "DBP-003"
    const val CODE_LEXICAL_ERROR: String = "DBP-004"
    const val CODE_TOKEN_COUNT_EXCEEDED: String = "DBP-005"
    const val CODE_NESTING_TOO_DEEP: String = "DBP-006"
    const val CODE_SYNTAX_ERROR: String = "DBP-007"
    const val CODE_GRAMMAR_LOAD_FAILED: String = "DBP-008"

    const val MSG_NULL_INPUT: String = "Input must not be null."
    const val MSG_SOURCE_TOO_LARGE: String = "Source length exceeds maximum allowed limit."
    const val MSG_INVALID_SURROGATES: String = "Source contains unpaired UTF-16 surrogates."
    const val MSG_LEXICAL_ERROR: String = "Source contains unrecognized lexical input."
    const val MSG_TOKEN_COUNT_EXCEEDED: String = "Token count exceeds maximum allowed limit."
    const val MSG_NESTING_TOO_DEEP: String = "Expression nesting depth exceeds maximum allowed limit."
    const val MSG_SYNTAX_ERROR: String = "Input does not conform to Dartmouth BASIC syntax."
    const val MSG_GRAMMAR_LOAD_FAILED: String = "Failed to load bundled Dartmouth BASIC parser grammar."
}
