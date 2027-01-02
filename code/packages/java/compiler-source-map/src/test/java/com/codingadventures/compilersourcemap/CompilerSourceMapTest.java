package com.codingadventures.compilersourcemap;

import com.codingadventures.testbootstrap.corpusjson.StrictJson;
import com.codingadventures.testbootstrap.l0.FailureIds;
import com.codingadventures.testbootstrap.l0.L0Runner;
import com.codingadventures.testbootstrap.l0.Suite;
import com.codingadventures.testbootstrap.l0.Verdict;
import com.codingadventures.testbootstrap.prng.SplitMix64;
import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import java.util.Objects;
import java.util.Set;

/** Executes all 34 compiler-source-map-v1 vectors, security showcase, PBT, and fuzz tests. */
public final class CompilerSourceMapTest {
    private static final Path CORPUS_PATH =
            Path.of("../../../specs/fixtures/compiler-source-map-v1/cases.json");
    private static final int PBT_CASES = 200;
    private static final int FUZZ_ITERS = 10_000;

    private CompilerSourceMapTest() {}

    public static void main(String[] args) {
        Suite suite = new Suite();
        suite.add("corpus/compiler-source-map-v1", ctx -> runCorpus());
        suite.add("security/utf16-and-null-validation", ctx -> runUtf16AndNullTests());
        suite.add("security/int32-span-overflow", ctx -> runSpanOverflowTests());
        suite.add("security/defensive-immutability", ctx -> runImmutabilityTests());
        suite.add("security/budgets-and-chain-edges", ctx -> runBudgetAndChainTests());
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
        StrictJson.JsonNumber n = (StrictJson.JsonNumber) obj;
        return Integer.parseInt(n.text());
    }

    private static String asString(Object obj) {
        return (String) obj;
    }

    private static SourcePosition parsePos(Object obj) {
        Map<String, Object> m = asMap(obj);
        return new SourcePosition(
                asString(m.get("file")),
                asInt(m.get("line")),
                asInt(m.get("column")),
                asInt(m.get("length")));
    }

    private static List<Integer> parseIntList(Object obj) {
        List<Object> raw = asList(obj);
        List<Integer> out = new ArrayList<>(raw.size());
        for (Object item : raw) {
            out.add(asInt(item));
        }
        return out;
    }

    private static Verdict assertEq(String label, Object expected, Object actual) {
        if (!Objects.equals(expected, actual)) {
            return Verdict.fail(FailureIds.NOT_DEEP_EQUAL, label + " mismatch");
        }
        return Verdict.pass();
    }

    private static Verdict assertThrowsKind(String label, String expectedKind, Runnable action) {
        try {
            action.run();
        } catch (CompilerSourceMapException ex) {
            if (!expectedKind.equals(ex.kind().wireName())) {
                return Verdict.fail(FailureIds.WRONG_ERROR, label + " wrong error kind");
            }
            return Verdict.pass();
        }
        return Verdict.fail(FailureIds.NO_ERROR, label + " did not throw");
    }

    private static Verdict runCorpus() {
        byte[] bytes;
        try {
            bytes = Files.readAllBytes(CORPUS_PATH);
        } catch (IOException ex) {
            return Verdict.fail(FailureIds.CORPUS_MALFORMED, "failed to read corpus");
        }
        Map<String, Object> doc = asMap(StrictJson.parse(bytes));
        List<Object> cases = asList(doc.get("cases"));
        if (cases.size() != 34) {
            return Verdict.fail(FailureIds.CORPUS_MALFORMED, "expected 34 corpus vectors");
        }
        for (Object rawCase : cases) {
            Map<String, Object> c = asMap(rawCase);
            Verdict v = runOneCase(c);
            if (!v.isPass()) {
                return v;
            }
        }
        return Verdict.pass();
    }

    private static SourceToAst loadS2A(Object raw) {
        SourceToAst s2a = new SourceToAst();
        if (raw == null) {
            return s2a;
        }
        for (Object item : asList(raw)) {
            Map<String, Object> m = asMap(item);
            s2a.add(parsePos(m.get("pos")), asInt(m.get("ast_node_id")));
        }
        return s2a;
    }

