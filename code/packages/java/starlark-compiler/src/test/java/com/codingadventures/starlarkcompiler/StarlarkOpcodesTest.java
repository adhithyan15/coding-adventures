package com.codingadventures.starlarkcompiler;

import com.codingadventures.testbootstrap.corpusjson.StrictJson;
import com.codingadventures.testbootstrap.l0.FailureIds;
import com.codingadventures.testbootstrap.l0.L0Runner;
import com.codingadventures.testbootstrap.l0.Suite;
import com.codingadventures.testbootstrap.l0.Verdict;
import com.codingadventures.testbootstrap.prng.SplitMix64;
import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.List;
import java.util.Map;

/** Executes the full STP01 starlark-opcode-provider-v1 corpus, security showcase, PBT, and fuzz tests. */
public final class StarlarkOpcodesTest {
    private static final Path CORPUS_PATH =
            Path.of("../../../specs/fixtures/starlark-opcode-provider-v1/cases.json");
    private static final int PBT_CASES = 200;
    private static final int FUZZ_ITERS = 10_000;

    private StarlarkOpcodesTest() {}

    public static void main(String[] args) {
        Suite suite = new Suite();
        suite.add("corpus/starlark-opcode-provider-v1", ctx -> runCorpus());
        suite.add("security/null-and-checked-errors", ctx -> runNullAndCheckedTests());
        suite.add("security/fresh-map-ownership", ctx -> runFreshMapTests());
        suite.add("security/high-nibble-and-holes", ctx -> runNibbleAndHoleTests());
        suite.add("security/error-messages-blind", ctx -> runErrorMessageTests());
        suite.add("pbt/splitmix64-200", ctx -> runPropertyTests());
        suite.add("fuzz/splitmix64-10000", ctx -> runFuzzLoop());
        System.exit(L0Runner.runMain(suite, args));
    }

    private static int nextBound(SplitMix64 rng, int n) {
        return (int) rng.bounded(n);
    }

    @SuppressWarnings("unchecked")
    private static Map<String, Object> asMap(Object obj) {
        return (Map<String, Object>) obj;
    }

    @SuppressWarnings("unchecked")
    private static List<Object> asList(Object obj) {
        return (List<Object>) obj;
    }

    private static int asInt(Object obj) {
        return Integer.parseInt(((StrictJson.JsonNumber) obj).text());
    }

    private static String asString(Object obj) {
        return (String) obj;
    }

