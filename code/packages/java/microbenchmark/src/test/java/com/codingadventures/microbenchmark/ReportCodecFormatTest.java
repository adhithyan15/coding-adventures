package com.codingadventures.microbenchmark;

import static org.junit.jupiter.api.Assertions.*;
import java.util.List;
import org.junit.jupiter.api.Test;

/**
 * Pins the exact bytes {@link ReportCodec#toJson} writes and the JSON the reader accepts.
 *
 * <p>The expected text below was produced by Jackson's DefaultPrettyPrinter (the writer that
 * shipped before the report codec moved onto the in-repo json-value package) for the same
 * documents, so these tests are the evidence that the output layout did not change.
 */
final class ReportCodecFormatTest {
    private static final Config CONFIG = new Config(2, 90, 1.05, -5, 1000, 8);
    private static final List<Pair> PAIRS = List.of(new Pair(100, 80, "baseline-first"), new Pair(100, 120, "candidate-first"));

    private static String head(String invocation, String revision, String runtime, String os, String arch) {
        return String.join("\n",
                "{",
                "  \"workload\" : \"indexed-array-sum-4096\",",
                "  \"invocation\" : " + invocation + ",",
                "  \"revision\" : \"" + revision + "\",",
                "  \"runtime\" : \"" + runtime + "\",",
                "  \"os\" : \"" + os + "\",",
                "  \"arch\" : \"" + arch + "\",") + "\n";
    }

    private static String body(int batchSize, String analysis) {
        return String.join("\n",
                "  \"config\" : {",
                "    \"pairs\" : 2,",
                "    \"confidence_percent\" : 90,",
                "    \"minimum_factor\" : 1.05,",
                "    \"seed\" : -5,",
                "    \"target_ns\" : 1000,",
                "    \"max_batch\" : 8",
                "  },",
                "  \"batch_size\" : " + batchSize + ",",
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
                analysis,
                "  }",
                "}") + "\n";
    }

    @Test void writesTheJacksonPrettyPrinterLayoutWithEscapedStrings() {
        Report report = new Report(CONFIG, 3, PAIRS, Microbenchmark.analyze(PAIRS, 90, 1.05));
        String actual = ReportCodec.toJson(report,
                List.of("bench", "q\" b\\ s/ \b\f\n\r\t \u0001\u001f\u007f \u00e9 \u2028 \ud83d\ude80"), "r1", "Java 21", "Linux", "x86_64");
        String expected = head("[ \"bench\", \"q\\\" b\\\\ s/ \\b\\f\\n\\r\\t \\u0001\\u001F\u007f \u00e9 \u2028 \ud83d\ude80\" ]", "r1", "Java 21", "Linux", "x86_64")
                + body(3, String.join("\n", "    \"ratio\" : 1.0,", "    \"interval\" : null,", "    \"verdict\" : \"inconclusive\"")); 
        assertEquals(expected, actual);
        assertEquals(report.pairs(), ReportCodec.replay(actual).pairs());
    }

    @Test void writesEmptyArraysIntervalsExponentsAndQuotedNonFiniteNumbers() {
        Report nan = new Report(CONFIG, 1, PAIRS, new Analysis(Double.NaN, 1e-5, 1.0E10, "inconclusive"));
        assertEquals(head("[ ]", "", "J", "O", "A")
                + body(1, String.join("\n", "    \"ratio\" : \"NaN\",", "    \"interval\" : [ 1.0E-5, 1.0E10 ],", "    \"verdict\" : \"inconclusive\"")),
                ReportCodec.toJson(nan, List.of(), "", "J", "O", "A"));
        Report infinite = new Report(CONFIG, 1, PAIRS, new Analysis(Double.POSITIVE_INFINITY, null, null, "x"));
        assertEquals(head("[ \"a\" ]", "r", "J", "O", "A")
                + body(1, String.join("\n", "    \"ratio\" : \"Infinity\",", "    \"interval\" : null,", "    \"verdict\" : \"x\"")),
                ReportCodec.toJson(infinite, List.of("a"), "r", "J", "O", "A"));
    }

    @Test void rejectsRepeatedKeysAtAnyDepthIncludingEscapedSpellings() {
        for (String text : List.of(
                "{\"a\":1,\"a\":2}",
                "{\"pairs\":[{\"x\":1},{\"x\":1,\"x\":2}]}",
                "{\"a\":1,\"\\u0061\":2}",
                "{\"k\\\"q\":1,\"k\\\"q\":2}",
                "{\"a\":{\"b\":[1,{\"c\":1,\"c\":1}]}}")) {
            IllegalArgumentException error = assertThrows(IllegalArgumentException.class, () -> ReportCodec.replay(text), text);
            assertEquals("duplicate JSON object key", error.getMessage(), text);
        }
        // The same names in different objects, or a repeated string *value*, are fine here: they get
        // past the duplicate check and are only refused later, by the schema.
        for (String text : List.of("{\"a\":{\"a\":1},\"b\":[{\"a\":1},{\"a\":2}],\"c\":\"a\",\"d\":\"a\"}", "{\"a\":[\"x\",\"x\"]}")) {
            IllegalArgumentException error = assertThrows(IllegalArgumentException.class, () -> ReportCodec.replay(text), text);
            assertEquals("report fields do not match the portable schema", error.getMessage(), text);
        }
    }

