package com.codingadventures.compilersourcemap;

/** Static payload-blind diagnostic messages for compiler-source-map. */
public final class Messages {
    public static final String INVALID_POSITION = "Invalid source position";
    public static final String INVALID_IDENTIFIER = "Invalid compiler source-map identifier";
    public static final String INVALID_SPAN = "Invalid machine-code span";
    public static final String INVALID_PASS_NAME = "Invalid optimizer pass name";
    public static final String CONFLICTING_MAPPING = "Conflicting IR-to-IR mapping and deletion";
    public static final String BUDGET_EXCEEDED = "Compiler source-map budget exceeded";

    private Messages() {}
}