    private static Verdict runCorpus() {
        byte[] bytes;
        try {
            bytes = Files.readAllBytes(CORPUS_PATH);
        } catch (IOException ex) {
            return Verdict.fail(FailureIds.CORPUS_MALFORMED, "failed to read corpus");
        }
        Map<String, Object> doc = asMap(StrictJson.parse(bytes));
        if (asInt(doc.get("schema_version")) != Constants.SCHEMA_VERSION
                || !Constants.PROFILE_ID.equals(asString(doc.get("profile")))) {
            return Verdict.fail(FailureIds.CORPUS_MALFORMED, "unexpected schema/profile");
        }

        List<Object> opcodes = asList(doc.get("opcodes"));
        if (opcodes.size() != Constants.EXPECTED_OPCODE_COUNT
                || StarlarkOpcodes.allOps().size() != Constants.EXPECTED_OPCODE_COUNT) {
            return Verdict.fail(FailureIds.NOT_DEEP_EQUAL, "opcode count mismatch");
        }
        for (Object raw : opcodes) {
            Map<String, Object> m = asMap(raw);
            int b = asInt(m.get("byte"));
            String sym = asString(m.get("symbol"));
            String cat = asString(m.get("category"));
            Op op = StarlarkOpcodes.opFromByteChecked(b);
            if (!sym.equals(StarlarkOpcodes.opSymbol(op))
                    || StarlarkOpcodes.opByte(op) != b
                    || !cat.equals(StarlarkOpcodes.opCategory(op).id())
                    || !cat.equals(op.category().toString())
                    || !sym.equals(op.toString())
                    || StarlarkOpcodes.opFromSymbolChecked(sym) != op
                    || StarlarkOpcodes.opFromSymbol(sym) != op) {
                return Verdict.fail(FailureIds.NOT_DEEP_EQUAL, "opcode mismatch for " + sym);
            }
        }

        List<Object> decode = asList(doc.get("decode"));
        if (decode.size() != Constants.EXPECTED_DECODE_COUNT) {
            return Verdict.fail(FailureIds.CORPUS_MALFORMED, "decode count mismatch");
        }
        int holes = 0;
        for (Object raw : decode) {
            Map<String, Object> m = asMap(raw);
            int b = asInt(m.get("byte"));
            Op op = StarlarkOpcodes.opFromByte(b);
            OpCategory cat = StarlarkOpcodes.opCategoryFromByte(b);
            if (m.get("symbol") == null) {
                if (op != null || cat != null) {
                    return Verdict.fail(FailureIds.NOT_DEEP_EQUAL, "expected hole at " + b);
                }
                holes += 1;
            } else {
                if (op == null || cat == null
                        || !asString(m.get("symbol")).equals(op.symbol())
                        || !asString(m.get("category")).equals(cat.id())) {
                    return Verdict.fail(FailureIds.NOT_DEEP_EQUAL, "decode mismatch at " + b);
                }
            }
        }
        if (holes != Constants.EXPECTED_HOLE_COUNT) {
            return Verdict.fail(FailureIds.NOT_DEEP_EQUAL, "hole count mismatch");
        }

        Map<String, Object> operators = asMap(doc.get("operators"));
        int totalOps = 0;
        totalOps += checkGroup(asList(operators.get("binary")), "binary", Constants.EXPECTED_BINARY_COUNT);
        totalOps += checkGroup(asList(operators.get("compare")), "compare", Constants.EXPECTED_COMPARE_COUNT);
        totalOps += checkGroup(asList(operators.get("augmented_assign")), "augmented_assign",
                Constants.EXPECTED_AUGMENTED_ASSIGN_COUNT);
        totalOps += checkGroup(asList(operators.get("unary")), "unary", Constants.EXPECTED_UNARY_COUNT);
        if (totalOps != Constants.EXPECTED_OPERATOR_COUNT) {
            return Verdict.fail(FailureIds.NOT_DEEP_EQUAL, "operator mapping mismatch");
        }

        List<Object> unknowns = asList(doc.get("unknown_lookups"));
        if (unknowns.size() != Constants.EXPECTED_UNKNOWN_LOOKUP_COUNT) {
            return Verdict.fail(FailureIds.CORPUS_MALFORMED, "unknown lookup count mismatch");
        }
        for (Object raw : unknowns) {
            Map<String, Object> m = asMap(raw);
            String group = asString(m.get("group"));
            String opr = asString(m.get("operator"));
            if (lookupNullable(group, opr) != null) {
                return Verdict.fail(FailureIds.NOT_DEEP_EQUAL, "expected null for unknown op");
            }
            try {
                lookupChecked(group, opr);
                return Verdict.fail(FailureIds.NO_ERROR, "expected UnknownOperatorException");
            } catch (StarlarkOpcodeException.UnknownOperatorException expected) {
                // ok
            }
        }
        return Verdict.pass();
    }

    private static int checkGroup(List<Object> entries, String group, int expectedCount) {
        if (entries.size() != expectedCount) {
            return -1;
        }
        for (Object raw : entries) {
            Map<String, Object> m = asMap(raw);
            String opr = asString(m.get("operator"));
            String sym = asString(m.get("symbol"));
            Op op = lookupChecked(group, opr);
            if (lookupNullable(group, opr) != op || !sym.equals(op.symbol())) {
                return -1;
            }
        }
        return entries.size();
    }

    private static Op lookupNullable(String group, String opr) {
        return switch (group) {
            case "binary" -> StarlarkOpcodes.binaryOpcode(opr);
            case "compare" -> StarlarkOpcodes.compareOpcode(opr);
            case "augmented_assign" -> StarlarkOpcodes.augmentedAssignOpcode(opr);
            case "unary" -> StarlarkOpcodes.unaryOpcode(opr);
            default -> throw new IllegalStateException("unknown group: " + group);
        };
    }

