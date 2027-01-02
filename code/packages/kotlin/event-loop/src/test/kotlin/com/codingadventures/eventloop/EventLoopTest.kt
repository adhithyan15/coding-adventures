package com.codingadventures.eventloop

import com.codingadventures.testbootstrap.corpusjson.StrictJson
import com.codingadventures.testbootstrap.prng.SplitMix64
import com.codingadventures.testbootstrapkt.l0.FailureIds
import com.codingadventures.testbootstrapkt.l0.L0Runner
import com.codingadventures.testbootstrapkt.l0.Suite
import com.codingadventures.testbootstrapkt.l0.Verdict
import java.io.IOException
import java.nio.file.Files
import java.nio.file.Path
import java.util.Collections
import java.util.concurrent.atomic.AtomicInteger
import kotlin.system.exitProcess

private val CORPUS_PATH: Path = Path.of("../../../specs/fixtures/event-loop-v1/cases.json")
private const val PBT_CASES: Int = 200
private const val FUZZ_ITERS: Int = 10_000

fun main(args: Array<String>) {
    val suite = Suite()
    suite.add("corpus/event-loop-v1") { runCorpus() }
    suite.add("security/null-and-callback-guards") { runNullTests() }
    suite.add("security/resource-and-budget-limits") { runLimitTests() }
    suite.add("security/snapshot-and-reset") { runSnapshotAndResetTests() }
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
    val cases = asList(doc["cases"])
    if (cases.size != 26) {
        return Verdict.Fail(FailureIds.CORPUS_MALFORMED, "expected 26 corpus vectors")
    }
    for (rawCase in cases) {
        val v = runOneCase(asMap(rawCase))
        if (v !is Verdict.Pass) return v
    }
    return Verdict.Pass
}

private fun runOneCase(c: Map<String, Any?>): Verdict {
    val id = asString(c["id"])
    val outcome = asString(c["outcome"])
    val emitIdle = c["emit_idle"] == true
    val maxIterations = asInt(c["max_iterations"])
    val runs = c["runs"]?.let { asInt(it) } ?: 1
    val stopBeforeRun = c["stop_before_run"] == true
    val stopPollSource = c["stop_on_poll_source"]?.let { asString(it) }
    val stopPollIndex = c["stop_on_poll_index"]?.let { asInt(it) }

    val trace = mutableListOf<String>()
    val loop = if (emitIdle) EventLoop<String> { trace.add("idle") } else EventLoop()
    val handle = loop.stopHandle()

    for (rawSrc in asList(c["sources"])) {
        val sm = asMap(rawSrc)
        val name = asString(sm["name"])
        val polls = asList(sm["polls"]).map { rawPoll -> asList(rawPoll).map { asString(it) } }
        val idx = AtomicInteger(0)
        loop.addSource {
            val i = idx.getAndIncrement()
            trace.add("poll:$name")
            if (name == stopPollSource && stopPollIndex != null && i == stopPollIndex) {
                loop.stop()
            }
            if (i < polls.size) polls[i] else emptyList()
        }
    }

    for (rawHdl in asList(c["handlers"])) {
        val hm = asMap(rawHdl)
        val name = asString(hm["name"])
        val rules = asList(hm["rules"]).map { asMap(it) }
        loop.onEvent { event ->
            trace.add("dispatch:$name:$event")
            for (rule in rules) {
                if (event == asString(rule["on_event"])) {
                    when (asString(rule["action"])) {
                        "exit" -> return@onEvent ControlFlow.EXIT
                        "stop_handle" -> handle.stop()
                        "stop_self" -> loop.stop()
                    }
                }
            }
            ControlFlow.CONTINUE
        }
    }

    if (stopBeforeRun) {
        loop.stop()
    }

    try {
        for (r in 0 until runs) {
            loop.runBounded(maxIterations)
            if (runs > 1) {
                trace.add("run_end")
            }
        }
        if (outcome == "error") {
            return Verdict.Fail(FailureIds.NO_ERROR, "$id expected error")
        }
        val expectedTrace = asList(c["expected_trace"]).map { asString(it) }
        return if (expectedTrace == trace) Verdict.Pass else Verdict.Fail(FailureIds.NOT_DEEP_EQUAL, "$id trace mismatch")
    } catch (ex: EventLoopException) {
        if (outcome != "error") {
            return Verdict.Fail(FailureIds.WRONG_ERROR, "$id unexpected error")
        }
        return if (asString(c["error_kind"]) == ex.kind.wireName) {
            Verdict.Pass
        } else {
            Verdict.Fail(FailureIds.WRONG_ERROR, "$id wrong error kind")
        }
    }
}

private fun assertThrowsKind(label: String, expected: ErrorKind, block: () -> Unit): Verdict {
    try {
        block()
    } catch (ex: EventLoopException) {
        return if (ex.kind == expected) Verdict.Pass else Verdict.Fail(FailureIds.WRONG_ERROR, "$label wrong error kind")
    }
    return Verdict.Fail(FailureIds.NO_ERROR, "$label did not throw")
}

