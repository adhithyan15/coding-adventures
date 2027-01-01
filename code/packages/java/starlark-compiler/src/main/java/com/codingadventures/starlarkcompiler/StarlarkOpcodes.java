package com.codingadventures.starlarkcompiler;

import java.util.ArrayList;
import java.util.Arrays;
import java.util.HashMap;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

/** Inert, deterministic STP01 Starlark opcode and operator lookup provider. */
public final class StarlarkOpcodes {
    private static final Op[] BYTE_TABLE = buildByteTable();
    private static final Map<String, Op> SYMBOL_TABLE = buildSymbolTable();
    private static final Map<String, Op> BINARY_OPS = buildBinaryOps();
    private static final Map<String, Op> COMPARE_OPS = buildCompareOps();
    private static final Map<String, Op> AUGMENTED_ASSIGN_OPS = buildAugmentedAssignOps();
    private static final Map<String, Op> UNARY_OPS = buildUnaryOps();

    private StarlarkOpcodes() {}

    private static Op[] buildByteTable() {
        Op[] table = new Op[Constants.EXPECTED_DECODE_COUNT];
        for (Op op : Op.values()) {
            table[op.byteValue()] = op;
        }
        return table;
    }

    private static Map<String, Op> buildSymbolTable() {
        Map<String, Op> map = new HashMap<>(Constants.EXPECTED_OPCODE_COUNT * 2);
        for (Op op : Op.values()) {
            map.put(op.symbol(), op);
        }
        return map;
    }

    private static Map<String, Op> buildBinaryOps() {
        LinkedHashMap<String, Op> map = new LinkedHashMap<>();
        map.put("+", Op.ADD);
        map.put("-", Op.SUB);
        map.put("*", Op.MUL);
        map.put("/", Op.DIV);
        map.put("//", Op.FLOOR_DIV);
        map.put("%", Op.MOD);
        map.put("**", Op.POWER);
        map.put("&", Op.BIT_AND);
        map.put("|", Op.BIT_OR);
        map.put("^", Op.BIT_XOR);
        map.put("<<", Op.L_SHIFT);
        map.put(">>", Op.R_SHIFT);
        return map;
    }

    private static Map<String, Op> buildCompareOps() {
        LinkedHashMap<String, Op> map = new LinkedHashMap<>();
        map.put("==", Op.CMP_EQ);
        map.put("!=", Op.CMP_NE);
        map.put("<", Op.CMP_LT);
        map.put(">", Op.CMP_GT);
        map.put("<=", Op.CMP_LE);
        map.put(">=", Op.CMP_GE);
        map.put("in", Op.CMP_IN);
        map.put("not in", Op.CMP_NOT_IN);
        return map;
    }

    private static Map<String, Op> buildAugmentedAssignOps() {
        LinkedHashMap<String, Op> map = new LinkedHashMap<>();
        map.put("+=", Op.ADD);
        map.put("-=", Op.SUB);
        map.put("*=", Op.MUL);
        map.put("/=", Op.DIV);
        map.put("//=", Op.FLOOR_DIV);
        map.put("%=", Op.MOD);
        map.put("**=", Op.POWER);
        map.put("&=", Op.BIT_AND);
        map.put("|=", Op.BIT_OR);
        map.put("^=", Op.BIT_XOR);
        map.put("<<=", Op.L_SHIFT);
        map.put(">>=", Op.R_SHIFT);
        return map;
    }

    private static Map<String, Op> buildUnaryOps() {
        LinkedHashMap<String, Op> map = new LinkedHashMap<>();
        map.put("-", Op.NEGATE);
        map.put("~", Op.BIT_NOT);
        return map;
    }

    public static List<Op> allOps() {
        return new ArrayList<>(Arrays.asList(Op.values()));
    }

    public static Op opFromByte(int value) {
        if (value < Constants.MIN_BYTE_VALUE || value > Constants.MAX_BYTE_VALUE) {
            return null;
        }
        return BYTE_TABLE[value];
    }

    public static Op opFromByteChecked(int value) {
        Op op = opFromByte(value);
        if (op == null) {
            throw new StarlarkOpcodeException.InvalidByteException();
        }
        return op;
    }

    public static Op opFromSymbol(String symbol) {
        if (symbol == null) {
            return null;
        }
        return SYMBOL_TABLE.get(symbol);
    }

    public static Op opFromSymbolChecked(String symbol) {
        if (symbol == null) {
            throw new StarlarkOpcodeException.InvalidInputException();
        }
        Op op = SYMBOL_TABLE.get(symbol);
        if (op == null) {
            throw new StarlarkOpcodeException.UnknownSymbolException();
        }
        return op;
    }

    public static int opByte(Op op) {
        if (op == null) {
            throw new StarlarkOpcodeException.InvalidInputException();
        }
        return op.byteValue();
    }

    public static String opSymbol(Op op) {
        if (op == null) {
            throw new StarlarkOpcodeException.InvalidInputException();
        }
        return op.symbol();
    }

    public static OpCategory opCategory(Op op) {
        if (op == null) {
            throw new StarlarkOpcodeException.InvalidInputException();
        }
        return op.category();
    }

    public static OpCategory opCategoryFromByte(int value) {
        Op op = opFromByte(value);
        return op == null ? null : op.category();
    }

    public static Map<String, Op> binaryOpMap() {
        return new LinkedHashMap<>(BINARY_OPS);
    }

    public static Map<String, Op> compareOpMap() {
        return new LinkedHashMap<>(COMPARE_OPS);
    }

    public static Map<String, Op> augmentedAssignMap() {
        return new LinkedHashMap<>(AUGMENTED_ASSIGN_OPS);
    }

    public static Map<String, Op> unaryOpMap() {
        return new LinkedHashMap<>(UNARY_OPS);
    }

    public static Op binaryOpcode(String operator) {
        return operator == null ? null : BINARY_OPS.get(operator);
    }

    public static Op binaryOpcodeChecked(String operator) {
        return checkedLookup(BINARY_OPS, operator);
    }

    public static Op compareOpcode(String operator) {
        return operator == null ? null : COMPARE_OPS.get(operator);
    }

    public static Op compareOpcodeChecked(String operator) {
        return checkedLookup(COMPARE_OPS, operator);
    }

    public static Op augmentedAssignOpcode(String operator) {
        return operator == null ? null : AUGMENTED_ASSIGN_OPS.get(operator);
    }

    public static Op augmentedAssignOpcodeChecked(String operator) {
        return checkedLookup(AUGMENTED_ASSIGN_OPS, operator);
    }

    public static Op unaryOpcode(String operator) {
        return operator == null ? null : UNARY_OPS.get(operator);
    }

    public static Op unaryOpcodeChecked(String operator) {
        return checkedLookup(UNARY_OPS, operator);
    }

    private static Op checkedLookup(Map<String, Op> table, String operator) {
        if (operator == null) {
            throw new StarlarkOpcodeException.InvalidInputException();
        }
        Op op = table.get(operator);
        if (op == null) {
            throw new StarlarkOpcodeException.UnknownOperatorException();
        }
        return op;
    }
}