    private static Op lookupChecked(String group, String opr) {
        return switch (group) {
            case "binary" -> StarlarkOpcodes.binaryOpcodeChecked(opr);
            case "compare" -> StarlarkOpcodes.compareOpcodeChecked(opr);
            case "augmented_assign" -> StarlarkOpcodes.augmentedAssignOpcodeChecked(opr);
            case "unary" -> StarlarkOpcodes.unaryOpcodeChecked(opr);
            default -> throw new IllegalStateException("unknown group: " + group);
        };
    }

    private static Verdict assertThrowsKind(String label, ErrorKind expected, Runnable action) {
        try {
            action.run();
        } catch (StarlarkOpcodeException ex) {
            return ex.kind() == expected
                    ? Verdict.pass()
                    : Verdict.fail(FailureIds.WRONG_ERROR, label + " wrong error kind");
        }
        return Verdict.fail(FailureIds.NO_ERROR, label + " did not throw");
    }

    private static Verdict runNullAndCheckedTests() {
        if (StarlarkOpcodes.opFromByte(-1) != null
                || StarlarkOpcodes.opFromByte(Constants.MAX_BYTE_VALUE + 1) != null
                || StarlarkOpcodes.opFromSymbol(null) != null
                || StarlarkOpcodes.opFromSymbol("NoSuchOp") != null
                || StarlarkOpcodes.binaryOpcode(null) != null
                || StarlarkOpcodes.compareOpcode(null) != null
                || StarlarkOpcodes.augmentedAssignOpcode(null) != null
                || StarlarkOpcodes.unaryOpcode(null) != null) {
            return Verdict.fail(FailureIds.NOT_DEEP_EQUAL, "nullable lookup should return null");
        }
        List<Verdict> checks = List.of(
                assertThrowsKind("invalid byte low", ErrorKind.INVALID_BYTE, () -> StarlarkOpcodes.opFromByteChecked(-1)),
                assertThrowsKind("invalid byte hole", ErrorKind.INVALID_BYTE, () -> StarlarkOpcodes.opFromByteChecked(0x00)),
                assertThrowsKind("null sym", ErrorKind.INVALID_INPUT, () -> StarlarkOpcodes.opFromSymbolChecked(null)),
                assertThrowsKind("unknown sym", ErrorKind.UNKNOWN_SYMBOL, () -> StarlarkOpcodes.opFromSymbolChecked("Nope")),
                assertThrowsKind("null opByte", ErrorKind.INVALID_INPUT, () -> StarlarkOpcodes.opByte(null)),
                assertThrowsKind("null opSymbol", ErrorKind.INVALID_INPUT, () -> StarlarkOpcodes.opSymbol(null)),
                assertThrowsKind("null opCategory", ErrorKind.INVALID_INPUT, () -> StarlarkOpcodes.opCategory(null)),
                assertThrowsKind("null bin op", ErrorKind.INVALID_INPUT, () -> StarlarkOpcodes.binaryOpcodeChecked(null)));
        for (Verdict v : checks) {
            if (!v.isPass()) {
                return v;
            }
        }
        return Verdict.pass();
    }

