package com.codingadventures.testbootstrapkt.l0

import com.codingadventures.testbootstrapkt.tfv.Tfv
import com.codingadventures.testbootstrapkt.tfv.TfvRecord
import java.io.ByteArrayOutputStream
import java.io.IOException
import java.io.PrintStream
import java.io.StringWriter
import java.nio.charset.StandardCharsets
import java.nio.file.Files
import java.nio.file.Path
import com.codingadventures.testbootstrapkt.testkit.assertEquals
import com.codingadventures.testbootstrapkt.testkit.assertFailsWith
import com.codingadventures.testbootstrapkt.testkit.assertFalse
import com.codingadventures.testbootstrapkt.testkit.assertTrue

class SelfCorpusTest {
    private fun loadCorpus(): List<TfvRecord> {
        val path = SelfCorpusRunner.findCorpusPath(Path.of(""))
        val text = Files.readString(path, StandardCharsets.UTF_8)
        return Tfv.parseFile(text)
    }

    fun replaysAll85CasesAndPasses() {
        val records = loadCorpus()
        assertEquals(85, records.size)
        val suite = SelfCorpus.buildSuite(records)
        val out = StringWriter()
        val result = suite.run(RunOptions.defaults(), out)
        assertFalse(result.summary.bailed)
        assertEquals(85, result.summary.passed)
        assertEquals(0, result.summary.failed)
        assertEquals(0, result.summary.exitCode)
        assertTrue(out.toString().contains("# tf-lane: kotlin\n"))
        assertTrue(out.toString().contains("1..85\n"))
    }

    fun sabotageAlwaysPassFailsExactlyExpectedFailCoreCases() {
        val records = loadCorpus()
        val expectedFailedIds = HashSet<String>()
        for (r in records) {
            val op = r.field("op")!!.asText()!!
            if (op == "deep_equal" || op == "error_is") {
                if (r.field("verdict")!!.asText() == "fail") {
                    expectedFailedIds += r.id
                }
            }
        }
        assertTrue(expectedFailedIds.isNotEmpty())

        val suite = SelfCorpus.buildSuite(records)
        val out = StringWriter()
        val result = suite.run(RunOptions(0uL, sabotage = true), out)
        assertFalse(result.summary.bailed)
        assertEquals(1, result.summary.exitCode)

        val actualFailedIds = HashSet<String>()
        for (o in result.outcomes) {
            if (!o.passed) {
                actualFailedIds += o.id
                val fail = o.verdict as Verdict.Fail
                assertEquals(FailureIds.CORPUS_MISMATCH, fail.failureId)
            }
        }
        assertEquals(expectedFailedIds, actualFailedIds)
    }

    fun malformedAndMismatchedCorpusRecordsReportExpectedFailureIds() {
        val malformedTfv = """
            tfv 1
            bad/no-op R0
            bad/unknown-op R1 Kop S78
            bad/error-is-raised-int R3 Kop S6572726f725f6973 Kraised I1 Kexpected S61
            bad/deep-equal-bad-verdict R4 Kop S646565705f657175616c Kactual N Kexpected N Kverdict S6d61796265
            bad/missing-field R2 Kop S6661696c7572655f69645f76616c6964 Kinput S61
            bad/wrong-bool R3 Kop S6661696c7572655f69645f76616c6964 Kinput S61 Kvalid I1
            bad/wrong-u64 R3 Kop S73706c69746d69783634 Kseed S61 Koutputs L0
            bad/wrong-bytes R3 Kop S666e7631613634 Kinput S61 Khash I0
            bad/wrong-list R4 Kop S73687566666c65 Kseed I0 Kids S61 Korder L0
            bad/wrong-u64-item R3 Kop S73706c69746d69783634 Kseed I0 Koutputs L1 S61
            bad/wrong-text-item R4 Kop S73687566666c65 Kseed I0 Kids L1 I1 Korder L0
        """.trimIndent() + "\n"

        val res = SelfCorpus.buildSuite(Tfv.parseFile(malformedTfv)).run(RunOptions.defaults(), StringWriter())
        assertEquals(0, res.summary.passed)
        assertEquals(11, res.summary.failed)
        for (o in res.outcomes) {
            assertEquals(FailureIds.CORPUS_MALFORMED, (o.verdict as Verdict.Fail).failureId)
        }

        val mismatchTfv = """
            tfv 1
            m/expected-fail-got-pass R5 Kop S646565705f657175616c Kactual I1 Kexpected I1 Kverdict S6661696c Kfailure_id S6e6f742d646565702d657175616c
            m/expected-pass-got-fail R4 Kop S646565705f657175616c Kactual I1 Kexpected I2 Kverdict S70617373
            m/expected-fail-wrong-id R5 Kop S646565705f657175616c Kactual I1 Kexpected I2 Kverdict S6661696c Kfailure_id S6e6f2d6572726f72
            m/tfv-accept-bad R2 Kop S7466765f72656a656374 Ktext S74667620310a
        """.trimIndent() + "\n"
        val mismatchRes = SelfCorpus.buildSuite(Tfv.parseFile(mismatchTfv)).run(RunOptions.defaults(), StringWriter())
        assertEquals(4, mismatchRes.summary.failed)
        for (o in mismatchRes.outcomes) {
            assertEquals(FailureIds.CORPUS_MISMATCH, (o.verdict as Verdict.Fail).failureId)
        }
    }

    fun selfCorpusRunnerCliWorksNormalSabotageAndErrors(tempDir: Path) {
        val out = ByteArrayOutputStream()
        val err = ByteArrayOutputStream()
        assertEquals(0, SelfCorpusRunner.runCli(emptyArray(), out, PrintStream(err)))
        val tap = out.toString(StandardCharsets.UTF_8)
        assertTrue(tap.contains("# tf-lane: kotlin\n"))
        assertTrue(tap.contains("1..85\n"))

        val sabOut = ByteArrayOutputStream()
        val sabErr = ByteArrayOutputStream()
        assertEquals(
            1,
            SelfCorpusRunner.runCli(arrayOf("--sabotage", "always-pass"), sabOut, PrintStream(sabErr)),
        )
        assertTrue(sabOut.toString(StandardCharsets.UTF_8).contains("not ok "))

        val badOut = ByteArrayOutputStream()
        val badErr = ByteArrayOutputStream()
        assertEquals(2, SelfCorpusRunner.runCli(arrayOf("--bad-flag"), badOut, PrintStream(badErr)))
        assertEquals(0, badOut.size())

        val missingErr = ByteArrayOutputStream()
        assertEquals(
            1,
            SelfCorpusRunner.runCli(emptyArray(), tempDir, ByteArrayOutputStream(), PrintStream(missingErr)),
        )
        assertFailsWith<IOException> { SelfCorpusRunner.findCorpusPath(tempDir) }

        val fakeCorpus = tempDir.resolve(SelfCorpusRunner.CORPUS_REL_PATH)
        Files.createDirectories(fakeCorpus.parent)
        Files.writeString(fakeCorpus, "not tfv\n", StandardCharsets.UTF_8)
        val parseErr = ByteArrayOutputStream()
        assertEquals(
            1,
            SelfCorpusRunner.runCli(emptyArray(), tempDir, ByteArrayOutputStream(), PrintStream(parseErr)),
        )
        assertTrue(parseErr.toString(StandardCharsets.UTF_8).contains("failed loading"))
    }
}
