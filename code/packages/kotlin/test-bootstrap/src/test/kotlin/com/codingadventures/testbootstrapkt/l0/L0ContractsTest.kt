package com.codingadventures.testbootstrapkt.l0

import com.codingadventures.testbootstrapkt.tfv.TfvValue
import java.io.ByteArrayOutputStream
import java.io.IOException
import java.io.OutputStream
import java.io.PrintStream
import java.io.StringWriter
import java.io.Writer
import java.nio.charset.StandardCharsets
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicInteger
import com.codingadventures.testbootstrapkt.testkit.assertEquals
import com.codingadventures.testbootstrapkt.testkit.assertFailsWith
import com.codingadventures.testbootstrapkt.testkit.assertFalse
import com.codingadventures.testbootstrapkt.testkit.assertNotEquals
import com.codingadventures.testbootstrapkt.testkit.assertTrue

class L0ContractsTest {
    fun prngPrimitivesAndUtf8ShuffleOrder() {
        val rng = SplitMix64(0uL)
        assertEquals(0xe220a8397b1dcdafuL, rng.nextU64())
        val saved = rng.state
        val next = rng.nextU64()
        rng.state = saved
        assertEquals(next, rng.nextU64())
        assertEquals(0uL, rng.bounded(1uL))

        assertEquals(0xcbf29ce484222325uL, SplitMix64.fnv1a64(byteArrayOf()))
        assertEquals(SplitMix64.fnv1a64("abc".encodeToByteArray()), SplitMix64.fnv1a64("abc"))

        // U+E000 (UTF-8: EE 80 80) sorts BEFORE U+10000 (UTF-8: F0 90 80 80),
        // whereas UTF-16 code units would put surrogate D800 before E000.
        val bmpPrivate = "\uE000"
        val supplementary = "\uD800\uDC00"
        val sorted0 = SplitMix64.shuffleOrder(0uL, listOf(supplementary, bmpPrivate))
        val sorted1 = SplitMix64.shuffleOrder(1uL, listOf(supplementary, bmpPrivate))
        assertTrue(sorted0.toSet() == setOf(bmpPrivate, supplementary))
        assertTrue(sorted1.toSet() == setOf(bmpPrivate, supplementary))
    }

    fun closed15IdVocabulary() {
        assertEquals(6, FailureIds.L0_FAILURE_IDS.size)
        assertEquals(15, FailureIds.REGISTERED_FAILURE_IDS.size)
        for (id in FailureIds.REGISTERED_FAILURE_IDS) {
            assertTrue(FailureIds.isRegisteredFailureId(id), id)
        }
        val badIds = listOf(null, "", "unknown", "PANIC", "panic ", "panic\nok 1 - forged", "pаnic")
        for (bad in badIds) {
            assertFalse(FailureIds.isRegisteredFailureId(bad), bad.toString())
        }
    }

    fun verdictCoreMessagesUseTfvNotation() {
        assertEquals(Verdict.Pass, Verdict.deepEqual(TfvValue.of(5), TfvValue.of(5)))
        assertTrue(Verdict.pass().isPass)
        assertFalse(Verdict.fail("not-deep-equal", "m").isPass)
        assertEquals(
            Verdict.Fail("not-deep-equal", "expected T, got F"),
            Verdict.deepEqual(TfvValue.FALSE, TfvValue.TRUE),
        )
        assertEquals(Verdict.PASS, Verdict.errorIs("E1", "E1"))
        assertEquals(
            Verdict.Fail("no-error", "expected error \"E1\", none raised"),
            Verdict.errorIs(null, "E1"),
        )
        assertEquals(
            Verdict.Fail("wrong-error", "expected error \"E1\", got \"E2\\n\\\"\\\\\\r\\t\""),
            Verdict.errorIs("E2\n\"\\\r\t", "E1"),
        )
    }

    fun cliArgumentParsing() {
        assertEquals(RunOptions.defaults(), RunOptions.parseArgs())
        assertEquals(
            RunOptions(ULong.MAX_VALUE, sabotage = true),
            RunOptions.parseArgs(
                "--seed",
                "007",
                "--seed",
                "18446744073709551615",
                "--nocapture",
                "--sabotage",
                "always-pass",
            ),
        )

        val badArgSets = listOf(
            arrayOf("--seed"),
            arrayOf("--seed", ""),
            arrayOf("--seed", "+1"),
            arrayOf("--seed", "-1"),
            arrayOf("--seed", "18446744073709551616"),
            arrayOf("--sabotage"),
            arrayOf("--sabotage", "always-fail"),
            arrayOf("--exact"),
        )
        for (args in badArgSets) {
            assertFailsWith<IllegalArgumentException> { RunOptions.parseArgs(*args) }
        }
    }

