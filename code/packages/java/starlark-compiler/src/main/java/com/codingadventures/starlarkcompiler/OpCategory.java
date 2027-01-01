package com.codingadventures.starlarkcompiler;

/** The 12 high-nibble semantic categories for STP01 Starlark opcodes. */
public enum OpCategory {
    STACK("stack", 0x0),
    VARIABLE("variable", 0x1),
    ARITHMETIC("arithmetic", 0x2),
    COMPARISON("comparison", 0x3),
    CONTROL_FLOW("control_flow", 0x4),
    FUNCTION("function", 0x5),
    COLLECTION("collection", 0x6),
    SUBSCRIPT_ATTRIBUTE("subscript_attribute", 0x7),
    ITERATION("iteration", 0x8),
    MODULE("module", 0x9),
    IO("io", 0xA),
    VM_CONTROL("vm_control", 0xF);

    private final String id;
    private final int nibble;

    OpCategory(String id, int nibble) {
        this.id = id;
        this.nibble = nibble;
    }

    public String id() {
        return id;
    }

    public int nibble() {
        return nibble;
    }

    @Override
    public String toString() {
        return id;
    }
}