private fun runNullTests(): Verdict {
    val loop = EventLoop<String>()
    val checks =
        listOf(
            assertThrowsKind("null idle", ErrorKind.INVALID_INPUT) { EventLoop<String>(null) },
            assertThrowsKind("null source", ErrorKind.INVALID_INPUT) { loop.addSource(null) },
            assertThrowsKind("null handler", ErrorKind.INVALID_INPUT) { loop.onEvent(null) },
            assertThrowsKind("null polled list", ErrorKind.INVALID_INPUT) {
                val l = EventLoop<String>()
                l.addSource { null }
                l.runBounded(1)
            },
            assertThrowsKind("null control flow", ErrorKind.INVALID_INPUT) {
                val l = EventLoop<String>()
                l.addSource { listOf("e") }
                l.onEvent { null }
                l.runBounded(1)
            },
        )
    for (v in checks) {
        if (v !is Verdict.Pass) return v
    }
    return Verdict.Pass
}

private fun runLimitTests(): Verdict {
    val sLoop = EventLoop<Int>()
    for (i in 0 until Constants.MAX_SOURCES) {
        sLoop.addSource { emptyList() }
    }
    val v1 = assertThrowsKind("max sources", ErrorKind.MAX_SOURCES_EXCEEDED) { sLoop.addSource { emptyList() } }
    if (v1 !is Verdict.Pass) return v1
    val hLoop = EventLoop<Int>()
    for (i in 0 until Constants.MAX_HANDLERS) {
        hLoop.onEvent { ControlFlow.CONTINUE }
    }
    val v2 = assertThrowsKind("max handlers", ErrorKind.MAX_HANDLERS_EXCEEDED) { hLoop.onEvent { ControlFlow.CONTINUE } }
    if (v2 !is Verdict.Pass) return v2
    val qLoop = EventLoop<Int>()
    val big = Collections.nCopies(Constants.MAX_QUEUE_EVENTS + 1, 1)
    qLoop.addSource { big }
    val v3 = assertThrowsKind("max queue", ErrorKind.MAX_QUEUE_EXCEEDED) { qLoop.runBounded(1) }
    if (v3 !is Verdict.Pass) return v3
    return assertThrowsKind("budget too large", ErrorKind.INVALID_BUDGET) {
        qLoop.runBounded(Constants.MAX_ITERATIONS_LIMIT + 1)
    }
}

private fun runSnapshotAndResetTests(): Verdict {
    val loop = EventLoop<String>()
    val seen = mutableListOf<String>()
    loop.addSource { listOf("a") }
    loop.onEvent { e ->
        seen.add(e)
        loop.onEvent { x ->
            seen.add("late:$x")
            ControlFlow.CONTINUE
        }
        ControlFlow.EXIT
    }
    loop.run()
    return if (seen == listOf("a")) Verdict.Pass else Verdict.Fail(FailureIds.NOT_DEEP_EQUAL, "snapshot isolation failed")
}

private fun runErrorMessageTests(): Verdict {
    val secret = "SECRET_EVENT_999"
    val all =
        listOf(
            EventLoopException.InvalidBudgetException(),
            EventLoopException.MaxSourcesExceededException(),
            EventLoopException.MaxHandlersExceededException(),
            EventLoopException.MaxQueueExceededException(),
            EventLoopException.IterationBudgetExceededException(),
            EventLoopException.InvalidInputException(),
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
    val rng = SplitMix64(0xE100_0001_2027L)
    for (i in 0 until PBT_CASES) {
        val nSrc = 1 + nextBound(rng, 4)
        val nHdl = 1 + nextBound(rng, 3)
        val expected = mutableListOf<String>()
        val actual = mutableListOf<String>()
        val loop = EventLoop<String>()
        val payloads = mutableListOf<List<String>>()
        for (s in 0 until nSrc) {
            val cnt = nextBound(rng, 4)
            val evs = List(cnt) { k -> "S${s}_$k" }
            payloads.add(evs)
            expected.add("poll:$s")
        }
        for (s in 0 until nSrc) {
            for (ev in payloads[s]) {
                for (h in 0 until nHdl) {
                    expected.add("h$h:$ev")
                }
            }
        }
        for (s in 0 until nSrc) {
            loop.addSource {
                actual.add("poll:$s")
                loop.stop()
                payloads[s]
            }
        }
        for (h in 0 until nHdl) {
            loop.onEvent { e ->
                actual.add("h$h:$e")
                ControlFlow.CONTINUE
            }
        }
        loop.runBounded(5)
        if (expected != actual) {
            return Verdict.Fail(FailureIds.NOT_DEEP_EQUAL, "pbt barrier order mismatch")
        }
    }
    return Verdict.Pass
}

private fun runFuzzLoop(): Verdict {
    val rng = SplitMix64(0xF022_E100_0001L)
    for (i in 0 until FUZZ_ITERS) {
        try {
            val loop = EventLoop<Int>()
            val budget = nextBound(rng, 6) - 2
            when (nextBound(rng, 3)) {
                0 -> {
                    loop.addSource { emptyList() }
                    loop.runBounded(budget)
                }
                1 -> {
                    val exitNow = i % 2 == 0
                    loop.addSource { listOf(1, 2) }
                    loop.onEvent { if (exitNow) ControlFlow.EXIT else ControlFlow.CONTINUE }
                    loop.runBounded(budget)
                }
                else -> {
                    loop.stop()
                    loop.runBounded(budget)
                }
            }
        } catch (_: EventLoopException) {
            // Only typed EventLoopException is allowed.
        }
    }
    return Verdict.Pass
}
