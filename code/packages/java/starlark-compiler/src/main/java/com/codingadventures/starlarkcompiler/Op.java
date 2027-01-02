package com.codingadventures.starlarkcompiler;

/** The 61 canonical STP01 Starlark bytecode opcodes. */
public enum Op {
    LOAD_CONST(0x01, "LoadConst", OpCategory.STACK),
    POP(0x02, "Pop", OpCategory.STACK),
    DUP(0x03, "Dup", OpCategory.STACK),
    LOAD_NONE(0x04, "LoadNone", OpCategory.STACK),
    LOAD_TRUE(0x05, "LoadTrue", OpCategory.STACK),
    LOAD_FALSE(0x06, "LoadFalse", OpCategory.STACK),

    STORE_NAME(0x10, "StoreName", OpCategory.VARIABLE),
    LOAD_NAME(0x11, "LoadName", OpCategory.VARIABLE),
    STORE_LOCAL(0x12, "StoreLocal", OpCategory.VARIABLE),
    LOAD_LOCAL(0x13, "LoadLocal", OpCategory.VARIABLE),
    STORE_CLOSURE(0x14, "StoreClosure", OpCategory.VARIABLE),
    LOAD_CLOSURE(0x15, "LoadClosure", OpCategory.VARIABLE),

    ADD(0x20, "Add", OpCategory.ARITHMETIC),
    SUB(0x21, "Sub", OpCategory.ARITHMETIC),
    MUL(0x22, "Mul", OpCategory.ARITHMETIC),
    DIV(0x23, "Div", OpCategory.ARITHMETIC),
    FLOOR_DIV(0x24, "FloorDiv", OpCategory.ARITHMETIC),
    MOD(0x25, "Mod", OpCategory.ARITHMETIC),
    POWER(0x26, "Power", OpCategory.ARITHMETIC),
    NEGATE(0x27, "Negate", OpCategory.ARITHMETIC),
    BIT_AND(0x28, "BitAnd", OpCategory.ARITHMETIC),
    BIT_OR(0x29, "BitOr", OpCategory.ARITHMETIC),
    BIT_XOR(0x2A, "BitXor", OpCategory.ARITHMETIC),
    BIT_NOT(0x2B, "BitNot", OpCategory.ARITHMETIC),
    L_SHIFT(0x2C, "LShift", OpCategory.ARITHMETIC),
    R_SHIFT(0x2D, "RShift", OpCategory.ARITHMETIC),

    CMP_EQ(0x30, "CmpEq", OpCategory.COMPARISON),
    CMP_NE(0x31, "CmpNe", OpCategory.COMPARISON),
    CMP_LT(0x32, "CmpLt", OpCategory.COMPARISON),
    CMP_GT(0x33, "CmpGt", OpCategory.COMPARISON),
    CMP_LE(0x34, "CmpLe", OpCategory.COMPARISON),
    CMP_GE(0x35, "CmpGe", OpCategory.COMPARISON),
    CMP_IN(0x36, "CmpIn", OpCategory.COMPARISON),
    CMP_NOT_IN(0x37, "CmpNotIn", OpCategory.COMPARISON),
    NOT(0x38, "Not", OpCategory.COMPARISON),

    JUMP(0x40, "Jump", OpCategory.CONTROL_FLOW),
    JUMP_IF_FALSE(0x41, "JumpIfFalse", OpCategory.CONTROL_FLOW),
    JUMP_IF_TRUE(0x42, "JumpIfTrue", OpCategory.CONTROL_FLOW),
    JUMP_IF_FALSE_OR_POP(0x43, "JumpIfFalseOrPop", OpCategory.CONTROL_FLOW),
    JUMP_IF_TRUE_OR_POP(0x44, "JumpIfTrueOrPop", OpCategory.CONTROL_FLOW),

    MAKE_FUNCTION(0x50, "MakeFunction", OpCategory.FUNCTION),
    CALL_FUNCTION(0x51, "CallFunction", OpCategory.FUNCTION),
    CALL_FUNCTION_KW(0x52, "CallFunctionKw", OpCategory.FUNCTION),
    RETURN(0x53, "Return", OpCategory.FUNCTION),

    BUILD_LIST(0x60, "BuildList", OpCategory.COLLECTION),
    BUILD_DICT(0x61, "BuildDict", OpCategory.COLLECTION),
    BUILD_TUPLE(0x62, "BuildTuple", OpCategory.COLLECTION),
    LIST_APPEND(0x63, "ListAppend", OpCategory.COLLECTION),
    DICT_SET(0x64, "DictSet", OpCategory.COLLECTION),

    LOAD_SUBSCRIPT(0x70, "LoadSubscript", OpCategory.SUBSCRIPT_ATTRIBUTE),
    STORE_SUBSCRIPT(0x71, "StoreSubscript", OpCategory.SUBSCRIPT_ATTRIBUTE),
    LOAD_ATTR(0x72, "LoadAttr", OpCategory.SUBSCRIPT_ATTRIBUTE),
    STORE_ATTR(0x73, "StoreAttr", OpCategory.SUBSCRIPT_ATTRIBUTE),
    LOAD_SLICE(0x74, "LoadSlice", OpCategory.SUBSCRIPT_ATTRIBUTE),

    GET_ITER(0x80, "GetIter", OpCategory.ITERATION),
    FOR_ITER(0x81, "ForIter", OpCategory.ITERATION),
    UNPACK_SEQUENCE(0x82, "UnpackSequence", OpCategory.ITERATION),

    LOAD_MODULE(0x90, "LoadModule", OpCategory.MODULE),
    IMPORT_FROM(0x91, "ImportFrom", OpCategory.MODULE),

    PRINT(0xA0, "Print", OpCategory.IO),

    HALT(0xFF, "Halt", OpCategory.VM_CONTROL);

    private final int byteValue;
    private final String symbol;
    private final OpCategory category;

    Op(int byteValue, String symbol, OpCategory category) {
        this.byteValue = byteValue;
        this.symbol = symbol;
        this.category = category;
    }

    public int byteValue() {
        return byteValue;
    }

    public String symbol() {
        return symbol;
    }

    public OpCategory category() {
        return category;
    }

    @Override
    public String toString() {
        return symbol;
    }
}
