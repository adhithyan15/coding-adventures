package com.codingadventures.starlarkcompiler;

/** Closed error-kind taxonomy for the Starlark opcode provider. */
public enum ErrorKind {
    INVALID_BYTE("invalidByte"),
    UNKNOWN_SYMBOL("unknownSymbol"),
    UNKNOWN_OPERATOR("unknownOperator"),
    INVALID_INPUT("invalidInput");

    private final String wireName;

    ErrorKind(String wireName) {
        this.wireName = wireName;
    }

    public String wireName() {
        return wireName;
    }
}
