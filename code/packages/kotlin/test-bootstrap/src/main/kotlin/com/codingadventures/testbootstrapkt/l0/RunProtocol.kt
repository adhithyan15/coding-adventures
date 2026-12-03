package com.codingadventures.testbootstrapkt.l0

import com.codingadventures.testbootstrap.l0.Ctx as JCtx
import com.codingadventures.testbootstrap.l0.RunOptions as JRunOptions
import com.codingadventures.testbootstrap.l0.Suite as JSuite
import com.codingadventures.testbootstrapkt.tfv.TfvValue
import java.io.IOException
import java.io.OutputStream
import java.io.OutputStreamWriter
import java.io.PrintStream
import java.io.Writer
import java.nio.charset.StandardCharsets

/*
 * TF01 section 5 / TF01g section 6 run protocol for the Kotlin lane.
 *
 *   ids ──sort by UTF-8 bytes──▶ shuffle with SplitMix64(runSeed) ──► run each:
 *       Ctx(subSeed(runSeed, id), sabotage) -> body -> Verdict
 *       escaping Throwable -> Fail("panic", "the test panicked")
 *   ──► TAP v14 stream (`# tf-lane: kotlin`, upfront flushed `1..N`,
 *       closed 15-ID failure check at the serialisation boundary)
 */

/** Command-line options for an L0 test run. */
data class RunOptions(val seed: ULong = 0uL, val sabotage: Boolean = false) {
    companion object {
        fun defaults(): RunOptions = RunOptions()

        fun parseArgs(vararg args: String): RunOptions = parseArgs(args.toList())

        /**
         * Parses CLI flags (`--seed <decimal u64>`, `--sabotage always-pass`,
         * ignored `--nocapture`), throwing [IllegalArgumentException] on any
         * syntax or usage error.
         */
        fun parseArgs(args: List<String>): RunOptions {
            val parsed = JRunOptions.parseArgs(args)
            return RunOptions(parsed.seed().toULong(), parsed.sabotage())
        }
    }
}

/**
 * Per-test execution context passed to each test body.
 *
 * Tests reach `deepEqual` and `errorIs` through [Ctx] so `--sabotage always-pass`
 * suppresses only the verdict core while keeping [seed], panic containment, and
 * the failure-ID serialisation boundary intact.
 */
class Ctx(val seed: ULong, val isSabotage: Boolean) {
    private val engine = JCtx(seed.toLong(), isSabotage)

    /** [Verdict.deepEqual], or [Verdict.Pass] when [isSabotage] is true. */
    fun deepEqual(actual: TfvValue, expected: TfvValue): Verdict =
        Verdict.fromJava(engine.deepEqual(actual.toJava(), expected.toJava()))

    /** [Verdict.errorIs], or [Verdict.Pass] when [isSabotage] is true. */
    fun errorIs(raised: String?, expectedId: String): Verdict =
        Verdict.fromJava(engine.errorIs(raised, expectedId))
}

/** One executed test's recorded verdict in execution order. */
data class Outcome(val id: String, val verdict: Verdict) {
    val passed: Boolean get() = verdict.isPass
}

/** Tally of an L0 suite execution. */
data class Summary(val passed: Int, val failed: Int, val bailed: Boolean) {
    /** 0 when every test passed and no bail-out occurred, 1 otherwise. */
    val exitCode: Int get() = if (bailed || failed > 0) 1 else 0
}

/** Combined summary and execution-ordered outcomes of a suite run. */
class RunResult(val summary: Summary, outcomes: List<Outcome>) {
    val outcomes: List<Outcome> = outcomes.toList()

    override fun equals(other: Any?): Boolean =
        other is RunResult && summary == other.summary && outcomes == other.outcomes

    override fun hashCode(): Int = 31 * summary.hashCode() + outcomes.hashCode()

    override fun toString(): String = "RunResult(summary=$summary, outcomes=$outcomes)"
}

/**
 * A set of uniquely named L0 tests executed under the TF01 section 5 run
 * protocol, emitting `# tf-lane: kotlin`.
 */
class Suite {
    private val tests = LinkedHashMap<String, (Ctx) -> Verdict>()
    private val problems = mutableListOf<String>()

    /** Number of validly registered tests in this suite. */
    val size: Int get() = tests.size

    /**
     * Registers a test named [id]. IDs must be non-empty and match
     * `[A-Za-z0-9._/-]+`, with no duplicates; invalid or duplicate IDs cause
     * the suite to emit `Bail out!` before any test executes.
     */
    fun add(id: String?, body: (Ctx) -> Verdict) {
        if (!isValidTestId(id)) {
            problems += "invalid test id ${yamlQuote(id ?: "<null>")}"
            return
        }
        val validId = id!!
        if (tests.containsKey(validId)) {
            problems += "duplicate test id ${yamlQuote(validId)}"
            return
        }
        tests[validId] = body
    }

    /** Executes the suite with default options (`seed = 0uL`, `sabotage = false`). */
    @Throws(IOException::class)
    fun run(out: Writer): RunResult = run(RunOptions.defaults(), out)

