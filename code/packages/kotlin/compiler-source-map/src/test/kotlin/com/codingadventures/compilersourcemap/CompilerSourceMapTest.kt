package com.codingadventures.compilersourcemap

import com.codingadventures.testbootstrap.corpusjson.StrictJson
import com.codingadventures.testbootstrap.prng.SplitMix64
import com.codingadventures.testbootstrapkt.l0.FailureIds
import com.codingadventures.testbootstrapkt.l0.L0Runner
import com.codingadventures.testbootstrapkt.l0.Suite
import com.codingadventures.testbootstrapkt.l0.Verdict
import java.io.IOException
import java.nio.file.Files
import java.nio.file.Path
import kotlin.system.exitProcess

private val CORPUS_PATH: Path = Path.of("../../../specs/fixtures/compiler-source-map-v1/cases.json")
private const val PBT_CASES: Int = 200
private const val FUZZ_ITERS: Int = 10_000

fun main(args: Array<String>) {
    val suite = Suite()
    suite.add("corpus/compiler-source-map-v1") { runCorpus() }
    suite.add("security/utf16-and-null-validation") { runUtf16AndNullTests() }
    suite.add("security/int32-span-overflow") { runSpanOverflowTests() }
    suite.add("security/defensive-immutability") { runImmutabilityTests() }
    suite.add("security/budgets-and-chain-edges") { runBudgetAndChainTests() }
    suite.add("security/error-messages-blind") { runErrorMessageTests() }
    suite.add("pbt/splitmix64-200") { runPropertyTests() }
    suite.add("fuzz/splitmix64-10000") { runFuzzLoop() }
    exitProcess(L0Runner.runMain(suite, args))
}

private fun nextBound(rng: SplitMix64, n: Int): Int = rng.bounded(n.toLong()).toInt()

@Suppress("UNCHECKED_CAST")
private fun asMap(obj: Any?): Map<String, Any?> = obj as Map<String, Any?>

@Suppress("UNCHECKED_CAST")
private fun asList(obj: Any?): List<Any?> = obj as List<Any?>

private fun asInt(obj: Any?): Int = (obj as StrictJson.JsonNumber).text().toInt()

private fun asString(obj: Any?): String = obj as String

private fun parsePos(obj: Any?): SourcePosition {
    val m = asMap(obj)
    return SourcePosition(asString(m["file"]), asInt(m["line"]), asInt(m["column"]), asInt(m["length"]))
}

private fun parseIntList(obj: Any?): List<Int> = asList(obj).map { asInt(it) }

private fun assertEq(label: String, expected: Any?, actual: Any?): Verdict =
    if (expected == actual) Verdict.Pass else Verdict.Fail(FailureIds.NOT_DEEP_EQUAL, "$label mismatch")

private fun assertThrowsKind(label: String, expectedKind: String, block: () -> Unit): Verdict {
    try {
        block()
    } catch (ex: CompilerSourceMapException) {
        return if (expectedKind == ex.kind.wireName) {
            Verdict.Pass
        } else {
            Verdict.Fail(FailureIds.WRONG_ERROR, "$label wrong error kind")
        }
    }
    return Verdict.Fail(FailureIds.NO_ERROR, "$label did not throw")
}

private fun loadS2A(raw: Any?): SourceToAst {
    val s2a = SourceToAst()
    if (raw == null) return s2a
    for (item in asList(raw)) {
        val m = asMap(item)
        s2a.add(parsePos(m["pos"]), asInt(m["ast_node_id"]))
    }
    return s2a
}

private fun loadA2I(raw: Any?): AstToIr {
    val a2i = AstToIr()
    if (raw == null) return a2i
    for (item in asList(raw)) {
        val m = asMap(item)
        a2i.add(asInt(m["ast_node_id"]), parseIntList(m["ir_ids"]))
    }
    return a2i
}

private fun loadOneI2I(m: Map<String, Any?>): IrToIr {
    val seg = IrToIr(asString(m["pass_name"]))
    for (rawMap in asList(m["mappings"])) {
        val mm = asMap(rawMap)
        seg.addMapping(asInt(mm["original_id"]), parseIntList(mm["new_ids"]))
    }
    for (rawDel in asList(m["deletions"])) {
        seg.addDeletion(asInt(rawDel))
    }
    return seg
}

private fun loadI2MC(raw: Any?): IrToMachineCode {
    val mc = IrToMachineCode()
    if (raw == null) return mc
    for (item in asList(raw)) {
        val m = asMap(item)
        mc.add(asInt(m["ir_id"]), asInt(m["mc_offset"]), asInt(m["mc_length"]))
    }
    return mc
}

