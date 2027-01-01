package com.codingadventures.starlarkcompiler

/** The 12 high-nibble semantic categories for STP01 Starlark opcodes. */
enum class OpCategory(
    val id: String,
    val nibble: Int,
) {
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

    override fun toString(): String = id
}

/** The 61 canonical STP01 Starlark bytecode opcodes. */
enum class Op(
    val byteValue: Int,
    val symbol: String,
    val category: OpCategory,
) {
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

    override fun toString(): String = symbol
}

/** Inert, deterministic STP01 Starlark opcode and operator lookup provider. */
object StarlarkOpcodes {
    private val byteTable: Array<Op?> =
        Array<Op?>(Constants.EXPECTED_DECODE_COUNT) { null }.also { table ->
            for (op in Op.entries) {
                table[op.byteValue] = op
            }
        }

    private val symbolTable: Map<String, Op> = Op.entries.associateBy { it.symbol }

    private val binaryOps: Map<String, Op> =
        linkedMapOf(
            "+" to Op.ADD,
            "-" to Op.SUB,
            "*" to Op.MUL,
            "/" to Op.DIV,
            "//" to Op.FLOOR_DIV,
            "%" to Op.MOD,
            "**" to Op.POWER,
            "&" to Op.BIT_AND,
            "|" to Op.BIT_OR,
            "^" to Op.BIT_XOR,
            "<<" to Op.L_SHIFT,
            ">>" to Op.R_SHIFT,
        )

    private val compareOps: Map<String, Op> =
        linkedMapOf(
            "==" to Op.CMP_EQ,
            "!=" to Op.CMP_NE,
            "<" to Op.CMP_LT,
            ">" to Op.CMP_GT,
            "<=" to Op.CMP_LE,
            ">=" to Op.CMP_GE,
            "in" to Op.CMP_IN,
            "not in" to Op.CMP_NOT_IN,
        )

    private val augmentedAssignOps: Map<String, Op> =
        linkedMapOf(
            "+=" to Op.ADD,
            "-=" to Op.SUB,
            "*=" to Op.MUL,
            "/=" to Op.DIV,
            "//=" to Op.FLOOR_DIV,
            "%=" to Op.MOD,
            "**=" to Op.POWER,
            "&=" to Op.BIT_AND,
            "|=" to Op.BIT_OR,
            "^=" to Op.BIT_XOR,
            "<<=" to Op.L_SHIFT,
            ">>=" to Op.R_SHIFT,
        )

    private val unaryOps: Map<String, Op> =
        linkedMapOf(
            "-" to Op.NEGATE,
            "~" to Op.BIT_NOT,
        )

    fun allOps(): MutableList<Op> = Op.entries.toMutableList()

    fun opFromByte(value: Int): Op? =
        if (value < Constants.MIN_BYTE_VALUE || value > Constants.MAX_BYTE_VALUE) {
            null
        } else {
            byteTable[value]
        }

    fun opFromByteChecked(value: Int): Op =
        opFromByte(value) ?: throw StarlarkOpcodeException.InvalidByteException()

    fun opFromSymbol(symbol: String?): Op? = symbol?.let { symbolTable[it] }

    fun opFromSymbolChecked(symbol: String?): Op {
        if (symbol == null) throw StarlarkOpcodeException.InvalidInputException()
        return symbolTable[symbol] ?: throw StarlarkOpcodeException.UnknownSymbolException()
    }

    fun opByte(op: Op?): Int = op?.byteValue ?: throw StarlarkOpcodeException.InvalidInputException()

    fun opSymbol(op: Op?): String = op?.symbol ?: throw StarlarkOpcodeException.InvalidInputException()

    fun opCategory(op: Op?): OpCategory = op?.category ?: throw StarlarkOpcodeException.InvalidInputException()

    fun opCategoryFromByte(value: Int): OpCategory? = opFromByte(value)?.category

    fun binaryOpMap(): MutableMap<String, Op> = LinkedHashMap(binaryOps)

    fun compareOpMap(): MutableMap<String, Op> = LinkedHashMap(compareOps)

    fun augmentedAssignMap(): MutableMap<String, Op> = LinkedHashMap(augmentedAssignOps)

    fun unaryOpMap(): MutableMap<String, Op> = LinkedHashMap(unaryOps)

    fun binaryOpcode(operator: String?): Op? = operator?.let { binaryOps[it] }

    fun binaryOpcodeChecked(operator: String?): Op = checkedLookup(binaryOps, operator)

    fun compareOpcode(operator: String?): Op? = operator?.let { compareOps[it] }

    fun compareOpcodeChecked(operator: String?): Op = checkedLookup(compareOps, operator)

    fun augmentedAssignOpcode(operator: String?): Op? = operator?.let { augmentedAssignOps[it] }

    fun augmentedAssignOpcodeChecked(operator: String?): Op = checkedLookup(augmentedAssignOps, operator)

    fun unaryOpcode(operator: String?): Op? = operator?.let { unaryOps[it] }

    fun unaryOpcodeChecked(operator: String?): Op = checkedLookup(unaryOps, operator)

    private fun checkedLookup(table: Map<String, Op>, operator: String?): Op {
        if (operator == null) throw StarlarkOpcodeException.InvalidInputException()
        return table[operator] ?: throw StarlarkOpcodeException.UnknownOperatorException()
    }
}
