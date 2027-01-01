package com.codingadventures.starlarkcompiler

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

private val CORPUS_PATH: Path = Path.of("../../../specs/fixtures/starlark-opcode-provider-v1/cases.json")
private const val PBT_CASES: Int = 200
private const val FUZZ_ITERS: Int = 10_000

fun main(args: Array<String>) {
    val suite = Suite()
    suite.add("corpus/starlark-opcode-provider-v1") { runCorpus() }
    suite.add("security/null-and-checked-errors") { runNullAndCheckedTests() }
    suite.add("security/fresh-map-ownership") { runFreshMapTests() }
    suite.add("security/high-nibble-and-holes") { runNibbleAndHoleTests() }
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

private fun runCorpus(): Verdict {
    val bytes =
        try {
            Files.readAllBytes(CORPUS_PATH)
        } catch (_: IOException) {
            return Verdict.Fail(FailureIds.CORPUS_MALFORMED, "failed to read corpus")
        }
    val doc = asMap(StrictJson.parse(bytes))
    if (asInt(doc["schema_version"]) != Constants.SCHEMA_VERSION ||
        Constants.PROFILE_ID != asString(doc["profile"])
    ) {
        return Verdict.Fail(FailureIds.CORPUS_MALFORMED, "unexpected schema/profile")
    }

    val opcodes = asList(doc["opcodes"])
    if (opcodes.size != Constants.EXPECTED_OPCODE_COUNT ||
        StarlarkOpcodes.allOps().size != Constants.EXPECTED_OPCODE_COUNT
    ) {
        return Verdict.Fail(FailureIds.NOT_DEEP_EQUAL, "opcode count mismatch")
    }
    for (raw in opcodes) {
        val m = asMap(raw)
        val b = asInt(m["byte"])
        val sym = asString(m["symbol"])
        val cat = asString(m["category"])
        val op = StarlarkOpcodes.opFromByteChecked(b)
        if (sym != StarlarkOpcodes.opSymbol(op) ||
            StarlarkOpcodes.opByte(op) != b ||
            cat != StarlarkOpcodes.opCategory(op).id ||
            cat != op.category.toString() ||
            sym != op.toString() ||
            StarlarkOpcodes.opFromSymbolChecked(sym) != op ||
            StarlarkOpcodes.opFromSymbol(sym) != op
        ) {
            return Verdict.Fail(FailureIds.NOT_DEEP_EQUAL, "opcode mismatch for $sym")
        }
    }

    val decode = asList(doc["decode"])
    if (decode.size != Constants.EXPECTED_DECODE_COUNT) {
        return Verdict.Fail(FailureIds.CORPUS_MALFORMED, "decode count mismatch")
    }
    var holes = 0
    for (raw in decode) {
        val m = asMap(raw)
        val b = asInt(m["byte"])
        val op = StarlarkOpcodes.opFromByte(b)
        val cat = StarlarkOpcodes.opCategoryFromByte(b)
        if (m["symbol"] == null) {
            if (op != null || cat != null) {
                return Verdict.Fail(FailureIds.NOT_DEEP_EQUAL, "expected hole at $b")
            }
            holes += 1
        } else {
            if (op == null || cat == null || asString(m["symbol"]) != op.symbol || asString(m["category"]) != cat.id) {
                return Verdict.Fail(FailureIds.NOT_DEEP_EQUAL, "decode mismatch at $b")
            }
        }
    }
    if (holes != Constants.EXPECTED_HOLE_COUNT) {
        return Verdict.Fail(FailureIds.NOT_DEEP_EQUAL, "hole count mismatch")
    }

    val operators = asMap(doc["operators"])
    var totalOps = 0
    totalOps += checkGroup(asList(operators["binary"]), "binary", Constants.EXPECTED_BINARY_COUNT)
    totalOps += checkGroup(asList(operators["compare"]), "compare", Constants.EXPECTED_COMPARE_COUNT)
    totalOps += checkGroup(asList(operators["augmented_assign"]), "augmented_assign", Constants.EXPECTED_AUGMENTED_ASSIGN_COUNT)
    totalOps += checkGroup(asList(operators["unary"]), "unary", Constants.EXPECTED_UNARY_COUNT)
    if (totalOps != Constants.EXPECTED_OPERATOR_COUNT) {
        return Verdict.Fail(FailureIds.NOT_DEEP_EQUAL, "operator mapping mismatch")
    }

    val unknowns = asList(doc["unknown_lookups"])
    if (unknowns.size != Constants.EXPECTED_UNKNOWN_LOOKUP_COUNT) {
        return Verdict.Fail(FailureIds.CORPUS_MALFORMED, "unknown lookup count mismatch")
    }
    for (raw in unknowns) {
        val m = asMap(raw)
        val group = asString(m["group"])
        val opr = asString(m["operator"])
        if (lookupNullable(group, opr) != null) {
            return Verdict.Fail(FailureIds.NOT_DEEP_EQUAL, "expected null for unknown op")
        }
        try {
            lookupChecked(group, opr)
            return Verdict.Fail(FailureIds.NO_ERROR, "expected UnknownOperatorException")
        } catch (_: StarlarkOpcodeException.UnknownOperatorException) {
            // ok
        }
    }
    return Verdict.Pass
}

private fun checkGroup(entries: List<Any?>, group: String, expectedCount: Int): Int {
    if (entries.size != expectedCount) return -1
    for (raw in entries) {
        val m = asMap(raw)
        val opr = asString(m["operator"])
        val sym = asString(m["symbol"])
        val op = lookupChecked(group, opr)
        if (lookupNullable(group, opr) != op || sym != op.symbol) return -1
    }
    return entries.size
}

private fun lookupNullable(group: String, opr: String): Op? =
    when (group) {
        "binary" -> StarlarkOpcodes.binaryOpcode(opr)
        "compare" -> StarlarkOpcodes.compareOpcode(opr)
        "augmented_assign" -> StarlarkOpcodes.augmentedAssignOpcode(opr)
        "unary" -> StarlarkOpcodes.unaryOpcode(opr)
        else -> error("unknown group: $group")
    }

private fun lookupChecked(group: String, opr: String): Op =
    when (group) {
        "binary" -> StarlarkOpcodes.binaryOpcodeChecked(opr)
        "compare" -> StarlarkOpcodes.compareOpcodeChecked(opr)
        "augmented_assign" -> StarlarkOpcodes.augmentedAssignOpcodeChecked(opr)
        "unary" -> StarlarkOpcodes.unaryOpcodeChecked(opr)
        else -> error("unknown group: $group")
    }

private fun assertThrowsKind(label: String, expected: ErrorKind, block: () -> Unit): Verdict {
    try {
        block()
    } catch (ex: StarlarkOpcodeException) {
        return if (ex.kind == expected) Verdict.Pass else Verdict.Fail(FailureIds.WRONG_ERROR, "$label wrong error kind")
    }
    return Verdict.Fail(FailureIds.NO_ERROR, "$label did not throw")
}

private fun runNullAndCheckedTests(): Verdict {
    if (StarlarkOpcodes.opFromByte(-1) != null ||
        StarlarkOpcodes.opFromByte(Constants.MAX_BYTE_VALUE + 1) != null ||
        StarlarkOpcodes.opFromSymbol(null) != null ||
        StarlarkOpcodes.opFromSymbol("NoSuchOp") != null ||
        StarlarkOpcodes.binaryOpcode(null) != null ||
        StarlarkOpcodes.compareOpcode(null) != null ||
        StarlarkOpcodes.augmentedAssignOpcode(null) != null ||
        StarlarkOpcodes.unaryOpcode(null) != null
    ) {
        return Verdict.Fail(FailureIds.NOT_DEEP_EQUAL, "nullable lookup should return null")
    }
    val checks =
        listOf(
            assertThrowsKind("invalid byte low", ErrorKind.INVALID_BYTE) { StarlarkOpcodes.opFromByteChecked(-1) },
            assertThrowsKind("invalid byte hole", ErrorKind.INVALID_BYTE) { StarlarkOpcodes.opFromByteChecked(0x00) },
            assertThrowsKind("null sym", ErrorKind.INVALID_INPUT) { StarlarkOpcodes.opFromSymbolChecked(null) },
            assertThrowsKind("unknown sym", ErrorKind.UNKNOWN_SYMBOL) { StarlarkOpcodes.opFromSymbolChecked("Nope") },
            assertThrowsKind("null opByte", ErrorKind.INVALID_INPUT) { StarlarkOpcodes.opByte(null) },
            assertThrowsKind("null opSymbol", ErrorKind.INVALID_INPUT) { StarlarkOpcodes.opSymbol(null) },
            assertThrowsKind("null opCategory", ErrorKind.INVALID_INPUT) { StarlarkOpcodes.opCategory(null) },
            assertThrowsKind("null bin op", ErrorKind.INVALID_INPUT) { StarlarkOpcodes.binaryOpcodeChecked(null) },
        )
    for (v in checks) {
        if (v !is Verdict.Pass) return v
    }
    return Verdict.Pass
}

private fun runFreshMapTests(): Verdict {
    val ops1 = StarlarkOpcodes.allOps()
    ops1.clear()
    if (StarlarkOpcodes.allOps().size != Constants.EXPECTED_OPCODE_COUNT) {
        return Verdict.Fail(FailureIds.NOT_DEEP_EQUAL, "allOps not fresh")
    }
    val bin = StarlarkOpcodes.binaryOpMap()
    bin["FAKE"] = Op.HALT
    if (StarlarkOpcodes.binaryOpMap().size != Constants.EXPECTED_BINARY_COUNT) {
        return Verdict.Fail(FailureIds.NOT_DEEP_EQUAL, "binaryOpMap not fresh")
    }
    val cmp = StarlarkOpcodes.compareOpMap()
    cmp.clear()
    if (StarlarkOpcodes.compareOpMap().size != Constants.EXPECTED_COMPARE_COUNT) {
        return Verdict.Fail(FailureIds.NOT_DEEP_EQUAL, "compareOpMap not fresh")
    }
    val aug = StarlarkOpcodes.augmentedAssignMap()
    aug.clear()
    if (StarlarkOpcodes.augmentedAssignMap().size != Constants.EXPECTED_AUGMENTED_ASSIGN_COUNT) {
        return Verdict.Fail(FailureIds.NOT_DEEP_EQUAL, "augmentedAssignMap not fresh")
    }
    val un = StarlarkOpcodes.unaryOpMap()
    un.clear()
    if (StarlarkOpcodes.unaryOpMap().size != Constants.EXPECTED_UNARY_COUNT) {
        return Verdict.Fail(FailureIds.NOT_DEEP_EQUAL, "unaryOpMap not fresh")
    }
    return Verdict.Pass
}

private fun runNibbleAndHoleTests(): Verdict {
    if (OpCategory.entries.size != Constants.EXPECTED_CATEGORY_COUNT) {
        return Verdict.Fail(FailureIds.NOT_DEEP_EQUAL, "category count mismatch")
    }
    for (op in StarlarkOpcodes.allOps()) {
        val highNibble = (op.byteValue ushr Constants.HIGH_NIBBLE_SHIFT) and 0xF
        if (highNibble != op.category.nibble) {
            return Verdict.Fail(FailureIds.NOT_DEEP_EQUAL, "high nibble mismatch for ${op.symbol}")
        }
    }
    return Verdict.Pass
}

private fun runErrorMessageTests(): Verdict {
    val secret = "SECRET_OP_SYMBOL_999"
    val all =
        listOf(
            StarlarkOpcodeException.InvalidByteException(),
            StarlarkOpcodeException.UnknownSymbolException(),
            StarlarkOpcodeException.UnknownOperatorException(),
            StarlarkOpcodeException.InvalidInputException(),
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
    val rng = SplitMix64(0x57A0_0001_2027L)
    val all = StarlarkOpcodes.allOps()
    for (i in 0 until PBT_CASES) {
        val op = all[nextBound(rng, all.size)]
        if (StarlarkOpcodes.opFromByte(op.byteValue) != op ||
            StarlarkOpcodes.opFromSymbol(op.symbol) != op ||
            StarlarkOpcodes.opCategoryFromByte(op.byteValue) != op.category
        ) {
            return Verdict.Fail(FailureIds.NOT_DEEP_EQUAL, "pbt roundtrip mismatch")
        }
    }
    return Verdict.Pass
}

private fun runFuzzLoop(): Verdict {
    val rng = SplitMix64(0xF022_57A0_0001L)
    for (i in 0 until FUZZ_ITERS) {
        try {
            when (nextBound(rng, 3)) {
                0 -> {
                    val b = nextBound(rng, 400) - 70
                    val op = StarlarkOpcodes.opFromByte(b)
                    if (op != null && StarlarkOpcodes.opByte(op) != b) {
                        return Verdict.Fail(FailureIds.NOT_DEEP_EQUAL, "fuzz byte mismatch")
                    }
                    StarlarkOpcodes.opFromByteChecked(b)
                }
                1 -> StarlarkOpcodes.opFromSymbolChecked("fuzz_$i")
                else -> StarlarkOpcodes.binaryOpcodeChecked("?$i")
            }
        } catch (_: StarlarkOpcodeException) {
            // Only typed StarlarkOpcodeException is allowed.
        }
    }
    return Verdict.Pass
}
