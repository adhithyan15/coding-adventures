package com.codingadventures.dartmouthbasicparser

object Constants {
    const val MAX_SOURCE_LENGTH: Int = 1_048_576
    const val MAX_TOKEN_COUNT: Int = 65_536
    const val MAX_NESTING_DEPTH: Int = 128

    const val HIGH_SURROGATE_START: Char = '\uD800'
    const val HIGH_SURROGATE_END: Char = '\uDBFF'
    const val LOW_SURROGATE_START: Char = '\uDC00'
    const val LOW_SURROGATE_END: Char = '\uDFFF'

    const val TOKEN_TYPE_LPAREN: String = "LPAREN"
    const val TOKEN_TYPE_RPAREN: String = "RPAREN"
    const val TOKEN_TYPE_CARET: String = "CARET"
    const val TOKEN_TYPE_MINUS: String = "MINUS"
    const val TOKEN_TYPE_NUMBER: String = "NUMBER"
    const val TOKEN_TYPE_STRING: String = "STRING"
    const val TOKEN_TYPE_NAME: String = "NAME"
    const val TOKEN_TYPE_BUILTIN_FN: String = "BUILTIN_FN"
    const val TOKEN_TYPE_USER_FN: String = "USER_FN"
    const val TOKEN_TYPE_NEWLINE: String = "NEWLINE"
    const val TOKEN_TYPE_EOF: String = "EOF"

    val EXPR_ATOM_TOKEN_TYPES: Set<String> = setOf(
        TOKEN_TYPE_NUMBER,
        TOKEN_TYPE_STRING,
        TOKEN_TYPE_NAME,
        TOKEN_TYPE_BUILTIN_FN,
        TOKEN_TYPE_USER_FN,
    )

    const val GRAMMAR_RESOURCE: String = "dartmouth_basic.grammar"
    const val GRAMMAR_SHA256: String =
        "3aad87ff0db83b348f0d5f85176ea2478aef06e81327d72d66ce44fc4303f1b4"
}
