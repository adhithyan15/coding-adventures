package com.codingadventures.dartmouthbasiclexer

object Constants {
    const val MAX_SOURCE_LENGTH: Int = 1_048_576

    const val HIGH_SURROGATE_START: Char = '\uD800'
    const val HIGH_SURROGATE_END: Char = '\uDBFF'
    const val LOW_SURROGATE_START: Char = '\uDC00'
    const val LOW_SURROGATE_END: Char = '\uDFFF'

    const val TOKEN_TYPE_NAME: String = "NAME"
    const val TOKEN_TYPE_NUMBER: String = "NUMBER"
    const val TOKEN_TYPE_LINE_NUM: String = "LINE_NUM"
    const val TOKEN_TYPE_NEWLINE: String = "NEWLINE"
    const val TOKEN_TYPE_KEYWORD: String = "KEYWORD"
    const val TOKEN_TYPE_UNKNOWN: String = "UNKNOWN"
    const val KEYWORD_REM: String = "REM"

    const val TOKENS_RESOURCE: String = "dartmouth_basic.tokens"
    const val TOKENS_SHA256: String =
        "a6a22f56ab55330cb39febf2559142a40e4e3bb0d697c67a2ab419c5bf633779"
}
