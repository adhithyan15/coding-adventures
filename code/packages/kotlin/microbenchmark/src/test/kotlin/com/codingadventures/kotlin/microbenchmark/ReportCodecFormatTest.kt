package com.codingadventures.kotlin.microbenchmark

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith

/**
 * Pins the exact bytes [ReportCodec.toJson] writes and the JSON the reader accepts.
 *
 * The expected text below was produced by Jackson's DefaultPrettyPrinter (the writer that
 * shipped before the report codec moved onto the in-repo json-value package) for the same
 * documents, so these tests are the evidence that the output layout did not change.
 */
class ReportCodecFormatTest {
    private val config = Config(2, 90, 1.05, -5, 1000, 8)
    private val pairs = listOf(
        Observation(100, 80, Microbenchmark.BASELINE_FIRST),
        Observation(100, 120, Microbenchmark.CANDIDATE_FIRST),
    )

    private fun head(invocation: String, revision: String, runtime: String, os: String, arch: String) = listOf(
        "{",
        "  \"workload\" : \"indexed-array-sum-4096\",",
        "  \"invocation\" : $invocation,",
        "  \"revision\" : \"$revision\",",
        "  \"runtime\" : \"$runtime\",",
        "  \"os\" : \"$os\",",
        "  \"arch\" : \"$arch\",",
    ).joinToString("\n") + "\n"

    private fun body(batchSize: Int, analysis: List<String>) = (listOf(
        "  \"config\" : {",
        "    \"pairs\" : 2,",
        "    \"confidence_percent\" : 90,",
        "    \"minimum_factor\" : 1.05,",
        "    \"seed\" : -5,",
        "    \"target_ns\" : 1000,",
        "    \"max_batch\" : 8",
        "  },",
        "  \"batch_size\" : $batchSize,",
        "  \"pairs\" : [ {",
        "    \"baseline_ns\" : 100,",
        "    \"candidate_ns\" : 80,",
        "    \"order\" : \"baseline-first\"",
        "  }, {",
        "    \"baseline_ns\" : 100,",
        "    \"candidate_ns\" : 120,",
        "    \"order\" : \"candidate-first\"",
        "  } ],",
        "  \"analysis\" : {",
    ) + analysis + listOf("  }", "}")).joinToString("\n") + "\n"

    @Test fun writesTheJacksonPrettyPrinterLayoutWithEscapedStrings() {
        val report = Report(config, 3, pairs, Microbenchmark.analyze(pairs, 90, 1.05))
        val actual = ReportCodec.toJson(
            report, listOf("bench", "q\" b\\ s/ \b\u000C\n\r\t \u0001\u001f\u007f \u00e9 \u2028 \ud83d\ude80"), "r1", "Kotlin 21", "Linux", "x86_64",
        )
        val expected = head("[ \"bench\", \"q\\\" b\\\\ s/ \\b\\f\\n\\r\\t \\u0001\\u001F\u007f \u00e9 \u2028 \ud83d\ude80\" ]", "r1", "Kotlin 21", "Linux", "x86_64") +
            body(3, listOf("    \"ratio\" : 1.0,", "    \"interval\" : null,", "    \"verdict\" : \"inconclusive\""))
        assertEquals(expected, actual)
        assertEquals(report.pairs, ReportCodec.replay(actual).pairs)
    }

    @Test fun writesEmptyArraysIntervalsExponentsAndQuotedNonFiniteNumbers() {
        val nan = Report(config, 1, pairs, Analysis(Double.NaN, 1e-5, 1.0E10, "inconclusive"))
        assertEquals(
            head("[ ]", "", "J", "O", "A") +
                body(1, listOf("    \"ratio\" : \"NaN\",", "    \"interval\" : [ 1.0E-5, 1.0E10 ],", "    \"verdict\" : \"inconclusive\"")),
            ReportCodec.toJson(nan, emptyList(), "", "J", "O", "A"),
        )
        val infinite = Report(config, 1, pairs, Analysis(Double.POSITIVE_INFINITY, null, null, "x"))
        assertEquals(
            head("[ \"a\" ]", "r", "J", "O", "A") +
                body(1, listOf("    \"ratio\" : \"Infinity\",", "    \"interval\" : null,", "    \"verdict\" : \"x\"")),
            ReportCodec.toJson(infinite, listOf("a"), "r", "J", "O", "A"),
        )
    }

    @Test fun rejectsRepeatedKeysAtAnyDepthIncludingEscapedSpellings() {
        for (text in listOf(
            "{\"a\":1,\"a\":2}",
            "{\"pairs\":[{\"x\":1},{\"x\":1,\"x\":2}]}",
            "{\"a\":1,\"\\u0061\":2}",
            "{\"k\\\"q\":1,\"k\\\"q\":2}",
            "{\"a\":{\"b\":[1,{\"c\":1,\"c\":1}]}}",
        )) {
            val error = assertFailsWith<IllegalArgumentException>(text) { ReportCodec.replay(text) }
            assertEquals("duplicate JSON object key", error.message, text)
        }
        // The same names in different objects, or a repeated string value, are fine here: they get
        // past the duplicate check and are only refused later, by the schema.
        for (text in listOf("{\"a\":{\"a\":1},\"b\":[{\"a\":1},{\"a\":2}],\"c\":\"a\",\"d\":\"a\"}", "{\"a\":[\"x\",\"x\"]}")) {
            val error = assertFailsWith<IllegalArgumentException>(text) { ReportCodec.replay(text) }
            assertEquals("report fields do not match portable schema", error.message, text)
        }
    }

    @Test fun refusesInputJacksonAlsoRefusedAndWhatJsonValueCannotRepresent() {
        for (text in listOf("", "{", "{} {}", "[1,]", "{'a':1}", "{\"a\":01}", "{\"a\":NaN}", "/*c*/{}", "{\"a\":1e999}", "[".repeat(129) + "]".repeat(129))) {
            assertFailsWith<IllegalArgumentException>(text) { ReportCodec.replay(text) }
        }
    }
}