private fun runCorpus(): Verdict {
    val bytes =
        try {
            Files.readAllBytes(CORPUS_PATH)
        } catch (_: IOException) {
            return Verdict.Fail(FailureIds.CORPUS_MALFORMED, "failed to read corpus")
        }
    val doc = asMap(StrictJson.parse(bytes))
    val cases = asList(doc["cases"])
    if (cases.size != 34) {
        return Verdict.Fail(FailureIds.CORPUS_MALFORMED, "expected 34 corpus vectors")
    }
    for (rawCase in cases) {
        val v = runOneCase(asMap(rawCase))
        if (v !is Verdict.Pass) {
            return v
        }
    }
    return Verdict.Pass
}

private fun runOneCase(c: Map<String, Any?>): Verdict {
    val id = asString(c["id"])
    val op = asString(c["operation"])
    return when (op) {
        "format_position" -> assertEq(id, asString(c["expected"]), parsePos(c["position"]).toString())
        "source_to_ast_lookup" -> {
            val s2a = loadS2A(c["source_to_ast"])
            val expected = c["expected"]?.let { parsePos(it) }
            assertEq(id, expected, s2a.lookupByNodeId(asInt(c["query_id"])))
        }
        "ast_to_ir_lookup_ast" -> {
            val a2i = loadA2I(c["ast_to_ir"])
            val expected = c["expected"]?.let { parseIntList(it) }
            assertEq(id, expected, a2i.lookupByAstNodeId(asInt(c["query_id"])))
        }
        "ast_to_ir_lookup_ir" -> {
            val a2i = loadA2I(c["ast_to_ir"])
            val expected = c["expected"]?.let { asInt(it) }
            assertEq(id, expected, a2i.lookupByIrId(asInt(c["query_id"])))
        }
        "ir_to_ir_lookup_original" -> {
            val seg = loadOneI2I(asMap(asList(c["ir_to_ir"])[0]))
            val expected = c["expected"]?.let { parseIntList(it) }
            assertEq(id, expected, seg.lookupByOriginalId(asInt(c["query_id"])))
        }
        "ir_to_ir_lookup_new" -> {
            val seg = loadOneI2I(asMap(asList(c["ir_to_ir"])[0]))
            val expected = c["expected"]?.let { asInt(it) }
            assertEq(id, expected, seg.lookupByNewId(asInt(c["query_id"])))
        }
        "ir_to_mc_lookup_ir" -> {
            val mc = loadI2MC(c["ir_to_mc"])
            val expected =
                c["expected"]?.let {
                    val em = asMap(it)
                    IrToMachineCode.Span(asInt(em["mc_offset"]), asInt(em["mc_length"]))
                }
            assertEq(id, expected, mc.lookupByIrId(asInt(c["query_id"])))
        }
        "ir_to_mc_lookup_offset" -> {
            val mc = loadI2MC(c["ir_to_mc"])
            val expected = c["expected"]?.let { asInt(it) }
            assertEq(id, expected, mc.lookupByMcOffset(asInt(c["query_offset"])))
        }
        "chain_source_to_mc" -> {
            val hasMc = c["has_ir_to_mc"] == true
            val chain =
                SourceMapChain(
                    sourceToAst = loadS2A(c["source_to_ast"]),
                    astToIr = loadA2I(c["ast_to_ir"]),
                    irToMachineCode = if (hasMc) loadI2MC(c["ir_to_mc"]) else null,
                )
            for (rawPass in asList(c["ir_to_ir"])) {
                chain.addOptimizerPass(loadOneI2I(asMap(rawPass)))
            }
            val expected =
                c["expected"]?.let { raw ->
                    asList(raw).map {
                        val em = asMap(it)
                        IrToMachineCode.Entry(asInt(em["ir_id"]), asInt(em["mc_offset"]), asInt(em["mc_length"]))
                    }
                }
            assertEq(id, expected, chain.sourceToMc(parsePos(c["position"])))
        }
        "chain_mc_to_source" -> {
            val hasMc = c["has_ir_to_mc"] == true
            val chain =
                SourceMapChain(
                    sourceToAst = loadS2A(c["source_to_ast"]),
                    astToIr = loadA2I(c["ast_to_ir"]),
                    irToMachineCode = if (hasMc) loadI2MC(c["ir_to_mc"]) else null,
                )
            for (rawPass in asList(c["ir_to_ir"])) {
                chain.addOptimizerPass(loadOneI2I(asMap(rawPass)))
            }
            val expected = c["expected"]?.let { parsePos(it) }
            assertEq(id, expected, chain.mcToSource(asInt(c["query_offset"])))
        }
        "validate_position" -> assertThrowsKind(id, asString(c["error_kind"])) { parsePos(c["position"]) }
        "validate_pass_name" -> assertThrowsKind(id, asString(c["error_kind"])) { IrToIr(asString(c["pass_name"])) }
        "validate_ir_span" ->
            assertThrowsKind(id, asString(c["error_kind"])) {
                IrToMachineCode().add(asInt(c["query_id"]), asInt(c["mc_offset"]), asInt(c["mc_length"]))
            }
        "ir_to_ir_conflict" -> {
            val pass = asString(c["pass_name"])
            val qid = asInt(c["query_id"])
            val order = asString(c["conflict_order"])
            assertThrowsKind(id, asString(c["error_kind"])) {
                val seg = IrToIr(pass)
                if (order == "map_then_delete") {
                    seg.addMapping(qid, listOf(100))
                    seg.addDeletion(qid)
                } else {
                    seg.addDeletion(qid)
                    seg.addMapping(qid, listOf(100))
                }
            }
        }
        else -> Verdict.Fail(FailureIds.CORPUS_MALFORMED, "unknown operation: $op")
    }
}