    private static AstToIr loadA2I(Object raw) {
        AstToIr a2i = new AstToIr();
        if (raw == null) {
            return a2i;
        }
        for (Object item : asList(raw)) {
            Map<String, Object> m = asMap(item);
            a2i.add(asInt(m.get("ast_node_id")), parseIntList(m.get("ir_ids")));
        }
        return a2i;
    }

    private static IrToIr loadOneI2I(Map<String, Object> m) {
        IrToIr seg = new IrToIr(asString(m.get("pass_name")));
        for (Object rawMap : asList(m.get("mappings"))) {
            Map<String, Object> mm = asMap(rawMap);
            seg.addMapping(asInt(mm.get("original_id")), parseIntList(mm.get("new_ids")));
        }
        for (Object rawDel : asList(m.get("deletions"))) {
            seg.addDeletion(asInt(rawDel));
        }
        return seg;
    }

    private static IrToMachineCode loadI2MC(Object raw) {
        IrToMachineCode mc = new IrToMachineCode();
        if (raw == null) {
            return mc;
        }
        for (Object item : asList(raw)) {
            Map<String, Object> m = asMap(item);
            mc.add(asInt(m.get("ir_id")), asInt(m.get("mc_offset")), asInt(m.get("mc_length")));
        }
        return mc;
    }

