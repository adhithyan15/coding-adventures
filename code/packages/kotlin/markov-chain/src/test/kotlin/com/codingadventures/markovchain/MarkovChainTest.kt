package com.codingadventures.markovchain

import com.codingadventures.testbootstrap.corpusjson.StrictJson
import com.codingadventures.testbootstrap.prng.SplitMix64
import com.codingadventures.testbootstrapkt.l0.FailureIds
import com.codingadventures.testbootstrapkt.l0.L0Runner
import com.codingadventures.testbootstrapkt.l0.Suite
import com.codingadventures.testbootstrapkt.l0.Verdict
import java.io.IOException
import java.nio.file.Files
import java.nio.file.Path
import kotlin.math.abs
import kotlin.system.exitProcess

private val CORPUS_PATH: Path = Path.of("../../../specs/fixtures/markov-chain-v1/cases.json")
private const val PBT_CASES: Int = 200
private const val FUZZ_ITERS: Int = 10_000

fun main(args: Array<String>) {
    val suite = Suite()
    suite.add("corpus/markov-chain-v1") { runCorpus() }
    suite.add("security/null-and-unicode-scalars") { runNullAndUnicodeTests() }
    suite.add("security/atomic-resource-limits") { runLimitTests() }
    suite.add("security/ergodicity-and-edge-cases") { runErgodicityTests() }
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

private fun asDouble(obj: Any?): Double = (obj as StrictJson.JsonNumber).text().toDouble()

private fun asString(obj: Any?): String = obj as String

private fun asStringList(obj: Any?): List<String> = asList(obj).map { asString(it) }

private fun asDoubleList(obj: Any?): List<Double> = obj?.let { asList(it).map { d -> asDouble(d) } } ?: emptyList()

private fun buildChain(c: Map<String, Any?>): MarkovChain {
    val order = asInt(c["order"])
    val smoothing = asDouble(c["smoothing"])
    val init = c["initial_states"]?.let { asStringList(it) } ?: emptyList()
    val mc = MarkovChain(order, smoothing, init)
    c["train_sequences"]?.let { seqs ->
        for (seq in asList(seqs)) mc.train(asStringList(seq))
    }
    c["train_strings"]?.let { strs ->
        for (s in asList(strs)) mc.trainString(asString(s))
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
    if (cases.size != 37) {
        return Verdict.Fail(FailureIds.CORPUS_MALFORMED, "expected 37 corpus vectors")
    }
    for (rawCase in cases) {
        val v = runOneCase(asMap(rawCase))
        if (v !is Verdict.Pass) return v
    }
    return Verdict.Pass
}

private fun runOneCase(c: Map<String, Any?>): Verdict {
    val id = asString(c["id"])
    val op = asString(c["operation"])
    val outcome = asString(c["outcome"])
    val tol = c["tolerance"]?.let { asDouble(it) } ?: 1.0e-9

    try {
        if (op == "construct") {
            buildChain(c)
            return if (outcome == "error") Verdict.Fail(FailureIds.NO_ERROR, "$id expected error") else Verdict.Pass
        }
        val mc = buildChain(c)
        val actual: Any =
            when (op) {
                "states" -> mc.states()
                "probability" -> mc.probability(asStringList(c["context"]), asString(c["target"]))
                "next_state" -> mc.nextStateWithDraw(asStringList(c["context"]), asDouble(c["draw"]))
                "generate" -> mc.generateWithDraws(asStringList(c["context"]), asInt(c["length"]), asDoubleList(c["draws"]))
                "generate_string" -> mc.generateStringWithDraws(asString(c["seed_string"]), asInt(c["length"]), asDoubleList(c["draws"]))
                "stationary_distribution" -> mc.stationaryDistribution()
                "stationary_context_distribution" -> mc.stationaryContextDistribution()
                else -> return Verdict.Fail(FailureIds.CORPUS_MALFORMED, "unknown op: $op")
            }
        if (outcome == "error") {
            return Verdict.Fail(FailureIds.NO_ERROR, "$id expected error")
        }
        return verifyExpected(id, op, c["expected"], actual, tol)
    } catch (ex: MarkovChainException) {
        if (outcome != "error") {
            return Verdict.Fail(FailureIds.WRONG_ERROR, "$id unexpected error: ${ex.kind.wireName}")
        }
        if (asString(c["error_kind"]) != ex.kind.wireName) {
            return Verdict.Fail(FailureIds.WRONG_ERROR, "$id wrong error kind")
        }
        return Verdict.Pass
    }
}

@Suppress("UNCHECKED_CAST")
private fun verifyExpected(id: String, op: String, expected: Any?, actual: Any, tol: Double): Verdict =
    when (op) {
        "states", "generate" ->
            if (asStringList(expected) == actual) Verdict.Pass else Verdict.Fail(FailureIds.NOT_DEEP_EQUAL, "$id list mismatch")
        "next_state", "generate_string" ->
            if (asString(expected) == actual) Verdict.Pass else Verdict.Fail(FailureIds.NOT_DEEP_EQUAL, "$id string mismatch")
        "probability" ->
            if (abs(asDouble(expected) - (actual as Double)) <= tol) Verdict.Pass else Verdict.Fail(FailureIds.NOT_DEEP_EQUAL, "$id prob mismatch")
        "stationary_distribution" -> {
            val expMap = asMap(expected)
            val actMap = actual as Map<String, Double>
            if (expMap.size != actMap.size) {
                Verdict.Fail(FailureIds.NOT_DEEP_EQUAL, "$id dist size mismatch")
            } else {
                var ok = true
                for ((k, v) in expMap) {
                    val av = actMap[k]
                    if (av == null || abs(asDouble(v) - av) > tol) ok = false
                }
                if (ok) Verdict.Pass else Verdict.Fail(FailureIds.NOT_DEEP_EQUAL, "$id dist value mismatch")
            }
        }
        "stationary_context_distribution" -> {
            val expList = asList(expected)
            val actMap = actual as Map<List<String>, Double>
            if (expList.size != actMap.size) {
                Verdict.Fail(FailureIds.NOT_DEEP_EQUAL, "$id ctx dist size mismatch")
            } else {
                var ok = true
                for (item in expList) {
                    val em = asMap(item)
                    val av = actMap[asStringList(em["context"])]
                    if (av == null || abs(asDouble(em["probability"]) - av) > tol) ok = false
                }
                if (ok) Verdict.Pass else Verdict.Fail(FailureIds.NOT_DEEP_EQUAL, "$id ctx dist value mismatch")
            }
        }
        else -> Verdict.Fail(FailureIds.CORPUS_MALFORMED, "unknown op: $op")
    }

private fun assertThrowsKind(label: String, expected: ErrorKind, block: () -> Unit): Verdict {
    try {
        block()
    } catch (ex: MarkovChainException) {
        return if (ex.kind == expected) Verdict.Pass else Verdict.Fail(FailureIds.WRONG_ERROR, "$label wrong error kind")
    }
    return Verdict.Fail(FailureIds.NO_ERROR, "$label did not throw")
}

private fun runNullAndUnicodeTests(): Verdict {
    val mc = MarkovChain(1, 0.0)
    mc.trainString("\u0000\uD83D\uDE00\u0000\uFF00\u0000")
    if (mc.states() != listOf("\u0000", "\uD83D\uDE00", "\uFF00")) {
        return Verdict.Fail(FailureIds.NOT_DEEP_EQUAL, "insertion order or astral split failed")
    }
    if (mc.nextStateWithDraw(listOf("\u0000"), 0.0) != "\uFF00") {
        return Verdict.Fail(FailureIds.NOT_DEEP_EQUAL, "unicode scalar sort failed")
    }
    if (mc.nextStateWithDraw(listOf("\u0000"), 0.99) != "\uD83D\uDE00") {
        return Verdict.Fail(FailureIds.NOT_DEEP_EQUAL, "unicode scalar upper draw failed")
    }
    if (mc.order != 1 || mc.smoothing != 0.0) {
        return Verdict.Fail(FailureIds.NOT_DEEP_EQUAL, "getters mismatch")
    }
    val checks =
        listOf(
            assertThrowsKind("null init", ErrorKind.UNKNOWN_STATE) { MarkovChain(1, 0.0, null) },
            assertThrowsKind("null elem init", ErrorKind.UNKNOWN_STATE) { MarkovChain(1, 0.0, listOf("a", null)) },
            assertThrowsKind("null train", ErrorKind.UNKNOWN_STATE) { mc.train(null) },
            assertThrowsKind("null token", ErrorKind.UNKNOWN_STATE) { mc.train(listOf("a", null)) },
            assertThrowsKind("null trainString", ErrorKind.UNKNOWN_STATE) { mc.trainString(null) },
            assertThrowsKind("null ctx", ErrorKind.UNKNOWN_STATE) { mc.rowDistribution(null) },
            assertThrowsKind("null ctx elem", ErrorKind.UNKNOWN_STATE) { mc.rowDistribution(listOf(null)) },
            assertThrowsKind("null target", ErrorKind.UNKNOWN_STATE) { mc.probability(listOf("a"), null) },
            assertThrowsKind("null seed", ErrorKind.UNKNOWN_STATE) { mc.generateWithDraws(null, 2, listOf(0.0)) },
            assertThrowsKind("null seed elem", ErrorKind.UNKNOWN_STATE) { mc.generateWithDraws(listOf(null), 2, listOf(0.0)) },
            assertThrowsKind("null seedString", ErrorKind.UNKNOWN_STATE) { mc.generateStringWithDraws(null, 2, listOf(0.0)) },
            assertThrowsKind("null draws", ErrorKind.INVALID_DRAW) { mc.generateWithDraws(listOf("\u0000"), 2, null) },
            assertThrowsKind("null draw elem", ErrorKind.INVALID_DRAW) { mc.generateWithDraws(listOf("\u0000"), 2, listOf(null)) },
            assertThrowsKind("ctx too long", ErrorKind.UNKNOWN_STATE) { mc.rowDistribution(listOf("a", "b")) },
            assertThrowsKind("ctx too short", ErrorKind.SEED_TOO_SHORT) { mc.rowDistribution(emptyList()) },
            assertThrowsKind("train too short", ErrorKind.SEED_TOO_SHORT) { mc.train(listOf("a")) },
            assertThrowsKind("NaN smoothing", ErrorKind.INVALID_SMOOTHING) { MarkovChain(1, Double.NaN) },
            assertThrowsKind("huge smoothing", ErrorKind.INVALID_SMOOTHING) { MarkovChain(1, 2.0e6) },
            assertThrowsKind("order 33", ErrorKind.INVALID_ORDER) { MarkovChain(33, 0.0) },
            assertThrowsKind("draw 1.0", ErrorKind.INVALID_DRAW) { mc.nextStateWithDraw(listOf("\u0000"), 1.0) },
        )
    for (v in checks) {
        if (v !is Verdict.Pass) return v
    }
    return Verdict.Pass
}

private fun runLimitTests(): Verdict {
    val tooMany = List(Constants.MAX_STATES + 1) { "S$it" }
    val v1 = assertThrowsKind("init MAX_STATES", ErrorKind.RESOURCE_LIMIT_EXCEEDED) { MarkovChain(1, 0.0, tooMany) }
    if (v1 !is Verdict.Pass) return v1
    val mc1 = MarkovChain(1, 0.0)
    mc1.train(listOf("KEEP", "KEEP"))
    val v2 = assertThrowsKind("train MAX_STATES", ErrorKind.RESOURCE_LIMIT_EXCEEDED) { mc1.train(tooMany) }
    if (v2 !is Verdict.Pass || mc1.states() != listOf("KEEP")) {
        return Verdict.Fail(FailureIds.NOT_DEEP_EQUAL, "train MAX_STATES not atomic")
    }
    val tooLong = List(Constants.MAX_SEQUENCE_LENGTH + 1) { "A" }
    val v3 = assertThrowsKind("train MAX_SEQ", ErrorKind.RESOURCE_LIMIT_EXCEEDED) { mc1.train(tooLong) }
    if (v3 !is Verdict.Pass) return v3
    val v4 = assertThrowsKind("gen MAX_LEN", ErrorKind.RESOURCE_LIMIT_EXCEEDED) {
        mc1.generateWithDraws(listOf("KEEP"), Constants.MAX_GENERATE_LENGTH + 1, emptyList())
    }
    if (v4 !is Verdict.Pass) return v4
    val v5 = assertThrowsKind("gen MAX_SEED", ErrorKind.RESOURCE_LIMIT_EXCEEDED) {
        mc1.generateWithDraws(tooLong, 1, emptyList())
    }
    if (v5 !is Verdict.Pass) return v5
    val mc2 = MarkovChain(2, 0.0)
    val batch0 = ArrayList<String>(40_000)
    for (a in 0 until 100) {
        for (b in 0 until 200) {
            batch0.add("P$a")
            batch0.add("Q$b")
        }
    }
    mc2.train(batch0)
    val batch1 = ArrayList<String>(40_000)
    for (a in 100 until 200) {
        for (b in 0 until 200) {
            batch1.add("P$a")
            batch1.add("Q$b")
        }
    }
    return assertThrowsKind("train MAX_CONTEXTS", ErrorKind.RESOURCE_LIMIT_EXCEEDED) { mc2.train(batch1) }
}

private fun runErgodicityTests(): Verdict {
    val emptySmooth = MarkovChain(1, 0.5)
    if (emptySmooth.rowDistribution(listOf("A")).isNotEmpty()) {
        return Verdict.Fail(FailureIds.NOT_DEEP_EQUAL, "empty smooth row")
    }
    val v1 = assertThrowsKind("empty stationary", ErrorKind.NOT_ERGODIC) { emptySmooth.stationaryDistribution() }
    if (v1 !is Verdict.Pass) return v1
    val order2 = MarkovChain(2, 0.0)
    order2.trainString("abaabaabaaa")
    val v2 = assertThrowsKind("order2 stationaryDistribution", ErrorKind.INVALID_ORDER) { order2.stationaryDistribution() }
    if (v2 !is Verdict.Pass) return v2
    val transientRoot = MarkovChain(1, 0.0)
    transientRoot.train(listOf("R", "A", "B", "A", "A", "B"))
    val v3 = assertThrowsKind("transient root", ErrorKind.NOT_ERGODIC) { transientRoot.stationaryDistribution() }
    if (v3 !is Verdict.Pass) return v3
    val openCtx = MarkovChain(2, 0.0)
    openCtx.trainString("abca")
    val v4 = assertThrowsKind("open order2 ctx", ErrorKind.NOT_ERGODIC) { openCtx.stationaryContextDistribution() }
    if (v4 !is Verdict.Pass) return v4
    val prefixChain = MarkovChain(1, 0.0)
    prefixChain.train(listOf("ab", "a", "ab", "ab"))
    if (prefixChain.nextStateWithDraw(listOf("ab"), 0.0) != "a") {
        return Verdict.Fail(FailureIds.NOT_DEEP_EQUAL, "prefix scalar sort")
    }
    val sm = MarkovChain(1, 1.0)
    sm.train(listOf("A", "B"))
    if (abs(sm.probability(listOf("A"), "B") - (2.0 / 3.0)) > 1.0e-9) {
        return Verdict.Fail(FailureIds.NOT_DEEP_EQUAL, "smoothing prob mismatch")
    }
    if (sm.probability(listOf("UNKNOWN_Z"), "A") != 0.0) {
        return Verdict.Fail(FailureIds.NOT_DEEP_EQUAL, "smoothed unknown state must return 0")
    }
    val v5 = assertThrowsKind("smoothed unknown nextState", ErrorKind.UNKNOWN_STATE) {
        sm.nextStateWithDraw(listOf("UNKNOWN_Z"), 0.0)
    }
    if (v5 !is Verdict.Pass) return v5
    val smKnown = MarkovChain(1, 1.0, listOf("A", "B"))
    if (abs(smKnown.probability(listOf("A"), "B") - 0.5) > 1.0e-9) {
        return Verdict.Fail(FailureIds.NOT_DEEP_EQUAL, "smoothed known unobserved state uniform")
    }
    val smOrder2 = MarkovChain(2, 1.0)
    smOrder2.train(listOf("A", "B", "A"))
    if (smOrder2.rowDistribution(listOf("B", "B")).isNotEmpty()) {
        return Verdict.Fail(FailureIds.NOT_DEEP_EQUAL, "smoothed unobserved order-2 ctx must be empty")
    }
    val tm1 = sm.transitionMatrix()
    val tm2 = order2.transitionMatrix()
    if (tm1.size != 2 || tm2.size != 3 || listOf("A") !in tm1) {
        return Verdict.Fail(FailureIds.NOT_DEEP_EQUAL, "transitionMatrix size mismatch")
    }
    val slow = MarkovChain(1, 1.0e-5)
    slow.train(listOf("A", "A"))
    slow.train(listOf("B", "B"))
    slow.train(listOf("B", "B"))
    return assertThrowsKind("non-convergent power iteration", ErrorKind.NOT_ERGODIC) { slow.stationaryDistribution() }
}

private fun runErrorMessageTests(): Verdict {
    val secret = "SECRET_STATE_XYZ_999"
    val all =
        listOf(
            MarkovChainException.InvalidOrderException(),
            MarkovChainException.InvalidSmoothingException(),
            MarkovChainException.InvalidLengthException(),
            MarkovChainException.InvalidDrawException(),
            MarkovChainException.SeedTooShortException(),
            MarkovChainException.UnknownStateException(),
            MarkovChainException.NotErgodicException(),
            MarkovChainException.ResourceLimitExceededException(),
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
    val rng = SplitMix64(0xD280_0001_2027L)
    val alpha = listOf("A", "B", "C")
    for (i in 0 until PBT_CASES) {
        val smoothing = 0.1 + nextBound(rng, 20) * 0.05
        val mc = MarkovChain(1, smoothing)
        val len = 4 + nextBound(rng, 24)
        val seq = List(len) { alpha[nextBound(rng, alpha.size)] }
        mc.train(seq)
        val row = mc.rowDistribution(listOf(mc.states()[0]))
        if (abs(row.values.sum() - 1.0) > 1.0e-9) {
            return Verdict.Fail(FailureIds.NOT_DEEP_EQUAL, "row sum != 1")
        }
        val pi = mc.stationaryDistribution()
        for (target in mc.states()) {
            var lhs = 0.0
            for (src in mc.states()) {
                lhs += (pi[src] ?: 0.0) * mc.probability(listOf(src), target)
            }
            if (abs(lhs - (pi[target] ?: 0.0)) > 1.0e-7) {
                return Verdict.Fail(FailureIds.NOT_DEEP_EQUAL, "stationary balance failed")
            }
        }
    }
    return Verdict.Pass
}

private fun runFuzzLoop(): Verdict {
    val rng = SplitMix64(0xF022_D280_0001L)
    val mc = MarkovChain(2, 0.0)
    mc.trainString("ababa")
    for (i in 0 until FUZZ_ITERS) {
        try {
            when (nextBound(rng, 4)) {
                0 -> MarkovChain(nextBound(rng, 40) - 2, (nextBound(rng, 5) - 2) * 1.0)
                1 -> mc.nextStateWithDraw(listOf("a", "b"), (nextBound(rng, 6) - 1) * 0.4)
                2 -> mc.generateWithDraws(listOf("a"), nextBound(rng, 5) - 1, emptyList())
                else -> mc.probability(listOf("x", "y"), "z")
            }
        } catch (_: MarkovChainException) {
            // Only typed MarkovChainException is allowed.
        }
    }
    return Verdict.Pass
}