private fun runUtf16AndNullTests(): Verdict {
    val checks =
        listOf(
            assertThrowsKind("null file", "invalidPosition") { SourcePosition.validated(null, 1, 1, 0) },
            assertThrowsKind("nul file", "invalidPosition") { SourcePosition("a\u0000b", 1, 1, 0) },
            assertThrowsKind("lone high end", "invalidPosition") { SourcePosition("a\uD800", 1, 1, 0) },
            assertThrowsKind("high then ascii", "invalidPosition") { SourcePosition("\uD800a", 1, 1, 0) },
            assertThrowsKind("lone low", "invalidPosition") { SourcePosition("\uDC00", 1, 1, 0) },
            assertThrowsKind("too long file", "invalidPosition") {
                SourcePosition("a".repeat(Constants.MAX_FILE_LENGTH + 1), 1, 1, 0)
            },
            assertThrowsKind("null pass", "invalidPassName") { IrToIr.validated(null) },
            assertThrowsKind("bad pass surrogate", "invalidPassName") { IrToIr("\uD83D") },
            assertThrowsKind("null pos in s2a", "invalidPosition") { SourceToAst().add(null, 1) },
            assertThrowsKind("null list in a2i", "invalidIdentifier") { AstToIr().add(1, null) },
            assertThrowsKind("null elem in a2i", "invalidIdentifier") { AstToIr().add(1, listOf(null)) },
            assertThrowsKind("neg id", "invalidIdentifier") { SourceToAst().lookupByNodeId(-1) },
            assertThrowsKind("null pass in chain", "invalidPassName") { SourceMapChain().addOptimizerPass(null) },
            assertThrowsKind("null pos in chain", "invalidPosition") { SourceMapChain().sourceToMc(null) },
        )
    for (v in checks) {
        if (v !is Verdict.Pass) return v
    }
    val emoji = SourcePosition.validated("\uD83D\uDE00.src", 1, 1, 2)
    return assertEq("emoji pos", "\uD83D\uDE00.src:1:1 (len=2)", emoji.toString())
}

private fun runSpanOverflowTests(): Verdict {
    val mc = IrToMachineCode()
    mc.add(7, Constants.MAX_SAFE_INT32 - 1, 1)
    val hit = assertEq("max edge hit", 7, mc.lookupByMcOffset(Constants.MAX_SAFE_INT32 - 1))
    if (hit !is Verdict.Pass) return hit
    val miss = assertEq("max edge end", null, mc.lookupByMcOffset(Constants.MAX_SAFE_INT32))
    if (miss !is Verdict.Pass) return miss
    val ov = assertThrowsKind("overflow +1", "invalidSpan") { mc.add(8, Constants.MAX_SAFE_INT32, 1) }
    if (ov !is Verdict.Pass) return ov
    val neg = assertThrowsKind("neg offset", "invalidSpan") { mc.lookupByMcOffset(-1) }
    if (neg !is Verdict.Pass) return neg
    return assertEq("ir miss", null, mc.lookupByIrId(999))
}

