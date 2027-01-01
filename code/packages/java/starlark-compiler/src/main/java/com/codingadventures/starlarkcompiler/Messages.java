package com.codingadventures.starlarkcompiler;

/** Static payload-blind diagnostic messages for the Starlark opcode provider. */
public final class Messages {
    public static final String INVALID_BYTE = "Invalid or unassigned Starlark opcode byte";
    public static final String UNKNOWN_SYMBOL = "Unknown Starlark opcode symbol";
    public static final String UNKNOWN_OPERATOR = "Unknown Starlark operator";
    public static final String INVALID_INPUT = "Invalid null Starlark opcode provider input";

    private Messages() {}
}
