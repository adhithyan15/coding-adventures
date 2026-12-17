package com.codingadventures.microbenchmark;

import static com.codingadventures.microbenchmark.TestKit.check;
import static com.codingadventures.microbenchmark.TestKit.equal;
import static com.codingadventures.microbenchmark.TestKit.test;
import static com.codingadventures.microbenchmark.TestKit.thrown;

import com.codingadventures.testbootstrap.l0.Suite;
import java.util.List;

/**
 * Pins the exact bytes {@link ReportCodec#toJson} writes and the JSON the reader accepts.
 *
 * <p>The expected text below was produced by Jackson's DefaultPrettyPrinter (the writer that
 * shipped before the report codec moved onto the in-repo json-value package) for the same
 * documents, so these tests are the evidence that the output layout did not change.
 *
 * <p>The cases run on test-bootstrap's L0 runner; {@link MicrobenchmarkTest#main} registers them
 * (through {@link #addTo}) in the same suite as its own.
 */
final class ReportCodecFormatTest {
    private static final Config CONFIG = new Config(2, 90, 1.05, -5, 1000, 8);
    private static final List<Pair> PAIRS = List.of(new Pair(100, 80, "baseline-first"), new Pair(100, 120, "candidate-first"));

    static void addTo(Suite suite) {
        test(suite, "writesTheJacksonPrettyPrinterLayoutWithEscapedStrings", ReportCodecFormatTest::writesTheJacksonPrettyPrinterLayoutWithEscapedStrings);
        test(suite, "writesEmptyArraysIntervalsExponentsAndQuotedNonFiniteNumbers", ReportCodecFormatTest::writesEmptyArraysIntervalsExponentsAndQuotedNonFiniteNumbers);
        test(suite, "rejectsRepeatedKeysAtAnyDepthIncludingEscapedSpellings", ReportCodecFormatTest::rejectsRepeatedKeysAtAnyDepthIncludingEscapedSpellings);
        test(suite, "refusesInputJacksonAlsoRefusedAndWhatJsonValueCannotRepresent", ReportCodecFormatTest::refusesInputJacksonAlsoRefusedAndWhatJsonValueCannotRepresent);
        test(suite, "refusesTooManyValuesBeforeParsingNegativeControl", ReportCodecFormatTest::refusesTooManyValuesBeforeParsingNegativeControl);
        test(suite, "refusesTokenDenseInvalidTextBeforeLexingNegativeControl", ReportCodecFormatTest::refusesTokenDenseInvalidTextBeforeLexingNegativeControl);
        test(suite, "refusesRunsTheLexerWouldSplitBeforeLexingNegativeControl", ReportCodecFormatTest::refusesRunsTheLexerWouldSplitBeforeLexingNegativeControl);
        test(suite, "valueCountIsExactAtTheBudgetAndIgnoresPunctuationInsideStrings", ReportCodecFormatTest::valueCountIsExactAtTheBudgetAndIgnoresPunctuationInsideStrings);
        test(suite, "repeatedKeysAreFoundWhateverEscapesSpellThem", ReportCodecFormatTest::repeatedKeysAreFoundWhateverEscapesSpellThem);
    }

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

    private static void writesTheJacksonPrettyPrinterLayoutWithEscapedStrings() {
        Report report = new Report(CONFIG, 3, PAIRS, Microbenchmark.analyze(PAIRS, 90, 1.05));
        String actual = ReportCodec.toJson(report,
                List.of("bench", "q\" b\\ s/ \b\f\n\r\t \u0001\u001f\u007f \u00e9 \u2028 \ud83d\ude80"), "r1", "Java 21", "Linux", "x86_64");
        String expected = head("[ \"bench\", \"q\\\" b\\\\ s/ \\b\\f\\n\\r\\t \\u0001\\u001F\u007f \u00e9 \u2028 \ud83d\ude80\" ]", "r1", "Java 21", "Linux", "x86_64")
                + body(3, String.join("\n", "    \"ratio\" : 1.0,", "    \"interval\" : null,", "    \"verdict\" : \"inconclusive\"")); 
        equal(expected, actual);
        equal(report.pairs(), ReportCodec.replay(actual).pairs());
    }