private fun runImmutabilityTests(): Verdict {
    val caller = mutableListOf<Int?>(10, 20)
    val a2i = AstToIr()
    a2i.add(1, caller)
    caller.add(30)
    val v1 = assertEq("caller mut isolated", listOf(10, 20), a2i.lookupByAstNodeId(1))
    if (v1 !is Verdict.Pass) return v1
    val i2i = IrToIr.validated("dce")
    i2i.addDeletion(5)
    i2i.addDeletion(5)
    val v2 = assertEq("idempotent deletion", setOf(5), i2i.deleted)
    if (v2 !is Verdict.Pass) return v2
    val v3 = assertEq("deleted lookupByNewId null", null, i2i.lookupByNewId(5))
    if (v3 !is Verdict.Pass) return v3
    i2i.addMapping(6, listOf(60))
    val v4 = assertEq("i2i newId miss", null, i2i.lookupByNewId(99))
    if (v4 !is Verdict.Pass) return v4
    return assertEq("i2i orig miss", null, i2i.lookupByOriginalId(99))
}

private fun runBudgetAndChainTests(): Verdict {
    val s2a = SourceToAst(1)
    s2a.add(SourcePosition("a.src", 1, 1, 1), 1)
    val b1 = assertThrowsKind("s2a budget", "budgetExceeded") { s2a.add(SourcePosition("a.src", 1, 2, 1), 2) }
    if (b1 !is Verdict.Pass) return b1
    val a2i = AstToIr(1, 2)
    val b2 = assertThrowsKind("a2i ids budget", "budgetExceeded") { a2i.add(1, listOf(1, 2, 3)) }
    if (b2 !is Verdict.Pass) return b2
    a2i.add(1, listOf(10, 11))
    val b3 = assertThrowsKind("a2i entry budget", "budgetExceeded") { a2i.add(2, listOf(12)) }
    if (b3 !is Verdict.Pass) return b3
    val i2i = IrToIr("p", 1, 2)
    i2i.addMapping(10, listOf(20, 21))
    val b4 = assertThrowsKind("i2i entry budget", "budgetExceeded") { i2i.addMapping(11, listOf(22)) }
    if (b4 !is Verdict.Pass) return b4
    val b5 = assertThrowsKind("i2i del budget", "budgetExceeded") { i2i.addDeletion(99) }
    if (b5 !is Verdict.Pass) return b5
    val mc = IrToMachineCode(1)
    mc.add(20, 0, 4)
    val b6 = assertThrowsKind("i2mc budget", "budgetExceeded") { mc.add(21, 4, 4) }
    if (b6 !is Verdict.Pass) return b6
    val chain = SourceMapChain(s2a, a2i, mc, maxPasses = 1, maxFanOut = 1)
    chain.addOptimizerPass(i2i)
    val b7 = assertThrowsKind("chain pass budget", "budgetExceeded") { chain.addOptimizerPass(IrToIr("q")) }
    if (b7 !is Verdict.Pass) return b7
    val b8 = assertThrowsKind("chain fanout budget", "budgetExceeded") { chain.sourceToMc(SourcePosition("a.src", 1, 1, 1)) }
    if (b8 !is Verdict.Pass) return b8
    val c2 = SourceMapChain()
    val e1 = assertEq("mcToSource null mc", null, c2.mcToSource(0))
    if (e1 !is Verdict.Pass) return e1
    c2.irToMachineCode = mc
    val e2 = assertEq("sourceToMc miss", null, c2.sourceToMc(SourcePosition("z.src", 1, 1, 1)))
    if (e2 !is Verdict.Pass) return e2
    c2.sourceToAst.add(SourcePosition("z.src", 1, 1, 1), 5)
    val e3 = assertEq("sourceToMc empty a2i", null, c2.sourceToMc(SourcePosition("z.src", 1, 1, 1)))
    if (e3 !is Verdict.Pass) return e3
    c2.astToIr.add(5, listOf(20))
    val dropPass = IrToIr("drop")
    dropPass.addDeletion(20)
    c2.addOptimizerPass(dropPass)
    val e4 = assertEq("sourceToMc all deleted", null, c2.sourceToMc(SourcePosition("z.src", 1, 1, 1)))
    if (e4 !is Verdict.Pass) return e4
    val e5 = assertEq("mcToSource reverse miss", null, c2.mcToSource(0))
    if (e5 !is Verdict.Pass) return e5
    val c3 = SourceMapChain(irToMachineCode = mc)
    val e6 = assertEq("mcToSource a2i miss", null, c3.mcToSource(0))
    if (e6 !is Verdict.Pass) return e6
    if (s2a.maxEntries != 1 || s2a.entries.size != 1 || a2i.maxEntries != 1 || a2i.maxIdsPerEntry != 2 ||
        a2i.entries.size != 1 || i2i.passName != "p" || i2i.maxEntries != 1 || i2i.maxIdsPerEntry != 2 ||
        i2i.entries.size != 1 || mc.maxEntries != 1 || mc.entries.size != 1 || c2.irToIr.size != 1 ||
        chain.maxPasses != 1 || chain.maxFanOut != 1
    ) {
        return Verdict.Fail(FailureIds.NOT_DEEP_EQUAL, "getter mismatch")
    }
    return Verdict.Pass
}

