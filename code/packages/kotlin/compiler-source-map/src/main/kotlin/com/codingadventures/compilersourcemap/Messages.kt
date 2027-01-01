package com.codingadventures.compilersourcemap

/** Static payload-blind diagnostic messages for compiler-source-map. */
object Messages {
    const val INVALID_POSITION: String = "Invalid source position"
    const val INVALID_IDENTIFIER: String = "Invalid compiler source-map identifier"
    const val INVALID_SPAN: String = "Invalid machine-code span"
    const val INVALID_PASS_NAME: String = "Invalid optimizer pass name"
    const val CONFLICTING_MAPPING: String = "Conflicting IR-to-IR mapping and deletion"
    const val BUDGET_EXCEEDED: String = "Compiler source-map budget exceeded"
}