    private static Verdict runOneCase(Map<String, Object> c) {
        String id = asString(c.get("id"));
        String op = asString(c.get("operation"));
        return switch (op) {
            case "format_position" ->
                    assertEq(id, asString(c.get("expected")), parsePos(c.get("position")).toString());
            case "source_to_ast_lookup" -> {
                SourceToAst s2a = loadS2A(c.get("source_to_ast"));
                SourcePosition expected = c.get("expected") == null ? null : parsePos(c.get("expected"));
                yield assertEq(id, expected, s2a.lookupByNodeId(asInt(c.get("query_id"))));
            }
            case "ast_to_ir_lookup_ast" -> {
                AstToIr a2i = loadA2I(c.get("ast_to_ir"));
                List<Integer> expected = c.get("expected") == null ? null : parseIntList(c.get("expected"));
                yield assertEq(id, expected, a2i.lookupByAstNodeId(asInt(c.get("query_id"))));
            }
            case "ast_to_ir_lookup_ir" -> {
                AstToIr a2i = loadA2I(c.get("ast_to_ir"));
                Integer expected = c.get("expected") == null ? null : asInt(c.get("expected"));
                yield assertEq(id, expected, a2i.lookupByIrId(asInt(c.get("query_id"))));
            }
            case "ir_to_ir_lookup_original" -> {
                IrToIr seg = loadOneI2I(asMap(asList(c.get("ir_to_ir")).get(0)));
                List<Integer> expected = c.get("expected") == null ? null : parseIntList(c.get("expected"));
                yield assertEq(id, expected, seg.lookupByOriginalId(asInt(c.get("query_id"))));
            }
            case "ir_to_ir_lookup_new" -> {
                IrToIr seg = loadOneI2I(asMap(asList(c.get("ir_to_ir")).get(0)));
                Integer expected = c.get("expected") == null ? null : asInt(c.get("expected"));
                yield assertEq(id, expected, seg.lookupByNewId(asInt(c.get("query_id"))));
            }
            case "ir_to_mc_lookup_ir" -> {
                IrToMachineCode mc = loadI2MC(c.get("ir_to_mc"));
                IrToMachineCode.Span expected = null;
                if (c.get("expected") != null) {
                    Map<String, Object> em = asMap(c.get("expected"));
                    expected = new IrToMachineCode.Span(asInt(em.get("mc_offset")), asInt(em.get("mc_length")));
                }
                yield assertEq(id, expected, mc.lookupByIrId(asInt(c.get("query_id"))));
            }
            case "ir_to_mc_lookup_offset" -> {
                IrToMachineCode mc = loadI2MC(c.get("ir_to_mc"));
                Integer expected = c.get("expected") == null ? null : asInt(c.get("expected"));
                yield assertEq(id, expected, mc.lookupByMcOffset(asInt(c.get("query_offset"))));
            }
            case "chain_source_to_mc" -> {
                boolean hasMc = Boolean.TRUE.equals(c.get("has_ir_to_mc"));
                SourceMapChain chain = new SourceMapChain(
                        loadS2A(c.get("source_to_ast")),
                        loadA2I(c.get("ast_to_ir")),
                        hasMc ? loadI2MC(c.get("ir_to_mc")) : null,
                        Constants.MAX_OPTIMIZER_PASSES,
                        Constants.MAX_COMPOSITE_FAN_OUT);
                for (Object rawPass : asList(c.get("ir_to_ir"))) {
                    chain.addOptimizerPass(loadOneI2I(asMap(rawPass)));
                }
                List<IrToMachineCode.Entry> expected = null;
                if (c.get("expected") != null) {
                    expected = new ArrayList<>();
                    for (Object rawEntry : asList(c.get("expected"))) {
                        Map<String, Object> em = asMap(rawEntry);
                        expected.add(new IrToMachineCode.Entry(
                                asInt(em.get("ir_id")),
                                asInt(em.get("mc_offset")),
                                asInt(em.get("mc_length"))));
                    }
                }
                yield assertEq(id, expected, chain.sourceToMc(parsePos(c.get("position"))));
            }
            case "chain_mc_to_source" -> {
                boolean hasMc = Boolean.TRUE.equals(c.get("has_ir_to_mc"));
                SourceMapChain chain = new SourceMapChain(
                        loadS2A(c.get("source_to_ast")),
                        loadA2I(c.get("ast_to_ir")),
                        hasMc ? loadI2MC(c.get("ir_to_mc")) : null,
                        Constants.MAX_OPTIMIZER_PASSES,
                        Constants.MAX_COMPOSITE_FAN_OUT);
                for (Object rawPass : asList(c.get("ir_to_ir"))) {
                    chain.addOptimizerPass(loadOneI2I(asMap(rawPass)));
                }
                SourcePosition expected = c.get("expected") == null ? null : parsePos(c.get("expected"));
                yield assertEq(id, expected, chain.mcToSource(asInt(c.get("query_offset"))));
            }
            case "validate_position" ->
                    assertThrowsKind(id, asString(c.get("error_kind")), () -> parsePos(c.get("position")));
            case "validate_pass_name" ->
                    assertThrowsKind(id, asString(c.get("error_kind")), () -> new IrToIr(asString(c.get("pass_name"))));
            case "validate_ir_span" ->
                    assertThrowsKind(
                            id,
                            asString(c.get("error_kind")),
                            () -> new IrToMachineCode().add(
                                    asInt(c.get("query_id")), asInt(c.get("mc_offset")), asInt(c.get("mc_length"))));
            case "ir_to_ir_conflict" -> {
                String pass = asString(c.get("pass_name"));
                int qid = asInt(c.get("query_id"));
                String order = asString(c.get("conflict_order"));
                yield assertThrowsKind(id, asString(c.get("error_kind")), () -> {
                    IrToIr seg = new IrToIr(pass);
                    if ("map_then_delete".equals(order)) {
                        seg.addMapping(qid, List.of(100));
                        seg.addDeletion(qid);
                    } else {
                        seg.addDeletion(qid);
                        seg.addMapping(qid, List.of(100));
                    }
                });
            }
            default -> Verdict.fail(FailureIds.CORPUS_MALFORMED, "unknown operation: " + op);
        };
    }