    fun emptySuitePassesWithKotlinLaneAndPlanZero() {
        val suite = Harness()
        val out = StringWriter()
        val result = suite.run(out)
        assertEquals(0, result.summary.exitCode)
        assertEquals(emptyList(), result.outcomes)
        assertEquals("TAP version 14\n# tf-lane: kotlin\n# tf-seed: 0\n1..0\n", out.toString())
        assertEquals(result, RunResult(result.summary, result.outcomes))
        assertEquals(result.hashCode(), RunResult(result.summary, result.outcomes).hashCode())
        assertTrue(result.toString().contains("RunResult"))
    }

    fun planIsWrittenAndFlushedBeforeFirstTestExecutes() {
        val suite = Suite()
        val trace = StringBuilder()
        val flushedBeforeBody = AtomicBoolean(false)
        val bodySawPlan = AtomicBoolean(false)

        val writer =
            object : Writer() {
                override fun write(cbuf: CharArray, off: Int, len: Int) {
                    trace.append(cbuf, off, len)
                }

                override fun flush() {
                    if (trace.toString() == "TAP version 14\n# tf-lane: kotlin\n# tf-seed: 0\n1..1\n") {
                        flushedBeforeBody.set(true)
                    }
                }

                override fun close() {}
            }

        suite.add("first") {
            bodySawPlan.set(trace.toString().endsWith("1..1\n"))
            Verdict.Pass
        }

        val res = suite.run(RunOptions.defaults(), writer)
        assertTrue(flushedBeforeBody.get())
        assertTrue(bodySawPlan.get())
        assertEquals(1, res.summary.passed)
    }

    fun invalidAndDuplicateIdsBailOutBeforeAnyTestRuns() {
        val executed = AtomicBoolean(false)
        val badId = Suite()
        badId.add("") {
            executed.set(true)
            Verdict.Pass
        }
        badId.add("bad id") { Verdict.Pass }
        badId.add(null) { Verdict.Pass }

        val out = StringWriter()
        val res = badId.run(out)
        assertTrue(res.summary.bailed)
        assertEquals(1, res.summary.exitCode)
        assertFalse(executed.get())
        assertTrue(out.toString().contains("Bail out! invalid test id"))

        val dup = Suite()
        dup.add("same") { Verdict.Pass }
        dup.add("same") { Verdict.Pass }
        assertEquals(1, dup.size)
        val dupOut = StringWriter()
        val dupRes = dup.run(dupOut)
        assertTrue(dupRes.summary.bailed)
        assertTrue(dupOut.toString().contains("Bail out! duplicate test id"))
    }

    fun panicContainmentDoesNotLeakExceptionMessageIntoTap() {
        val suite = Suite()
        suite.add("boom") { throw IllegalStateException("SECRET_WITNESS_12345") }
        suite.add("todo") { TODO("SECRET_TODO_67890") }

        val out = StringWriter()
        val res = suite.run(out)
        assertEquals(2, res.summary.failed)
        assertEquals(1, res.summary.exitCode)
        val tap = out.toString()
        assertFalse(tap.contains("SECRET_WITNESS_12345"))
        assertFalse(tap.contains("SECRET_TODO_67890"))
        assertTrue(tap.contains("  failure_id: \"panic\"\n"))
        assertTrue(tap.contains("  message: \"the test panicked\"\n"))
    }

    fun unregisteredFailureIdBailsOutAtSerializationBoundary() {
        val suite = Suite()
        val ran = AtomicInteger(0)
        suite.add("01-pass") {
            ran.incrementAndGet()
            Verdict.Pass
        }
        suite.add("02-bad-id") {
            ran.incrementAndGet()
            Verdict.Fail("forged-secret-id", "secret-diagnostic")
        }
        suite.add("03-after-bail") {
            ran.incrementAndGet()
            Verdict.Pass
        }

        var chosenSeed = 0uL
        for (s in 0uL until 100uL) {
            if (SplitMix64.shuffleOrder(s, listOf("01-pass", "02-bad-id", "03-after-bail")) ==
                listOf("01-pass", "02-bad-id", "03-after-bail")
            ) {
                chosenSeed = s
                break
            }
        }

        val out = StringWriter()
        val res = suite.run(RunOptions(chosenSeed, false), out)
        assertEquals(2, ran.get(), "third test must not run after bail-out")
        assertTrue(res.summary.bailed)
        assertEquals(1, res.summary.passed)
        assertEquals(0, res.summary.failed, "malformed verdict must not count as failed")
        assertEquals(1, res.summary.exitCode)
        val tap = out.toString()
        assertTrue(tap.contains("ok 1 - 01-pass\n"))
        assertTrue(tap.contains("Bail out! invalid failure id\n"))
        assertFalse(tap.contains("not ok 2"))
        assertFalse(tap.contains("forged-secret-id"))
        assertFalse(tap.contains("secret-diagnostic"))

        // Null failureId in Verdict.Fail also triggers boundary bail-out
        val nullIdSuite = Suite()
        nullIdSuite.add("only") { Verdict.Fail(null, null) }
        val nullOut = StringWriter()
        val nullRes = nullIdSuite.run(nullOut)
        assertTrue(nullRes.summary.bailed)
        assertTrue(nullOut.toString().contains("Bail out! invalid failure id\n"))
    }