    private static void writesEmptyArraysIntervalsExponentsAndQuotedNonFiniteNumbers() {
        Report nan = new Report(CONFIG, 1, PAIRS, new Analysis(Double.NaN, 1e-5, 1.0E10, "inconclusive"));
        equal(head("[ ]", "", "J", "O", "A")
                + body(1, String.join("\n", "    \"ratio\" : \"NaN\",", "    \"interval\" : [ 1.0E-5, 1.0E10 ],", "    \"verdict\" : \"inconclusive\"")),
                ReportCodec.toJson(nan, List.of(), "", "J", "O", "A"));
        Report infinite = new Report(CONFIG, 1, PAIRS, new Analysis(Double.POSITIVE_INFINITY, null, null, "x"));
        equal(head("[ \"a\" ]", "r", "J", "O", "A")
                + body(1, String.join("\n", "    \"ratio\" : \"Infinity\",", "    \"interval\" : null,", "    \"verdict\" : \"x\"")),
                ReportCodec.toJson(infinite, List.of("a"), "r", "J", "O", "A"));
    }

    private static void rejectsRepeatedKeysAtAnyDepthIncludingEscapedSpellings() {
        for (String text : List.of(
                "{\"a\":1,\"a\":2}",
                "{\"pairs\":[{\"x\":1},{\"x\":1,\"x\":2}]}",
                "{\"a\":1,\"\\u0061\":2}",
                "{\"k\\\"q\":1,\"k\\\"q\":2}",
                "{\"a\":{\"b\":[1,{\"c\":1,\"c\":1}]}}")) {
            IllegalArgumentException error = thrown(IllegalArgumentException.class, text, () -> ReportCodec.replay(text));
            equal("duplicate JSON object key", error.getMessage(), text);
        }
        // The same names in different objects, or a repeated string *value*, are fine here: they get
        // past the duplicate check and are only refused later, by the schema.
        for (String text : List.of("{\"a\":{\"a\":1},\"b\":[{\"a\":1},{\"a\":2}],\"c\":\"a\",\"d\":\"a\"}", "{\"a\":[\"x\",\"x\"]}")) {
            IllegalArgumentException error = thrown(IllegalArgumentException.class, text, () -> ReportCodec.replay(text));
            equal("report fields do not match the portable schema", error.getMessage(), text);
        }
    }

    private static void refusesInputJacksonAlsoRefusedAndWhatJsonValueCannotRepresent() {
        for (String text : List.of("", "{", "{} {}", "[1,]", "{'a':1}", "{\"a\":01}", "{\"a\":NaN}", "/*c*/{}", "{\"a\":1e999}", "[".repeat(129) + "]".repeat(129))) {
            thrown(IllegalArgumentException.class, text, () -> ReportCodec.replay(text));
        }
    }

    private static void refusesTooManyValuesBeforeParsingNegativeControl() {
        // 4,000,000 characters, two million elements. json-value's parser needs far more memory per
        // value than the 65,536-node budget allows, so this must be refused by the pre-scan, quickly
        // and without an OutOfMemoryError, under the ordinary test heap.
        String huge = "[" + "1,".repeat(1_999_999) + "1]";
        check(huge.length() < ReportCodec.MAXIMUM_JSON_BYTES, "input is under the byte limit");
        long started = System.nanoTime();
        IllegalArgumentException error = thrown(IllegalArgumentException.class, () -> ReportCodec.replay(huge));
        long millis = (System.nanoTime() - started) / 1_000_000;
        equal("report exceeds the JSON value limit", error.getMessage());
        check(millis < 5_000, "pre-scan took " + millis + " ms");
        // The same for objects, and for values hidden in nested containers.
        String members = "{" + "\"k\":1,".repeat(600_000) + "\"z\":1}";
        equal("report exceeds the JSON value limit",
                thrown(IllegalArgumentException.class, () -> ReportCodec.replay(members)).getMessage());
        String nested = "[" + "[1],".repeat(500_000) + "[1]]";
        equal("report exceeds the JSON value limit",
                thrown(IllegalArgumentException.class, () -> ReportCodec.replay(nested)).getMessage());
    }