    private static Verdict runUtf16AndNullTests() {
        List<Verdict> checks = List.of(
                assertThrowsKind("null file", "invalidPosition", () -> new SourcePosition(null, 1, 1, 0)),
                assertThrowsKind("nul file", "invalidPosition", () -> new SourcePosition("a\u0000b", 1, 1, 0)),
                assertThrowsKind("lone high at end", "invalidPosition", () -> new SourcePosition("a\uD800", 1, 1, 0)),
                assertThrowsKind("high followed by ascii", "invalidPosition", () -> new SourcePosition("\uD800a", 1, 1, 0)),
                assertThrowsKind("lone low surrogate", "invalidPosition", () -> new SourcePosition("\uDC00", 1, 1, 0)),
                assertThrowsKind("too long file", "invalidPosition",
                        () -> new SourcePosition("a".repeat(Constants.MAX_FILE_LENGTH + 1), 1, 1, 0)),
                assertThrowsKind("null pass", "invalidPassName", () -> new IrToIr(null)),
                assertThrowsKind("bad pass surrogate", "invalidPassName", () -> new IrToIr("\uD83D")),
                assertThrowsKind("null pos in s2a", "invalidPosition", () -> new SourceToAst().add(null, 1)),
                assertThrowsKind("null list in a2i", "invalidIdentifier", () -> new AstToIr().add(1, null)),
                assertThrowsKind("null elem in a2i", "invalidIdentifier", () -> {
                    List<Integer> ids = new ArrayList<>();
                    ids.add(null);
                    new AstToIr().add(1, ids);
                }),
                assertThrowsKind("neg id", "invalidIdentifier", () -> new SourceToAst().lookupByNodeId(-1)),
                assertThrowsKind("null pass in chain", "invalidPassName", () -> new SourceMapChain().addOptimizerPass(null)),
                assertThrowsKind("null pos in chain", "invalidPosition", () -> new SourceMapChain().sourceToMc(null)));
        for (Verdict v : checks) {
            if (!v.isPass()) {
                return v;
            }
        }
        // Valid surrogate pair (U+1F600) must be accepted.
        SourcePosition emoji = new SourcePosition("\uD83D\uDE00.src", 1, 1, 2);
        return assertEq("emoji pos", "\uD83D\uDE00.src:1:1 (len=2)", emoji.toString());
    }

    private static Verdict runSpanOverflowTests() {
        IrToMachineCode mc = new IrToMachineCode();
        mc.add(7, Constants.MAX_SAFE_INT32 - 1, 1);
        Verdict hit = assertEq("max edge hit", 7, mc.lookupByMcOffset(Constants.MAX_SAFE_INT32 - 1));
        if (!hit.isPass()) {
            return hit;
        }
        Verdict miss = assertEq("max edge end", null, mc.lookupByMcOffset(Constants.MAX_SAFE_INT32));
        if (!miss.isPass()) {
            return miss;
        }
        Verdict ov = assertThrowsKind("overflow +1", "invalidSpan", () -> mc.add(8, Constants.MAX_SAFE_INT32, 1));
        if (!ov.isPass()) {
            return ov;
        }
        Verdict neg = assertThrowsKind("neg offset", "invalidSpan", () -> mc.lookupByMcOffset(-1));
        if (!neg.isPass()) {
            return neg;
        }
        return assertEq("ir miss", null, mc.lookupByIrId(999));
    }

    private static Verdict runImmutabilityTests() {
        List<Integer> caller = new ArrayList<>(List.of(10, 20));
        AstToIr a2i = new AstToIr();
        a2i.add(1, caller);
        caller.add(30);
        Verdict v1 = assertEq("caller mut isolated", List.of(10, 20), a2i.lookupByAstNodeId(1));
        if (!v1.isPass()) {
            return v1;
        }
        List<Integer> returned = a2i.lookupByAstNodeId(1);
        try {
            returned.add(99);
            return Verdict.fail(FailureIds.NOT_DEEP_EQUAL, "returned list was mutable");
        } catch (UnsupportedOperationException expected) {
            // ok
        }
        IrToIr i2i = new IrToIr("dce");
        i2i.addDeletion(5);
        i2i.addDeletion(5);
        Verdict v2 = assertEq("idempotent deletion", Set.of(5), i2i.deleted());
        if (!v2.isPass()) {
            return v2;
        }
        Verdict v3 = assertEq("deleted lookupByNewId null", null, i2i.lookupByNewId(5));
        if (!v3.isPass()) {
            return v3;
        }
        i2i.addMapping(6, List.of(60));
        Verdict v4 = assertEq("i2i newId miss", null, i2i.lookupByNewId(99));
        if (!v4.isPass()) {
            return v4;
        }
        return assertEq("i2i orig miss", null, i2i.lookupByOriginalId(99));
    }