private fun runErrorMessageTests(): Verdict {
    val secret = "SECRET_CALLER_PATH_999"
    val all =
        listOf(
            CompilerSourceMapException.InvalidPositionException(),
            CompilerSourceMapException.InvalidIdentifierException(),
            CompilerSourceMapException.InvalidSpanException(),
            CompilerSourceMapException.InvalidPassNameException(),
            CompilerSourceMapException.ConflictingMappingException(),
            CompilerSourceMapException.BudgetExceededException(),
        )
    for (ex in all) {
        val msg = ex.message
        if (msg.isNullOrEmpty() || secret in msg) {
            return Verdict.Fail(FailureIds.NOT_DEEP_EQUAL, "bad error message")
        }
    }
    return Verdict.Pass
}

private fun runPropertyTests(): Verdict {
    val rng = SplitMix64(0xC5A0_0001_2027L)
    for (i in 0 until PBT_CASES) {
        val line = 1 + nextBound(rng, 10_000)
        val col = 1 + nextBound(rng, 1_000)
        val len = nextBound(rng, 500)
        val astId = nextBound(rng, 10_000)
        val ir0 = nextBound(rng, 10_000)
        val ir1 = nextBound(rng, 10_000)
        val mcOff = nextBound(rng, 100_000)
        val mcLen = 1 + nextBound(rng, 256)

        val pos = SourcePosition("p$i.src", line, col, len)
        val chain = SourceMapChain()
        chain.sourceToAst.add(pos, astId)
        chain.astToIr.add(astId, listOf(ir0))
        val pass = IrToIr("opt$i")
        pass.addMapping(ir0, listOf(ir1))
        chain.addOptimizerPass(pass)
        val mc = IrToMachineCode()
        mc.add(ir1, mcOff, mcLen)
        chain.irToMachineCode = mc

        val fwd = chain.sourceToMc(pos)
        if (fwd == null || fwd.size != 1 || fwd[0].irId != ir1) {
            return Verdict.Fail(FailureIds.NOT_DEEP_EQUAL, "pbt forward mismatch")
        }
        val rev = chain.mcToSource(mcOff + nextBound(rng, mcLen))
        if (pos != rev) {
            return Verdict.Fail(FailureIds.NOT_DEEP_EQUAL, "pbt reverse mismatch")
        }
    }
    return Verdict.Pass
}

private fun runFuzzLoop(): Verdict {
    val rng = SplitMix64(0xF022_C5A0_0001L)
    for (i in 0 until FUZZ_ITERS) {
        try {
            when (nextBound(rng, 4)) {
                0 -> {
                    val f = if (i % 5 == 0) "\uD800" else "f"
                    SourcePosition(f, nextBound(rng, 3) - 1, nextBound(rng, 3) - 1, nextBound(rng, 3) - 1)
                }
                1 -> {
                    val mc = IrToMachineCode()
                    val off = if (i % 2 == 0) Constants.MAX_SAFE_INT32 - nextBound(rng, 8) else nextBound(rng, 3) - 1
                    mc.add(nextBound(rng, 4) - 1, off, nextBound(rng, 16) - 1)
                }
                2 -> {
                    val seg = IrToIr(if (i % 7 == 0) "" else "pass")
                    val id = nextBound(rng, 4) - 1
                    seg.addDeletion(id)
                    if (i % 3 == 0) seg.addMapping(id, listOf(1))
                }
                else -> SourceToAst().lookupByNodeId(nextBound(rng, 3) - 1)
            }
        } catch (_: CompilerSourceMapException) {
            // Only typed CompilerSourceMapException is allowed.
        }
    }
    return Verdict.Pass
}