    @Test void refusesInputJacksonAlsoRefusedAndWhatJsonValueCannotRepresent() {
        for (String text : List.of("", "{", "{} {}", "[1,]", "{'a':1}", "{\"a\":01}", "{\"a\":NaN}", "/*c*/{}", "{\"a\":1e999}", "[".repeat(129) + "]".repeat(129))) {
            assertThrows(IllegalArgumentException.class, () -> ReportCodec.replay(text), text);
        }
    }

    @Test void refusesTooManyValuesBeforeParsingNegativeControl() {
        // 4,000,000 characters, two million elements. json-value's parser needs far more memory per
        // value than the 65,536-node budget allows, so this must be refused by the pre-scan, quickly
        // and without an OutOfMemoryError, under the ordinary test heap.
        String huge = "[" + "1,".repeat(1_999_999) + "1]";
        assertTrue(huge.length() < ReportCodec.MAXIMUM_JSON_BYTES);
        long started = System.nanoTime();
        IllegalArgumentException error = assertThrows(IllegalArgumentException.class, () -> ReportCodec.replay(huge));
        long millis = (System.nanoTime() - started) / 1_000_000;
        assertEquals("report exceeds the JSON value limit", error.getMessage());
        assertTrue(millis < 5_000, "pre-scan took " + millis + " ms");
        // The same for objects, and for values hidden in nested containers.
        String members = "{" + "\"k\":1,".repeat(600_000) + "\"z\":1}";
        assertEquals("report exceeds the JSON value limit",
                assertThrows(IllegalArgumentException.class, () -> ReportCodec.replay(members)).getMessage());
        String nested = "[" + "[1],".repeat(500_000) + "[1]]";
        assertEquals("report exceeds the JSON value limit",
                assertThrows(IllegalArgumentException.class, () -> ReportCodec.replay(nested)).getMessage());
    }

    @Test void refusesTokenDenseInvalidTextBeforeLexingNegativeControl() {
        // Text that is not valid JSON can hold millions of tokens while holding almost no values (a run
        // of commas counts as one value). json-value's lexer would build every token before the parser
        // refused the text, so the pre-scan must also bound tokens: each input below is refused quickly
        // with the value-limit message, never with an OutOfMemoryError.
        for (String text : List.of(",".repeat(4_000_000), "1 ".repeat(2_000_000), "\"a\"".repeat(1_000_000), "{\"a\" " + "\"a\" ".repeat(900_000))) {
            assertTrue(text.length() <= 4 * 1024 * 1024);
            long started = System.nanoTime();
            IllegalArgumentException error = assertThrows(IllegalArgumentException.class, () -> ReportCodec.replay(text));
            long millis = (System.nanoTime() - started) / 1_000_000;
            assertEquals("report exceeds the JSON value limit", error.getMessage());
            assertTrue(millis < 5_000, "pre-scan took " + millis + " ms");
        }
    }

    @Test void refusesRunsTheLexerWouldSplitBeforeLexingNegativeControl() {
        // A run with no spaces or punctuation counts as one token in the pre-scan, which is only true of
        // a JSON literal: the lexer splits "truetrue..." or "1-1-..." into millions of tokens. Such runs
        // (and a run hiding a form feed, which JSON does not treat as whitespace) are refused quickly.
        for (String text : List.of("1-".repeat(2_000_000), "true".repeat(1_000_000), "null".repeat(1_000_000), "[1\f2]", "{\"a\":tru}", "[01]", "[1.]", "[-]", "[1e]")) {
            long started = System.nanoTime();
            IllegalArgumentException error = assertThrows(IllegalArgumentException.class, () -> ReportCodec.replay(text));
            long millis = (System.nanoTime() - started) / 1_000_000;
            assertEquals("invalid JSON report", error.getMessage());
            // No cause: the pre-scan refused it. The parser path would wrap a JsonValueError, and on a
            // large heap json-value refuses these too, so the message alone cannot tell the two apart.
            assertNull(error.getCause(), text.length() > 40 ? text.substring(0, 40) : text);
            assertTrue(millis < 5_000, "pre-scan took " + millis + " ms");
        }
    }

    @Test void valueCountIsExactAtTheBudgetAndIgnoresPunctuationInsideStrings() {
        // root + array + 65,534 elements = 65,536 values: within budget, so it is refused later, by the schema.
        String atLimit = "{\"x\":[" + "0,".repeat(65_533) + "0]}";
        assertEquals("report fields do not match the portable schema",
                assertThrows(IllegalArgumentException.class, () -> ReportCodec.replay(atLimit)).getMessage());
        String overLimit = "{\"x\":[" + "0,".repeat(65_534) + "0]}";
        assertEquals("report exceeds the JSON value limit",
                assertThrows(IllegalArgumentException.class, () -> ReportCodec.replay(overLimit)).getMessage());
        // Commas, colons and brackets inside strings (even with escaped quotes) are not values; empty arrays add none.
        String punctuation = "{\"a\":\"" + ",:[{\\\"".repeat(100_000) + "\",\"b\":[],\"c\":[ ]}";
        assertEquals("report fields do not match the portable schema",
                assertThrows(IllegalArgumentException.class, () -> ReportCodec.replay(punctuation)).getMessage());
    }

    @Test void repeatedKeysAreFoundWhateverEscapesSpellThem() {
        String text = "{\"\\\"\\\\\\/\\b\\f\\n\\r\\t\\u00e9\":1,\"\\u0022\\u005c\\u002f\\u0008\\u000c\\u000a\\u000d\\u0009\u00e9\":2}";
        assertEquals("duplicate JSON object key", assertThrows(IllegalArgumentException.class, () -> ReportCodec.replay(text)).getMessage());
    }
}