    /**
     * Executes the suite in deterministic shuffled order, streaming TAP v14 to
     * [out] and flushing the `1..N` plan before running any test.
     */
    @Throws(IOException::class)
    fun run(options: RunOptions, out: Writer): RunResult {
        out.write("TAP version 14\n")
        out.write("# tf-lane: $LANE\n")
        out.write("# tf-seed: ${options.seed}\n")

        if (problems.isNotEmpty()) {
            out.write("Bail out! ${problems.joinToString("; ")}\n")
            out.flush()
            return RunResult(Summary(0, 0, bailed = true), emptyList())
        }

        val order = SplitMix64.shuffleOrder(options.seed, tests.keys.toList())
        // Flush the plan before running any test so a mid-run exit leaves
        // `1..N` on the wire for supervisors (TF01 section 6, 8.3 item 4).
        out.write("1..${order.size}\n")
        out.flush()

        val outcomes = ArrayList<Outcome>(order.size)
        var passed = 0
        var failed = 0

        for ((index, id) in order.withIndex()) {
            val number = index + 1
            val body = tests.getValue(id)
            val ctx = Ctx(SplitMix64.subSeed(options.seed, id), options.sabotage)

            // Guard against unsafe Java callers returning null despite Kotlin's non-null return type.
            val verdict: Verdict? =
                try {
                    body(ctx)
                } catch (_: Throwable) {
                    // Never copy escaping exception messages into TAP (VER00 §7.3, TF01 §5.2).
                    Verdict.Fail(FailureIds.PANIC, "the test panicked")
                }

            if (verdict is Verdict.Pass) {
                outcomes += Outcome(id, verdict)
                passed++
                out.write("ok $number - $id\n")
                out.flush()
            } else {
                val failureId = (verdict as? Verdict.Fail)?.failureId
                val message = (verdict as? Verdict.Fail)?.message
                // Enforce the closed failure-ID vocabulary at the serialisation boundary
                // before emitting `not ok` or YAML diagnostics (TF01 section 5.3).
                if (!FailureIds.isRegisteredFailureId(failureId)) {
                    out.write("Bail out! invalid failure id\n")
                    out.flush()
                    return RunResult(Summary(passed, failed, bailed = true), outcomes)
                }
                val validFail = verdict as Verdict.Fail
                outcomes += Outcome(id, validFail)
                failed++
                out.write("not ok $number - $id\n")
                out.write("  ---\n")
                out.write("  failure_id: ${yamlQuote(failureId!!)}\n")
                out.write("  message: ${yamlQuote(message ?: "")}\n")
                out.write("  ...\n")
                out.flush()
            }
        }

        return RunResult(Summary(passed, failed, bailed = false), outcomes)
    }

    companion object {
        /** The lane identifier emitted in `# tf-lane:`. */
        const val LANE: String = "kotlin"

        /** True iff [id] is non-empty and matches `[A-Za-z0-9._/-]+`. */
        fun isValidTestId(id: String?): Boolean = JSuite.isValidTestId(id)

        /** Formats [text] as a YAML double-quoted scalar escaping all control and line-breaking code points. */
        fun yamlQuote(text: String): String = JSuite.yamlQuote(text)
    }
}

/** Alias matching TF01g's Harness terminology. */
typealias Harness = Suite

/**
 * Process-level runner for L0 [Suite]s (TF01 section 5.3).
 *
 * ```text
 *   0   every test passed and the complete TAP report flushed cleanly
 *   1   at least one test failed, a Bail out! occurred, or stdout failed
 *   2   command-line arguments could not be parsed (stdout stays empty)
 * ```
 */
object L0Runner {
    /** Exit status when CLI flags are invalid. */
    const val USAGE_EXIT: Int = 2

    /** Parses [args] and executes [suite] against [System.out] / [System.err]. */
    fun runMain(suite: Suite, args: Array<String>): Int =
        runMain(suite, args, System.out, System.err)

    /**
     * Parses [args], executes [suite] writing UTF-8 TAP v14 to [stdout], and
     * reports argument or I/O errors to [stderr].
     */
    fun runMain(
        suite: Suite,
        args: Array<String>,
        stdout: OutputStream,
        stderr: PrintStream,
    ): Int {
        val options =
            try {
                RunOptions.parseArgs(*args)
            } catch (e: IllegalArgumentException) {
                stderr.println("test-bootstrap: ${e.message}")
                stderr.println("usage: <test runner> [--seed <u64>] [--sabotage always-pass]")
                return USAGE_EXIT
            }
        return run(suite, options, stdout, stderr)
    }

    /** Executes [suite] with pre-parsed [options]. */
    fun run(
        suite: Suite,
        options: RunOptions,
        stdout: OutputStream,
        stderr: PrintStream,
    ): Int =
        try {
            val writer = OutputStreamWriter(stdout, StandardCharsets.UTF_8)
            val result = suite.run(options, writer)
            writer.flush()
            if (stdout is PrintStream && stdout.checkError()) {
                1
            } else {
                result.summary.exitCode
            }
        } catch (e: IOException) {
            stderr.println("test-bootstrap: failed writing TAP output: ${e.message}")
            1
        }
}