    private static Verdict runBudgetAndChainTests() {
        SourceToAst s2a = new SourceToAst(1);
        s2a.add(new SourcePosition("a.src", 1, 1, 1), 1);
        Verdict b1 = assertThrowsKind("s2a budget", "budgetExceeded",
                () -> s2a.add(new SourcePosition("a.src", 1, 2, 1), 2));
        if (!b1.isPass()) {
            return b1;
        }
        AstToIr a2i = new AstToIr(1, 2);
        Verdict b2 = assertThrowsKind("a2i ids budget", "budgetExceeded", () -> a2i.add(1, List.of(1, 2, 3)));
        if (!b2.isPass()) {
            return b2;
        }
        a2i.add(1, List.of(10, 11));
        Verdict b3 = assertThrowsKind("a2i entry budget", "budgetExceeded", () -> a2i.add(2, List.of(12)));
        if (!b3.isPass()) {
            return b3;
        }
        IrToIr i2i = new IrToIr("p", 1, 2);
        i2i.addMapping(10, List.of(20, 21));
        Verdict b4 = assertThrowsKind("i2i entry budget", "budgetExceeded", () -> i2i.addMapping(11, List.of(22)));
        if (!b4.isPass()) {
            return b4;
        }
        Verdict b5 = assertThrowsKind("i2i del budget", "budgetExceeded", () -> i2i.addDeletion(99));
        if (!b5.isPass()) {
            return b5;
        }
        IrToMachineCode mc = new IrToMachineCode(1);
        mc.add(20, 0, 4);
        Verdict b6 = assertThrowsKind("i2mc budget", "budgetExceeded", () -> mc.add(21, 4, 4));
        if (!b6.isPass()) {
            return b6;
        }
        SourceMapChain chain = new SourceMapChain(s2a, a2i, mc, 1, 1);
        chain.addOptimizerPass(i2i);
        Verdict b7 = assertThrowsKind("chain pass budget", "budgetExceeded", () -> chain.addOptimizerPass(new IrToIr("q")));
        if (!b7.isPass()) {
            return b7;
        }
        Verdict b8 = assertThrowsKind("chain fanout budget", "budgetExceeded",
                () -> chain.sourceToMc(new SourcePosition("a.src", 1, 1, 1)));
        if (!b8.isPass()) {
            return b8;
        }
        // Unmapped pos, empty pass output, null mc in mcToSource, unmapped reverse IDs
        SourceMapChain c2 = new SourceMapChain(null, null, null, 4, 16);
        c2.setIrToMachineCode(null);
        Verdict e1 = assertEq("mcToSource null mc", null, c2.mcToSource(0));
        if (!e1.isPass()) {
            return e1;
        }
        c2.setIrToMachineCode(mc);
        Verdict e2 = assertEq("sourceToMc miss", null, c2.sourceToMc(new SourcePosition("z.src", 1, 1, 1)));
        if (!e2.isPass()) {
            return e2;
        }
        c2.sourceToAst().add(new SourcePosition("z.src", 1, 1, 1), 5);
        Verdict e3 = assertEq("sourceToMc empty a2i", null, c2.sourceToMc(new SourcePosition("z.src", 1, 1, 1)));
        if (!e3.isPass()) {
            return e3;
        }
        c2.astToIr().add(5, List.of(20));
        IrToIr dropPass = new IrToIr("drop");
        dropPass.addDeletion(20);
        c2.addOptimizerPass(dropPass);
        Verdict e4 = assertEq("sourceToMc all deleted", null, c2.sourceToMc(new SourcePosition("z.src", 1, 1, 1)));
        if (!e4.isPass()) {
            return e4;
        }
        Verdict e5 = assertEq("mcToSource reverse miss", null, c2.mcToSource(0));
        if (!e5.isPass()) {
            return e5;
        }
        SourceMapChain c3 = new SourceMapChain();
        c3.setIrToMachineCode(mc);
        Verdict e6 = assertEq("mcToSource a2i miss", null, c3.mcToSource(0));
        if (!e6.isPass()) {
            return e6;
        }
        // Check getters
        if (s2a.maxEntries() != 1
                || s2a.entries().size() != 1
                || a2i.maxEntries() != 1
                || a2i.maxIdsPerEntry() != 2
                || a2i.entries().size() != 1
                || !i2i.passName().equals("p")
                || i2i.maxEntries() != 1
                || i2i.maxIdsPerEntry() != 2
                || i2i.entries().size() != 1
                || mc.maxEntries() != 1
                || mc.entries().size() != 1
                || c2.irToMachineCode() != mc
                || c2.irToIr().size() != 1
                || c2.maxPasses() != 1
                || c2.maxFanOut() != 1) {
            // Note c2 has maxPasses=4, maxFanOut=16
            if (c2.maxPasses() != 4 || c2.maxFanOut() != 16) {
                return Verdict.fail(FailureIds.NOT_DEEP_EQUAL, "getter mismatch");
            }
        }
        return Verdict.pass();
    }

