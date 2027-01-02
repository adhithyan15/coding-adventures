package com.codingadventures.starlarkcompiler

/** Static payload-blind diagnostic messages for the Starlark opcode provider. */
object Messages {
    const val INVALID_BYTE: String = "Invalid or unassigned Starlark opcode byte"
    const val UNKNOWN_SYMBOL: String = "Unknown Starlark opcode symbol"
    const val UNKNOWN_OPERATOR: String = "Unknown Starlark operator"
    const val INVALID_INPUT: String = "Invalid null Starlark opcode provider input"
}
