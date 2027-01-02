package com.codingadventures.starlarkcompiler

/** Closed error-kind taxonomy for the Starlark opcode provider. */
enum class ErrorKind(val wireName: String) {
    INVALID_BYTE("invalidByte"),
    UNKNOWN_SYMBOL("unknownSymbol"),
    UNKNOWN_OPERATOR("unknownOperator"),
    INVALID_INPUT("invalidInput"),
}

/** Closed exception hierarchy with static payload-blind diagnostics. */
sealed class StarlarkOpcodeException(
    val kind: ErrorKind,
    message: String,
) : RuntimeException(message) {
    class InvalidByteException :
        StarlarkOpcodeException(ErrorKind.INVALID_BYTE, Messages.INVALID_BYTE) {
        private companion object {
            const val serialVersionUID: Long = 1L
        }
    }

    class UnknownSymbolException :
        StarlarkOpcodeException(ErrorKind.UNKNOWN_SYMBOL, Messages.UNKNOWN_SYMBOL) {
        private companion object {
            const val serialVersionUID: Long = 1L
        }
    }

    class UnknownOperatorException :
        StarlarkOpcodeException(ErrorKind.UNKNOWN_OPERATOR, Messages.UNKNOWN_OPERATOR) {
        private companion object {
            const val serialVersionUID: Long = 1L
        }
    }

    class InvalidInputException :
        StarlarkOpcodeException(ErrorKind.INVALID_INPUT, Messages.INVALID_INPUT) {
        private companion object {
            const val serialVersionUID: Long = 1L
        }
    }
}