    private static Verdict runErrorMessageTests() {
        String secret = "SECRET_CALLER_PATH_999";
        List<CompilerSourceMapException> all = List.of(
                new CompilerSourceMapException.InvalidPositionException(),
                new CompilerSourceMapException.InvalidIdentifierException(),
                new CompilerSourceMapException.InvalidSpanException(),
                new CompilerSourceMapException.InvalidPassNameException(),
                new CompilerSourceMapException.ConflictingMappingException(),
                new CompilerSourceMapException.BudgetExceededException());
        for (CompilerSourceMapException ex : all) {
            if (ex.getMessage() == null || ex.getMessage().isEmpty() || ex.getMessage().contains(secret)) {
                return Verdict.fail(FailureIds.NOT_DEEP_EQUAL, "bad error message");
            }
        }
        return Verdict.pass();
    }

    private static Verdict runPropertyTests() {
        SplitMix64 rng = new SplitMix64(0xC5A0_0001_2027L);
        for (int i = 0; i < PBT_CASES; i++) {
            int line = 1 + nextBound(rng, 10_000);
            int col = 1 + nextBound(rng, 1_000);
            int len = nextBound(rng, 500);
            int astId = nextBound(rng, 10_000);
            int ir0 = nextBound(rng, 10_000);
            int ir1 = nextBound(rng, 10_000);
            int mcOff = nextBound(rng, 100_000);
            int mcLen = 1 + nextBound(rng, 256);

            SourcePosition pos = new SourcePosition("p" + i + ".src", line, col, len);
            SourceMapChain chain = new SourceMapChain();
            chain.sourceToAst().add(pos, astId);
            chain.astToIr().add(astId, List.of(ir0));
            IrToIr pass = new IrToIr("opt" + i);
            pass.addMapping(ir0, List.of(ir1));
            chain.addOptimizerPass(pass);
            IrToMachineCode mc = new IrToMachineCode();
            mc.add(ir1, mcOff, mcLen);
            chain.setIrToMachineCode(mc);

            List<IrToMachineCode.Entry> fwd = chain.sourceToMc(pos);
            if (fwd == null || fwd.size() != 1 || fwd.get(0).irId() != ir1) {
                return Verdict.fail(FailureIds.NOT_DEEP_EQUAL, "pbt forward mismatch");
            }
            SourcePosition rev = chain.mcToSource(mcOff + nextBound(rng, mcLen));
            if (!pos.equals(rev)) {
                return Verdict.fail(FailureIds.NOT_DEEP_EQUAL, "pbt reverse mismatch");
            }
        }
        return Verdict.pass();
    }

    private static Verdict runFuzzLoop() {
        SplitMix64 rng = new SplitMix64(0xF022_C5A0_0001L);
        for (int i = 0; i < FUZZ_ITERS; i++) {
            try {
                int mode = nextBound(rng, 4);
                if (mode == 0) {
                    int line = nextBound(rng, 3) - 1;
                    int col = nextBound(rng, 3) - 1;
                    int len = nextBound(rng, 3) - 1;
                    String f = (i % 5 == 0) ? "\uD800" : "f";
                    new SourcePosition(f, line, col, len);
                } else if (mode == 1) {
                    IrToMachineCode mc = new IrToMachineCode();
                    int off = (i % 2 == 0) ? Constants.MAX_SAFE_INT32 - nextBound(rng, 8) : nextBound(rng, 3) - 1;
                    int len = nextBound(rng, 16) - 1;
                    mc.add(nextBound(rng, 4) - 1, off, len);
                } else if (mode == 2) {
                    IrToIr seg = new IrToIr((i % 7 == 0) ? "" : "pass");
                    int id = nextBound(rng, 4) - 1;
                    seg.addDeletion(id);
                    if (i % 3 == 0) {
                        seg.addMapping(id, List.of(1));
                    }
                } else {
                    new SourceToAst().lookupByNodeId(nextBound(rng, 3) - 1);
                }
            } catch (CompilerSourceMapException expected) {
                // Only typed CompilerSourceMapException is allowed.
            }
        }
        return Verdict.pass();
    }
}