    private static void refusesTokenDenseInvalidTextBeforeLexingNegativeControl() {
        // Text that is not valid JSON can hold millions of tokens while holding almost no values (a run
        // of commas counts as one value). json-value's lexer would build every token before the parser
        // refused the text, so the pre-scan must also bound tokens: each input below is refused quickly
        // with the value-limit message, never with an OutOfMemoryError.
        for (String text : List.of(",".repeat(4_000_000), "1 ".repeat(2_000_000), "\"a\"".repeat(1_000_000), "{\"a\" " + "\"a\" ".repeat(900_000))) {
            check(text.length() <= 4 * 1024 * 1024, "input is under the byte limit");
            long started = System.nanoTime();
            IllegalArgumentException error = thrown(IllegalArgumentException.class, () -> ReportCodec.replay(text));
            long millis = (System.nanoTime() - started) / 1_000_000;
            equal("report exceeds the JSON value limit", error.getMessage());
            check(millis < 5_000, "pre-scan took " + millis + " ms");
        }
    }

    private static void refusesRunsTheLexerWouldSplitBeforeLexingNegativeControl() {
        // A run with no spaces or punctuation counts as one token in the pre-scan, which is only true of
        // a JSON literal: the lexer splits "truetrue..." or "1-1-..." into millions of tokens. Such runs
        // (and a run hiding a form feed, which JSON does not treat as whitespace) are refused quickly.
        for (String text : List.of("1-".repeat(2_000_000), "true".repeat(1_000_000), "null".repeat(1_000_000), "[1\f2]", "{\"a\":tru}", "[01]", "[1.]", "[-]", "[1e]")) {
            long started = System.nanoTime();
            IllegalArgumentException error = thrown(IllegalArgumentException.class, () -> ReportCodec.replay(text));
            long millis = (System.nanoTime() - started) / 1_000_000;
            equal("invalid JSON report", error.getMessage());
            // No cause: the pre-scan refused it. The parser path would wrap a JsonValueError, and on a
            // large heap json-value refuses these too, so the message alone cannot tell the two apart.
            check(error.getCause() == null, text.length() > 40 ? text.substring(0, 40) : text);
            check(millis < 5_000, "pre-scan took " + millis + " ms");
        }
    }

    private static void valueCountIsExactAtTheBudgetAndIgnoresPunctuationInsideStrings() {
        // root + array + 65,534 elements = 65,536 values: within budget, so it is refused later, by the schema.
        String atLimit = "{\"x\":[" + "0,".repeat(65_533) + "0]}";
        equal("report fields do not match the portable schema",
                thrown(IllegalArgumentException.class, () -> ReportCodec.replay(atLimit)).getMessage());
        String overLimit = "{\"x\":[" + "0,".repeat(65_534) + "0]}";
        equal("report exceeds the JSON value limit",
                thrown(IllegalArgumentException.class, () -> ReportCodec.replay(overLimit)).getMessage());
        // Commas, colons and brackets inside strings (even with escaped quotes) are not values; empty arrays add none.
        String punctuation = "{\"a\":\"" + ",:[{\\\"".repeat(100_000) + "\",\"b\":[],\"c\":[ ]}";
        equal("report fields do not match the portable schema",
                thrown(IllegalArgumentException.class, () -> ReportCodec.replay(punctuation)).getMessage());
    }

    private static void repeatedKeysAreFoundWhateverEscapesSpellThem() {
        String text = "{\"\\\"\\\\\\/\\b\\f\\n\\r\\t\\u00e9\":1,\"\\u0022\\u005c\\u002f\\u0008\\u000c\\u000a\\u000d\\u0009\u00e9\":2}";
        equal("duplicate JSON object key", thrown(IllegalArgumentException.class, () -> ReportCodec.replay(text)).getMessage());
    }
}