    private static Verdict runFreshMapTests() {
        List<Op> ops1 = StarlarkOpcodes.allOps();
        ops1.clear();
        if (StarlarkOpcodes.allOps().size() != Constants.EXPECTED_OPCODE_COUNT) {
            return Verdict.fail(FailureIds.NOT_DEEP_EQUAL, "allOps not fresh");
        }
        Map<String, Op> bin = StarlarkOpcodes.binaryOpMap();
        bin.put("FAKE", Op.HALT);
        if (StarlarkOpcodes.binaryOpMap().size() != Constants.EXPECTED_BINARY_COUNT) {
            return Verdict.fail(FailureIds.NOT_DEEP_EQUAL, "binaryOpMap not fresh");
        }
        Map<String, Op> cmp = StarlarkOpcodes.compareOpMap();
        cmp.clear();
        if (StarlarkOpcodes.compareOpMap().size() != Constants.EXPECTED_COMPARE_COUNT) {
            return Verdict.fail(FailureIds.NOT_DEEP_EQUAL, "compareOpMap not fresh");
        }
        Map<String, Op> aug = StarlarkOpcodes.augmentedAssignMap();
        aug.clear();
        if (StarlarkOpcodes.augmentedAssignMap().size() != Constants.EXPECTED_AUGMENTED_ASSIGN_COUNT) {
            return Verdict.fail(FailureIds.NOT_DEEP_EQUAL, "augmentedAssignMap not fresh");
        }
        Map<String, Op> un = StarlarkOpcodes.unaryOpMap();
        un.clear();
        if (StarlarkOpcodes.unaryOpMap().size() != Constants.EXPECTED_UNARY_COUNT) {
            return Verdict.fail(FailureIds.NOT_DEEP_EQUAL, "unaryOpMap not fresh");
        }
        return Verdict.pass();
    }

    private static Verdict runNibbleAndHoleTests() {
        if (OpCategory.values().length != Constants.EXPECTED_CATEGORY_COUNT) {
            return Verdict.fail(FailureIds.NOT_DEEP_EQUAL, "category count mismatch");
        }
        for (Op op : StarlarkOpcodes.allOps()) {
            int highNibble = (op.byteValue() >> Constants.HIGH_NIBBLE_SHIFT) & 0xF;
            if (highNibble != op.category().nibble()) {
                return Verdict.fail(FailureIds.NOT_DEEP_EQUAL, "high nibble mismatch for " + op.symbol());
            }
        }
        return Verdict.pass();
    }

    private static Verdict runErrorMessageTests() {
        String secret = "SECRET_OP_SYMBOL_999";
        List<StarlarkOpcodeException> all = List.of(
                new StarlarkOpcodeException.InvalidByteException(),
                new StarlarkOpcodeException.UnknownSymbolException(),
                new StarlarkOpcodeException.UnknownOperatorException(),
                new StarlarkOpcodeException.InvalidInputException());
        for (StarlarkOpcodeException ex : all) {
            if (ex.getMessage() == null || ex.getMessage().isEmpty() || ex.getMessage().contains(secret)) {
                return Verdict.fail(FailureIds.NOT_DEEP_EQUAL, "bad error message");
            }
        }
        return Verdict.pass();
    }

    private static Verdict runPropertyTests() {
        SplitMix64 rng = new SplitMix64(0x57A0_0001_2027L);
        List<Op> all = StarlarkOpcodes.allOps();
        for (int i = 0; i < PBT_CASES; i++) {
            Op op = all.get(nextBound(rng, all.size()));
            if (StarlarkOpcodes.opFromByte(op.byteValue()) != op
                    || StarlarkOpcodes.opFromSymbol(op.symbol()) != op
                    || StarlarkOpcodes.opCategoryFromByte(op.byteValue()) != op.category()) {
                return Verdict.fail(FailureIds.NOT_DEEP_EQUAL, "pbt roundtrip mismatch");
            }
        }
        return Verdict.pass();
    }

    private static Verdict runFuzzLoop() {
        SplitMix64 rng = new SplitMix64(0xF022_57A0_0001L);
        for (int i = 0; i < FUZZ_ITERS; i++) {
            try {
                int mode = nextBound(rng, 3);
                if (mode == 0) {
                    int b = nextBound(rng, 400) - 70;
                    Op op = StarlarkOpcodes.opFromByte(b);
                    if (op != null && StarlarkOpcodes.opByte(op) != b) {
                        return Verdict.fail(FailureIds.NOT_DEEP_EQUAL, "fuzz byte mismatch");
                    }
                    StarlarkOpcodes.opFromByteChecked(b);
                } else if (mode == 1) {
                    StarlarkOpcodes.opFromSymbolChecked("fuzz_" + i);
                } else {
                    StarlarkOpcodes.binaryOpcodeChecked("?" + i);
                }
            } catch (StarlarkOpcodeException expected) {
                // Only typed StarlarkOpcodeException is allowed.
            }
        }
        return Verdict.pass();
    }
}