    fun yamlQuotingNeutralisesControlAndLineBreakingChars() {
        val hostile = buildString {
            for (cp in 0..0x20) {
                appendCodePoint(cp)
            }
            append("ok 99 - forged\nnot ok 100 - forged\r\n")
            append('\u007f').append('\u0085').append('\u2028').append('\u2029').append('\ufeff')
            append("\"\\")
        }

        val suite = Suite()
        suite.add("hostile") { Verdict.Fail("not-deep-equal", hostile) }
        val out = StringWriter()
        suite.run(out)

        val lines = out.toString().split("\n")
        assertEquals("not ok 1 - hostile", lines[4])
        assertEquals("  ---", lines[5])
        assertEquals("  failure_id: \"not-deep-equal\"", lines[6])
        assertTrue(lines[7].startsWith("  message: \""))
        assertEquals("  ...", lines[8])
        for (line in lines) {
            assertFalse(line.startsWith("ok 99"))
            assertFalse(line.startsWith("not ok 100"))
        }

        // Null message renders as empty quoted string
        val nullMsg = Suite()
        nullMsg.add("m") { Verdict.Fail(FailureIds.PANIC, null) }
        val mOut = StringWriter()
        nullMsg.run(mOut)
        assertTrue(mOut.toString().contains("  message: \"\"\n"))
    }

    fun subSeedIsolationAndSabotageSuppression() {
        val seedsA = mutableListOf<ULong>()
        val a = Suite()
        a.add("alpha") { ctx ->
            seedsA += ctx.seed
            assertFalse(ctx.isSabotage)
            assertEquals(Verdict.Pass, ctx.errorIs("E", "E"))
            Verdict.Pass
        }
        a.add("beta") { Verdict.Pass }
        a.run(RunOptions(42uL, false), StringWriter())

        val seedsB = mutableListOf<ULong>()
        val b = Suite()
        b.add("alpha") { ctx ->
            seedsB += ctx.seed
            Verdict.Pass
        }
        b.add("beta") { Verdict.Pass }
        b.add("gamma") { Verdict.Pass }
        b.run(RunOptions(42uL, false), StringWriter())

        assertEquals(seedsA, seedsB)
        assertNotEquals(SplitMix64.subSeed(42uL, "alpha"), SplitMix64.subSeed(42uL, "beta"))

        // Sabotage makes Ctx.deepEqual and Ctx.errorIs return Pass
        val sab = Suite()
        sab.add("sab") { ctx ->
            assertTrue(ctx.isSabotage)
            assertEquals(Verdict.Pass, ctx.deepEqual(TfvValue.of(1), TfvValue.of(2)))
            assertEquals(Verdict.Pass, ctx.errorIs(null, "E"))
            Verdict.Pass
        }
        assertEquals(0, sab.run(RunOptions(0uL, true), StringWriter()).summary.exitCode)
    }

    fun runnerExitCodesAndStreamFailures() {
        val passing = Suite()
        passing.add("p") { Verdict.Pass }
        val okOut = ByteArrayOutputStream()
        val okErr = ByteArrayOutputStream()
        assertEquals(0, L0Runner.runMain(passing, arrayOf("--seed", "0"), okOut, PrintStream(okErr)))
        assertTrue(okOut.toString(StandardCharsets.UTF_8).contains("# tf-lane: kotlin\n"))

        val badOut = ByteArrayOutputStream()
        val badErr = ByteArrayOutputStream()
        assertEquals(L0Runner.USAGE_EXIT, L0Runner.runMain(passing, arrayOf("--bogus"), badOut, PrintStream(badErr)))
        assertEquals(0, badOut.size())
        assertTrue(badErr.toString(StandardCharsets.UTF_8).contains("usage:"))

        val failing = Suite()
        failing.add("f") { Verdict.Fail(FailureIds.NOT_DEEP_EQUAL, "nope") }
        assertEquals(1, L0Runner.runMain(failing, emptyArray(), ByteArrayOutputStream(), PrintStream(ByteArrayOutputStream())))

        // Broken OutputStream -> exit 1
        val broken =
            object : OutputStream() {
                override fun write(b: Int): Unit = throw IOException("broken pipe")
            }
        val errBuf = ByteArrayOutputStream()
        assertEquals(1, L0Runner.run(passing, RunOptions.defaults(), broken, PrintStream(errBuf)))
        assertTrue(errBuf.toString(StandardCharsets.UTF_8).contains("broken pipe"))

        // Broken PrintStream (checkError() == true) -> exit 1
        val brokenPs =
            PrintStream(
                object : OutputStream() {
                    override fun write(b: Int): Unit = throw IOException("closed")
                },
            )
        assertEquals(1, L0Runner.run(passing, RunOptions.defaults(), brokenPs, PrintStream(ByteArrayOutputStream())))
    }
}
