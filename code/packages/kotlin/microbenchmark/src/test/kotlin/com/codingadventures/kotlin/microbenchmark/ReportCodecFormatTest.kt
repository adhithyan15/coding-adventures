package com.codingadventures.kotlin.microbenchmark

/**
 * Pins the exact bytes [ReportCodec.toJson] writes and the JSON the reader accepts.
 *
 * The expected text below was produced by Jackson's DefaultPrettyPrinter (the writer that
 * shipped before the report codec moved onto the in-repo json-value package) for the same
 * documents, so these tests are the evidence that the output layout did not change.
 *
 * The cases run on test-bootstrap's L0 runner: `main` in MicrobenchmarkTest.kt registers each
 * method below, and the assert helpers come from the test-private Check.kt.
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

    fun writesTheJacksonPrettyPrinterLayoutWithEscapedStrings() {
        val report = Report(config, 3, pairs, Microbenchmark.analyze(pairs, 90, 1.05))
        val actual = ReportCodec.toJson(
            report, listOf("bench", "q\" b\\ s/ \b\u000C\n\r\t \u0001\u001f\u007f \u00e9 \u2028 \ud83d\ude80"), "r1", "Kotlin 21", "Linux", "x86_64",
        )
        val expected = head("[ \"bench\", \"q\\\" b\\\\ s/ \\b\\f\\n\\r\\t \\u0001\\u001F\u007f \u00e9 \u2028 \ud83d\ude80\" ]", "r1", "Kotlin 21", "Linux", "x86_64") +
            body(3, listOf("    \"ratio\" : 1.0,", "    \"interval\" : null,", "    \"verdict\" : \"inconclusive\""))
        assertEquals(expected, actual)
        assertEquals(report.pairs, ReportCodec.replay(actual).pairs)
    }

    fun writesEmptyArraysIntervalsExponentsAndQuotedNonFiniteNumbers() {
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

    fun rejectsRepeatedKeysAtAnyDepthIncludingEscapedSpellings() {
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

    fun refusesInputJacksonAlsoRefusedAndWhatJsonValueCannotRepresent() {
        for (text in listOf("", "{", "{} {}", "[1,]", "{'a':1}", "{\"a\":01}", "{\"a\":NaN}", "/*c*/{}", "{\"a\":1e999}", "[".repeat(129) + "]".repeat(129))) {
            assertFailsWith<IllegalArgumentException>(text) { ReportCodec.replay(text) }
        }
    }

    fun refusesTooManyValuesBeforeParsingNegativeControl() {
        // 4,000,000 characters, two million elements. json-value's parser needs far more memory per
        // value than the 65,536-node budget allows, so this must be refused by the pre-scan, quickly
        // and without an OutOfMemoryError, under the ordinary test heap.
        val huge = "[" + "1,".repeat(1_999_999) + "1]"
        assertTrue(huge.length < 4 * 1024 * 1024)
        val started = System.nanoTime()
        val error = assertFailsWith<IllegalArgumentException> { ReportCodec.replay(huge) }
        val millis = (System.nanoTime() - started) / 1_000_000
        assertEquals("report exceeds the JSON value limit", error.message)
        assertTrue(millis < 5_000, "pre-scan took $millis ms")
        // The same for objects, and for values hidden in nested containers.
        val members = "{" + "\"k\":1,".repeat(600_000) + "\"z\":1}"
        assertEquals("report exceeds the JSON value limit", assertFailsWith<IllegalArgumentException> { ReportCodec.replay(members) }.message)
        val nested = "[" + "[1],".repeat(500_000) + "[1]]"
        assertEquals("report exceeds the JSON value limit", assertFailsWith<IllegalArgumentException> { ReportCodec.replay(nested) }.message)
    }

    fun refusesTokenDenseInvalidTextBeforeLexingNegativeControl() {
        // Text that is not valid JSON can hold millions of tokens while holding almost no values (a run
        // of commas counts as one value). json-value's lexer would build every token before the parser
        // refused the text, so the pre-scan must also bound tokens: each input below is refused quickly
        // with the value-limit message, never with an OutOfMemoryError.
        for (text in listOf(",".repeat(4_000_000), "1 ".repeat(2_000_000), "\"a\"".repeat(1_000_000), "{\"a\" " + "\"a\" ".repeat(900_000))) {
            assertTrue(text.length <= 4 * 1024 * 1024)
            val started = System.nanoTime()
            val error = assertFailsWith<IllegalArgumentException> { ReportCodec.replay(text) }
            val millis = (System.nanoTime() - started) / 1_000_000
            assertEquals("report exceeds the JSON value limit", error.message)
            assertTrue(millis < 5_000, "pre-scan took $millis ms")
        }
    }

    fun refusesRunsTheLexerWouldSplitBeforeLexingNegativeControl() {
        // A run with no spaces or punctuation counts as one token in the pre-scan, which is only true of
        // a JSON literal: the lexer splits "truetrue..." or "1-1-..." into millions of tokens. Such runs
        // (and a run hiding a form feed, which JSON does not treat as whitespace) are refused quickly.
        for (text in listOf("1-".repeat(2_000_000), "true".repeat(1_000_000), "null".repeat(1_000_000), "[1\u000C2]", "{\"a\":tru}", "[01]", "[1.]", "[-]", "[1e]")) {
            val started = System.nanoTime()
            val error = assertFailsWith<IllegalArgumentException> { ReportCodec.replay(text) }
            val millis = (System.nanoTime() - started) / 1_000_000
            assertEquals("invalid JSON report", error.message)
            // No cause: the pre-scan refused it. The parser path would wrap a JsonValueError, and on a
            // large heap json-value refuses these too, so the message alone cannot tell the two apart.
            assertNull(error.cause, text.take(40))
            assertTrue(millis < 5_000, "pre-scan took $millis ms")
        }
    }

    fun valueCountIsExactAtTheBudgetAndIgnoresPunctuationInsideStrings() {
        // root + array + 65,534 elements = 65,536 values: within budget, so it is refused later, by the schema.
        val atLimit = "{\"x\":[" + "0,".repeat(65_533) + "0]}"
        assertEquals("report fields do not match portable schema", assertFailsWith<IllegalArgumentException> { ReportCodec.replay(atLimit) }.message)
        val overLimit = "{\"x\":[" + "0,".repeat(65_534) + "0]}"
        assertEquals("report exceeds the JSON value limit", assertFailsWith<IllegalArgumentException> { ReportCodec.replay(overLimit) }.message)
        // Commas, colons and brackets inside strings (even with escaped quotes) are not values; empty arrays add none.
        val punctuation = "{\"a\":\"" + ",:[{\\\"".repeat(100_000) + "\",\"b\":[],\"c\":[ ]}"
        assertEquals("report fields do not match portable schema", assertFailsWith<IllegalArgumentException> { ReportCodec.replay(punctuation) }.message)
    }

    fun repeatedKeysAreFoundWhateverEscapesSpellThem() {
        val text = "{\"\\\"\\\\\\/\\b\\f\\n\\r\\t\\u00e9\":1,\"\\u0022\\u005c\\u002f\\u0008\\u000c\\u000a\\u000d\\u0009\u00e9\":2}"
        assertEquals("duplicate JSON object key", assertFailsWith<IllegalArgumentException> { ReportCodec.replay(text) }.message)
    }
}
