package com.codingadventures.jsonvalue;

import static com.codingadventures.testbootstrap.l0.Expect.expect;

import com.codingadventures.lexer.Token;
import com.codingadventures.lexer.TokenType;
import com.codingadventures.parser.ASTNode;
import com.codingadventures.testbootstrap.l0.BootstrapAssertionError;
import com.codingadventures.testbootstrap.l0.FailureIds;
import com.codingadventures.testbootstrap.l0.L0Runner;
import com.codingadventures.testbootstrap.l0.Suite;
import com.codingadventures.testbootstrap.l0.Verdict;
import java.math.BigDecimal;
import java.math.BigInteger;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

/**
 * Tests for json-value, following the testing strategy of D20 (cases 1 to 44)
 * plus extra coverage for escapes, unicode, numbers, depth limits and errors.
 * Run through the zero-dependency test-bootstrap harness.
 */
public final class JsonValueTest {

    private JsonValueTest() {}

    public static void main(String[] args) {
        Suite suite = new Suite();
        // from_ast / parse (D20 cases 1-20)
        add(suite, "parseEmptyObject", JsonValueTest::parseEmptyObject);
        add(suite, "parseEmptyArray", JsonValueTest::parseEmptyArray);
        add(suite, "parseStrings", JsonValueTest::parseStrings);
        add(suite, "parseIntegers", JsonValueTest::parseIntegers);
        add(suite, "parseDecimals", JsonValueTest::parseDecimals);
        add(suite, "parseLiterals", JsonValueTest::parseLiterals);
        add(suite, "parseObjects", JsonValueTest::parseObjects);
        add(suite, "parseArrays", JsonValueTest::parseArrays);
        add(suite, "parseNested", JsonValueTest::parseNested);
        add(suite, "parseWhitespaceAround", JsonValueTest::parseWhitespaceAround);
        add(suite, "objectKeepsInsertionOrder", JsonValueTest::objectKeepsInsertionOrder);
        add(suite, "duplicateKeysLastWins", JsonValueTest::duplicateKeysLastWins);
        // string escapes and unicode
        add(suite, "stringEscapesDecode", JsonValueTest::stringEscapesDecode);
        add(suite, "unicodeEscapesAndSurrogatePairs", JsonValueTest::unicodeEscapesAndSurrogatePairs);
        add(suite, "rawUnicodeSurvives", JsonValueTest::rawUnicodeSurvives);
        add(suite, "longStringParses", JsonValueTest::longStringParses);
        add(suite, "keysAreDecodedToo", JsonValueTest::keysAreDecodedToo);
        add(suite, "badStringsAreRejected", JsonValueTest::badStringsAreRejected);
        // numbers
        add(suite, "bigIntegersBecomeBigInteger", JsonValueTest::bigIntegersBecomeBigInteger);
        add(suite, "invalidNumbersAreRejected", JsonValueTest::invalidNumbersAreRejected);
        add(suite, "outOfRangeDecimalIsRejected", JsonValueTest::outOfRangeDecimalIsRejected);
        add(suite, "jsonNumberNormalisation", JsonValueTest::jsonNumberNormalisation);
        add(suite, "jsonNumberAccessors", JsonValueTest::jsonNumberAccessors);
        // errors
        add(suite, "parseInvalidJson", JsonValueTest::parseInvalidJson);
        add(suite, "parseNullIsError", JsonValueTest::parseNullIsError);
        add(suite, "deepNestingIsRejectedNotCrashed", JsonValueTest::deepNestingIsRejectedNotCrashed);
        add(suite, "nestingAtTheLimitParses", JsonValueTest::nestingAtTheLimitParses);
        add(suite, "strayClosersCannotBuyNestingHeadroom", JsonValueTest::strayClosersCannotBuyNestingHeadroom);
        add(suite, "hugeNumbersAreRejectedCheaply", JsonValueTest::hugeNumbersAreRejectedCheaply);
        add(suite, "bracketsInsideStringsDoNotCountAsNesting", JsonValueTest::bracketsInsideStringsDoNotCountAsNesting);
        add(suite, "errorMessagesCarryPosition", JsonValueTest::errorMessagesCarryPosition);
        // to_native / from_native (D20 cases 21-38)
        add(suite, "toNativeScalars", JsonValueTest::toNativeScalars);
        add(suite, "toNativeContainers", JsonValueTest::toNativeContainers);
        add(suite, "toNativeKeepsOrder", JsonValueTest::toNativeKeepsOrder);
        add(suite, "fromNativeScalars", JsonValueTest::fromNativeScalars);
        add(suite, "fromNativeNumberTypes", JsonValueTest::fromNativeNumberTypes);
        add(suite, "fromNativeContainers", JsonValueTest::fromNativeContainers);
        add(suite, "fromNativeNonStringKeyFails", JsonValueTest::fromNativeNonStringKeyFails);
        add(suite, "fromNativeUnsupportedTypeFails", JsonValueTest::fromNativeUnsupportedTypeFails);
        add(suite, "fromNativeCycleFails", JsonValueTest::fromNativeCycleFails);
        add(suite, "fromNativePassesJsonValuesThrough", JsonValueTest::fromNativePassesJsonValuesThrough);
        add(suite, "parseNativeConvenience", JsonValueTest::parseNativeConvenience);
        // round trips (D20 cases 43-44)
        add(suite, "nativeRoundTrip", JsonValueTest::nativeRoundTrip);
        add(suite, "complexRoundTrip", JsonValueTest::complexRoundTrip);
        // value types
        add(suite, "valueTypesAreImmutableAndNullHostile", JsonValueTest::valueTypesAreImmutableAndNullHostile);
        add(suite, "valueEquality", JsonValueTest::valueEquality);
        add(suite, "exhaustiveSwitchCoversAllVariants", JsonValueTest::exhaustiveSwitchCoversAllVariants);
        // AST-level behaviour
        add(suite, "fromAstRejectsBadTrees", JsonValueTest::fromAstRejectsBadTrees);
        add(suite, "fromAstToleratesBareTokens", JsonValueTest::fromAstToleratesBareTokens);
        add(suite, "fromTokenRejectsStructuralTokens", JsonValueTest::fromTokenRejectsStructuralTokens);
        add(suite, "decodeStringDirect", JsonValueTest::decodeStringDirect);
        add(suite, "depthLimitsApplyToAstAndNative", JsonValueTest::depthLimitsApplyToAstAndNative);
        System.exit(L0Runner.runMain(suite, args));
    }

    private static void add(Suite suite, String id, Runnable body) {
        suite.add(id, ctx -> {
            try {
                body.run();
                return Verdict.PASS;
            } catch (BootstrapAssertionError e) {
                return Verdict.fail(FailureIds.NOT_DEEP_EQUAL, e.getMessage());
            }
        });
    }

    // ------------------------------------------------------------------ helpers

    private static JsonValue parse(String text) {
        return JsonValues.parse(text);
    }

    private static boolean fails(String text) {
        try {
            JsonValues.parse(text);
            return false;
        } catch (JsonValueError e) {
            return true;
        }
    }

    private static boolean failsWith(Runnable r) {
        try {
            r.run();
            return false;
        } catch (JsonValueError e) {
            return true;
        }
    }

    private static JsonString str(String s) {
        return new JsonString(s);
    }

    private static JsonNumber num(long n) {
        return JsonNumber.of(n);
    }

    private static Token tok(String type, String value) {
        return new Token(TokenType.GRAMMAR, value, 1, 1, type);
    }

    // ------------------------------------------------------------------ from_ast / parse

    static void parseEmptyObject() {
        expect(parse("{}")).toBe(JsonObject.empty());
        expect(((JsonObject) parse("{}")).pairs().size()).toBe(0);
    }

    static void parseEmptyArray() {
        expect(parse("[]")).toBe(JsonArray.empty());
    }

    static void parseStrings() {
        expect(parse("\"hello\"")).toBe(str("hello"));
        expect(parse("\"\"")).toBe(str(""));
        expect(parse("\"hello\\nworld\"")).toBe(str("hello\nworld"));
    }

    static void parseIntegers() {
        expect(parse("42")).toBe(num(42));
        expect(parse("-17")).toBe(num(-17));
        expect(parse("0")).toBe(num(0));
        expect(((JsonNumber) parse("42")).isInteger()).toBeTrue();
        expect(((JsonNumber) parse("42")).value()).toBe(42L);
    }

    static void parseDecimals() {
        expect(parse("3.14")).toBe(JsonNumber.of(3.14));
        expect(parse("1e10")).toBe(JsonNumber.of(1e10));
        expect(parse("1E10")).toBe(JsonNumber.of(1e10));
        expect(parse("-2.5e-3")).toBe(JsonNumber.of(-0.0025));
        expect(parse("1.5E+2")).toBe(JsonNumber.of(150.0));
        expect(parse("0.0")).toBe(JsonNumber.of(0.0));
        expect(((JsonNumber) parse("3.14")).isDecimal()).toBeTrue();
        // The integer/decimal distinction follows the source text.
        expect(parse("1")).not().toBe(parse("1.0"));
        expect(parse("10")).not().toBe(parse("1e1"));
    }

    static void parseLiterals() {
        expect(parse("true")).toBe(JsonBool.TRUE);
        expect(parse("false")).toBe(JsonBool.FALSE);
        expect(parse("null")).toBe(JsonNull.INSTANCE);
    }

    static void parseObjects() {
        JsonObject one = (JsonObject) parse("{\"a\": 1}");
        expect(one.pairs().size()).toBe(1);
        expect(one.get("a")).toBe(num(1));
        expect(one.get("missing")).toBeNull();

        JsonObject two = (JsonObject) parse("{\"a\": 1, \"b\": 2}");
        expect(two.pairs().size()).toBe(2);
        expect(two.get("b")).toBe(num(2));
    }

    static void parseArrays() {
        expect(parse("[1, 2, 3]")).toBe(new JsonArray(List.of(num(1), num(2), num(3))));
        expect(parse("[1, \"two\", true, null]"))
                .toBe(new JsonArray(List.of(num(1), str("two"), JsonBool.TRUE, JsonNull.INSTANCE)));
    }

    static void parseNested() {
        JsonValue nested = parse("{\"a\": {\"b\": 1}}");
        expect(((JsonObject) ((JsonObject) nested).get("a")).get("b")).toBe(num(1));

        expect(parse("[[1, 2], [3, 4]]")).toBe(new JsonArray(List.of(
                new JsonArray(List.of(num(1), num(2))),
                new JsonArray(List.of(num(3), num(4))))));

        JsonValue deep = parse("{\"users\": [{\"name\": \"Alice\", \"tags\": []}]}");
        JsonArray users = (JsonArray) ((JsonObject) deep).get("users");
        JsonObject alice = (JsonObject) users.elements().get(0);
        expect(alice.get("name")).toBe(str("Alice"));
        expect(alice.get("tags")).toBe(JsonArray.empty());
    }

    static void parseWhitespaceAround() {
        expect(parse(" \n\t [ 1 ,\r\n 2 ] \n")).toBe(new JsonArray(List.of(num(1), num(2))));
    }

    static void objectKeepsInsertionOrder() {
        JsonObject o = (JsonObject) parse("{\"z\": 1, \"a\": 2, \"m\": 3}");
        expect(new ArrayList<>(o.pairs().keySet())).toBe(List.of("z", "a", "m"));
    }

    static void duplicateKeysLastWins() {
        JsonObject o = (JsonObject) parse("{\"a\": 1, \"b\": 2, \"a\": 3}");
        expect(new ArrayList<>(o.pairs().keySet())).toBe(List.of("a", "b"));
        expect(o.get("a")).toBe(num(3));
    }

    // ------------------------------------------------------------------ strings

    static void stringEscapesDecode() {
        expect(parse("\"a\\\"b\"")).toBe(str("a\"b"));
        expect(parse("\"a\\\\b\"")).toBe(str("a\\b"));
        expect(parse("\"a\\/b\"")).toBe(str("a/b"));
        expect(parse("\"\\b\\f\\n\\r\\t\"")).toBe(str("\b\f\n\r\t"));
    }

    static void unicodeEscapesAndSurrogatePairs() {
        expect(parse("\"\\u0041\"")).toBe(str("A"));
        expect(parse("\"\\u00e9\\u00E9\"")).toBe(str("\u00e9\u00e9"));
        expect(parse("\"\\u0000\"")).toBe(str("\u0000"));
        // U+1F600 as a surrogate pair: one code point, two UTF-16 chars.
        JsonString smile = (JsonString) parse("\"\\ud83d\\ude00\"");
        expect(smile.value()).toBe("\uD83D\uDE00");
        expect(smile.value().codePointCount(0, smile.value().length())).toBe(1);
        expect(smile.value().codePointAt(0)).toBe(0x1F600);
    }

    static void rawUnicodeSurvives() {
        expect(parse("\"caf\u00e9 \u4e2d\u6587 \uD83D\uDE00\"")).toBe(str("caf\u00e9 \u4e2d\u6587 \uD83D\uDE00"));
    }

    static void longStringParses() {
        String body = "abcdefghij".repeat(20000); // 200,000 characters: must not overflow the stack
        expect(parse("\"" + body + "\"")).toBe(str(body));
    }

    static void keysAreDecodedToo() {
        JsonObject o = (JsonObject) parse("{\"a\\nb\": 1, \"\\u0041\": 2}");
        expect(o.get("a\nb")).toBe(num(1));
        expect(o.get("A")).toBe(num(2));
    }

    static void badStringsAreRejected() {
        expect(fails("\"abc")).toBeTrue(); // unterminated
        expect(fails("\"a\nb\"")).toBeTrue(); // raw newline
        expect(fails("\"a\tb\"")).toBeTrue(); // raw tab
        expect(fails("\"a\\qb\"")).toBeTrue(); // unknown escape
        expect(fails("\"\\u12\"")).toBeTrue(); // truncated \\u
        expect(fails("\"\\u12G4\"")).toBeTrue(); // non-hex digit
        expect(fails("'single'")).toBeTrue();
    }

    // ------------------------------------------------------------------ numbers

    static void bigIntegersBecomeBigInteger() {
        JsonNumber big = (JsonNumber) parse("123456789012345678901234567890");
        expect(big.isInteger()).toBeTrue();
        expect(big.value()).toBe(new BigInteger("123456789012345678901234567890"));
        expect(((JsonNumber) parse("9223372036854775807")).value()).toBe(Long.MAX_VALUE);
        expect(((JsonNumber) parse("-9223372036854775808")).value()).toBe(Long.MIN_VALUE);
        expect(((JsonNumber) parse("9223372036854775808")).value()).toBe(new BigInteger("9223372036854775808"));
    }

    static void invalidNumbersAreRejected() {
        for (String bad : List.of("01", "-", "1e", "1.", "1-2", "--1", "1e+", "+1", ".5", "-01", "1.2.3")) {
            expect(fails(bad)).toBeTrue();
        }
    }

    static void outOfRangeDecimalIsRejected() {
        expect(fails("1e999")).toBeTrue();
        expect(fails("[-1e999]")).toBeTrue();
    }

    static void jsonNumberNormalisation() {
        expect(new JsonNumber(5)).toBe(num(5)); // Integer -> Long
        expect(new JsonNumber((short) 5)).toBe(num(5));
        expect(new JsonNumber((byte) 5)).toBe(num(5));
        expect(new JsonNumber(BigInteger.valueOf(5))).toBe(num(5)); // small BigInteger -> Long
        expect(new JsonNumber(0.5f)).toBe(JsonNumber.of(0.5));
        expect(new JsonNumber(0.1f)).toBe(JsonNumber.of(0.1)); // via shortest text
        expect(new JsonNumber(Float.POSITIVE_INFINITY)).toBe(JsonNumber.of(Double.POSITIVE_INFINITY));
        expect(new JsonNumber(new BigDecimal("2.5"))).toBe(JsonNumber.of(2.5));
        expect(JsonNumber.of(new BigInteger("100000000000000000000")).value())
                .toBe(new BigInteger("100000000000000000000"));
        boolean threw = false;
        try {
            new JsonNumber(new java.util.concurrent.atomic.AtomicInteger(1));
        } catch (IllegalArgumentException e) {
            threw = true;
        }
        expect(threw).toBeTrue();
    }

    static void jsonNumberAccessors() {
        JsonNumber i = num(7);
        JsonNumber big = JsonNumber.of(new BigInteger("100000000000000000000"));
        JsonNumber d = JsonNumber.of(2.5);
        expect(i.isInteger()).toBeTrue();
        expect(i.isDecimal()).toBeFalse();
        expect(i.isFinite()).toBeTrue();
        expect(i.toBigInteger()).toBe(BigInteger.valueOf(7));
        expect(big.toBigInteger()).toBe(new BigInteger("100000000000000000000"));
        expect(i.doubleValue()).toBe(7.0);
        expect(d.isDecimal()).toBeTrue();
        expect(d.isFinite()).toBeTrue();
        expect(JsonNumber.of(Double.NaN).isFinite()).toBeFalse();
        expect(JsonNumber.of(Double.NEGATIVE_INFINITY).isFinite()).toBeFalse();
        boolean threw = false;
        try {
            d.toBigInteger();
        } catch (IllegalStateException e) {
            threw = true;
        }
        expect(threw).toBeTrue();
    }

    // ------------------------------------------------------------------ errors

    static void parseInvalidJson() {
        for (String bad : List.of(
                "not json", "{", "[", "[1,", "[1 2]", "{\"a\"}", "{\"a\":}", "{\"a\":1,}", "[1,]",
                "[,]", "{1: 2}", "", "   ", "1 2", "[] []", "{} }", "tru", "nul", "]", "}", ",", ":",
                "[1,,2]", "{\"a\" 1}", "\u0000")) {
            expect(fails(bad)).toBeTrue();
        }
    }

    static void parseNullIsError() {
        expect(failsWith(() -> JsonValues.parse(null))).toBeTrue();
    }

    static void deepNestingIsRejectedNotCrashed() {
        // Well past MAX_DEPTH. Whether the grammar parser or fromAst notices
        // first, the caller must see a JsonValueError, never a StackOverflowError.
        String deep = "[".repeat(5000) + "]".repeat(5000);
        expect(fails(deep)).toBeTrue();
    }

    static void nestingAtTheLimitParses() {
        int n = JsonValues.MAX_DEPTH;
        expect(fails("[".repeat(n) + "]".repeat(n))).toBeFalse();
        expect(fails("[".repeat(n + 1) + "]".repeat(n + 1))).toBeTrue();
        // The same limit holds for objects.
        String obj = "{\"a\":".repeat(n + 1) + "1" + "}".repeat(n + 1);
        expect(fails(obj)).toBeTrue();
    }

    static void strayClosersCannotBuyNestingHeadroom() {
        expect(fails("]")).toBeTrue();
        int n = JsonValues.MAX_DEPTH + 10;
        expect(fails("]".repeat(20) + "[".repeat(n) + "]".repeat(n))).toBeTrue();
    }

    static void hugeNumbersAreRejectedCheaply() {
        int max = JsonValues.MAX_NUMBER_LENGTH;
        expect(fails("1".repeat(max))).toBeFalse();
        expect(fails("1".repeat(max + 1))).toBeTrue();
        // Five million digits: must fail fast on length, not grind in BigInteger.
        long start = System.nanoTime();
        expect(fails("[" + "9".repeat(5_000_000) + "]")).toBeTrue();
        expect((System.nanoTime() - start) / 1_000_000 < 5_000).toBeTrue();
    }

    static void bracketsInsideStringsDoNotCountAsNesting() {
        // 2,000 brackets and an escaped quote inside one string: still depth 1.
        String s = "[\"" + "[{".repeat(1000) + "\\\"\"]";
        expect(fails(s)).toBeFalse();
    }

    static void errorMessagesCarryPosition() {
        try {
            JsonValues.parse("[1, @]");
            throw new AssertionError("expected failure");
        } catch (JsonValueError e) {
            expect(e.getMessage()).toContain("line 1");
            expect(e.getCause()).toBeNotNull();
        }
        try {
            JsonValues.parse("[1 2]");
            throw new AssertionError("expected failure");
        } catch (JsonValueError e) {
            expect(e.getMessage()).toContain("invalid JSON");
        }
        expect(new JsonValueError("plain").getCause()).toBeNull();
    }

    // ------------------------------------------------------------------ to_native

    static void toNativeScalars() {
        expect(JsonValues.toNative(str("hello"))).toBe("hello");
        expect(JsonValues.toNative(num(42))).toBe(42L);
        expect(JsonValues.toNative(JsonNumber.of(3.14))).toBe(3.14);
        expect(JsonValues.toNative(JsonBool.TRUE)).toBe(true);
        expect(JsonValues.toNative(JsonBool.FALSE)).toBe(false);
        expect(JsonValues.toNative(JsonNull.INSTANCE)).toBeNull();
        expect(JsonValues.toNative(JsonNumber.of(new BigInteger("100000000000000000000"))))
                .toBe(new BigInteger("100000000000000000000"));
    }

    static void toNativeContainers() {
        expect(JsonValues.toNative(new JsonArray(List.of(num(1), num(2))))).toBe(List.of(1L, 2L));
        Map<String, Object> expected = new LinkedHashMap<>();
        expected.put("a", 1L);
        expected.put("n", null);
        JsonObject o = new JsonObject(Map.of("a", num(1), "n", JsonNull.INSTANCE));
        expect(JsonValues.toNative(o)).toBe(expected);

        Object nested = JsonValues.parseNative("{\"a\": [1, {\"b\": [true, null]}]}");
        Map<String, Object> inner = new LinkedHashMap<>();
        inner.put("b", new ArrayList<>(java.util.Arrays.asList(true, null)));
        Map<String, Object> outer = new LinkedHashMap<>();
        outer.put("a", new ArrayList<>(java.util.Arrays.asList(1L, inner)));
        expect(nested).toBe(outer);
    }

    static void toNativeKeepsOrder() {
        @SuppressWarnings("unchecked")
        Map<String, Object> m = (Map<String, Object>) JsonValues.parseNative("{\"z\":1,\"a\":2,\"m\":3}");
        expect(new ArrayList<>(m.keySet())).toBe(List.of("z", "a", "m"));
    }

    // ------------------------------------------------------------------ from_native

    static void fromNativeScalars() {
        expect(JsonValues.fromNative("hello")).toBe(str("hello"));
        expect(JsonValues.fromNative(42)).toBe(num(42));
        expect(JsonValues.fromNative(3.14)).toBe(JsonNumber.of(3.14));
        expect(JsonValues.fromNative(true)).toBe(JsonBool.TRUE);
        expect(JsonValues.fromNative(false)).toBe(JsonBool.FALSE);
        expect(JsonValues.fromNative(null)).toBe(JsonNull.INSTANCE);
    }

    static void fromNativeNumberTypes() {
        expect(JsonValues.fromNative((byte) 1)).toBe(num(1));
        expect(JsonValues.fromNative((short) 1)).toBe(num(1));
        expect(JsonValues.fromNative(1L)).toBe(num(1));
        expect(JsonValues.fromNative(BigInteger.TEN)).toBe(num(10));
        expect(JsonValues.fromNative(1.5f)).toBe(JsonNumber.of(1.5));
        expect(JsonValues.fromNative(new BigDecimal("1.25"))).toBe(JsonNumber.of(1.25));
        // 1.0 stays a decimal even though it is a whole number.
        expect(((JsonNumber) JsonValues.fromNative(1.0)).isDecimal()).toBeTrue();
    }

    static void fromNativeContainers() {
        expect(JsonValues.fromNative(List.of(1, 2))).toBe(new JsonArray(List.of(num(1), num(2))));
        expect(JsonValues.fromNative(new Object[] {"a", null}))
                .toBe(new JsonArray(List.of(str("a"), JsonNull.INSTANCE)));
        Map<String, Object> m = new LinkedHashMap<>();
        m.put("a", 1);
        m.put("b", List.of(true));
        JsonObject expected = new JsonObject(Map.of(
                "a", num(1), "b", new JsonArray(List.of(JsonBool.TRUE))));
        expect(JsonValues.fromNative(m)).toBe(expected);
        expect(JsonValues.fromNative(Map.of())).toBe(JsonObject.empty());
        expect(JsonValues.fromNative(List.of())).toBe(JsonArray.empty());
    }

    static void fromNativeNonStringKeyFails() {
        expect(failsWith(() -> JsonValues.fromNative(Map.of(1, "val")))).toBeTrue();
        Map<Object, Object> nullKey = new java.util.HashMap<>();
        nullKey.put(null, 1);
        expect(failsWith(() -> JsonValues.fromNative(nullKey))).toBeTrue();
    }

    static void fromNativeUnsupportedTypeFails() {
        expect(failsWith(() -> JsonValues.fromNative(new Object()))).toBeTrue();
        expect(failsWith(() -> JsonValues.fromNative('c'))).toBeTrue();
        expect(failsWith(() -> JsonValues.fromNative(java.util.Set.of(1)))).toBeTrue();
        expect(failsWith(() -> JsonValues.fromNative(List.of(new Object())))).toBeTrue();
        expect(failsWith(() -> JsonValues.fromNative((Runnable) () -> { }))).toBeTrue();
    }

    static void fromNativeCycleFails() {
        List<Object> cyclic = new ArrayList<>();
        cyclic.add(cyclic);
        expect(failsWith(() -> JsonValues.fromNative(cyclic))).toBeTrue();
        Map<String, Object> self = new LinkedHashMap<>();
        self.put("me", self);
        expect(failsWith(() -> JsonValues.fromNative(self))).toBeTrue();
    }

    static void fromNativePassesJsonValuesThrough() {
        JsonValue v = str("x");
        expect(JsonValues.fromNative(v)).toBeSameAs(v);
        expect(JsonValues.fromNative(List.of(v))).toBe(new JsonArray(List.of(v)));
    }

    static void parseNativeConvenience() {
        expect(JsonValues.parseNative("{\"a\": 1}")).toBe(Map.of("a", 1L));
        expect(JsonValues.parseNative("[1, 2.5]")).toBe(List.of(1L, 2.5));
        expect(failsWith(() -> JsonValues.parseNative("{"))).toBeTrue();
    }

    // ------------------------------------------------------------------ round trips

    static void nativeRoundTrip() {
        Object value = Map.of("a", List.of(1L, 2.5, "x", true), "b", "s");
        expect(JsonValues.toNative(JsonValues.fromNative(value))).toBe(value);
        for (Object scalar : new Object[] {"s", 7L, 1.5, true, false}) {
            expect(JsonValues.toNative(JsonValues.fromNative(scalar))).toBe(scalar);
        }
        expect(JsonValues.toNative(JsonValues.fromNative(null))).toBeNull();
    }

    static void complexRoundTrip() {
        String text = "{\"id\":7,\"name\":\"Ann \\\"A\\\"\",\"scores\":[1.5,2,-3e2],"
                + "\"nested\":{\"ok\":true,\"none\":null,\"list\":[[],{}]}}";
        JsonValue parsed = parse(text);
        expect(JsonValues.fromNative(JsonValues.toNative(parsed))).toBe(parsed);
    }

    // ------------------------------------------------------------------ value types

    static void valueTypesAreImmutableAndNullHostile() {
        Map<String, JsonValue> source = new LinkedHashMap<>();
        source.put("a", num(1));
        JsonObject o = new JsonObject(source);
        source.put("b", num(2)); // must not leak into the record
        expect(o.pairs().size()).toBe(1);
        expect(failsUnsupported(() -> o.pairs().put("c", num(3)))).toBeTrue();

        List<JsonValue> elems = new ArrayList<>(List.of(num(1)));
        JsonArray a = new JsonArray(elems);
        elems.add(num(2));
        expect(a.elements().size()).toBe(1);
        expect(failsUnsupported(() -> a.elements().add(num(9)))).toBeTrue();

        expect(throwsNpe(() -> new JsonString(null))).toBeTrue();
        expect(throwsNpe(() -> new JsonObject(null))).toBeTrue();
        expect(throwsNpe(() -> new JsonArray(null))).toBeTrue();
        expect(throwsNpe(() -> new JsonNumber(null))).toBeTrue();
        Map<String, JsonValue> nullValue = new java.util.HashMap<>();
        nullValue.put("k", null);
        expect(throwsNpe(() -> new JsonObject(nullValue))).toBeTrue();
        Map<String, JsonValue> nullKey = new java.util.HashMap<>();
        nullKey.put(null, num(1));
        expect(throwsNpe(() -> new JsonObject(nullKey))).toBeTrue();
        expect(throwsNpe(() -> new JsonArray(java.util.Arrays.asList((JsonValue) null)))).toBeTrue();
    }

    private static boolean failsUnsupported(Runnable r) {
        try {
            r.run();
            return false;
        } catch (UnsupportedOperationException e) {
            return true;
        }
    }

    private static boolean throwsNpe(Runnable r) {
        try {
            r.run();
            return false;
        } catch (NullPointerException e) {
            return true;
        }
    }

    static void valueEquality() {
        expect(new JsonNull()).toBe(JsonNull.INSTANCE);
        expect(new JsonBool(true)).toBe(JsonBool.TRUE);
        expect(JsonBool.TRUE).not().toBe(JsonBool.FALSE);
        expect(str("a")).not().toBe(str("b"));
        expect(num(1)).not().toBe(JsonNumber.of(1.0));
        expect(parse("[1,2]").hashCode()).toBe(parse("[1, 2]").hashCode());
        expect(parse("{\"a\":[1]}").toString()).toContain("JsonObject");
    }

    static void exhaustiveSwitchCoversAllVariants() {
        List<String> kinds = new ArrayList<>();
        for (JsonValue v : List.of(JsonObject.empty(), JsonArray.empty(), str("s"), num(1),
                JsonBool.TRUE, JsonNull.INSTANCE)) {
            kinds.add(switch (v) {
                case JsonObject o -> "object";
                case JsonArray a -> "array";
                case JsonString s -> "string";
                case JsonNumber n -> "number";
                case JsonBool b -> "bool";
                case JsonNull n -> "null";
            });
        }
        expect(kinds).toBe(List.of("object", "array", "string", "number", "bool", "null"));
    }

    // ------------------------------------------------------------------ AST level

    static void fromAstRejectsBadTrees() {
        expect(failsWith(() -> JsonValues.fromAst(null))).toBeTrue();
        expect(failsWith(() -> JsonValues.fromAst(new ASTNode("bogus")))).toBeTrue();
        expect(failsWith(() -> JsonValues.fromAst(new ASTNode("value")))).toBeTrue(); // no child
        expect(failsWith(() -> JsonValues.fromAst(new ASTNode("pair")))).toBeTrue(); // pair outside object
        // value whose only child is a structural token
        expect(failsWith(() -> JsonValues.fromAst(
                new ASTNode("value", List.of(tok("COMMA", ",")))))).toBeTrue();
        // pair with a key but no value
        ASTNode noValue = new ASTNode("object", List.of(
                new ASTNode("pair", List.of(tok("STRING", "\"k\"")))));
        expect(failsWith(() -> JsonValues.fromAst(noValue))).toBeTrue();
        // pair with a value but no key
        ASTNode noKey = new ASTNode("object", List.of(
                new ASTNode("pair", List.of(new ASTNode("value", List.of(tok("TRUE", "true")))))));
        expect(failsWith(() -> JsonValues.fromAst(noKey))).toBeTrue();
        expect(failsWith(() -> JsonValues.fromToken(null))).toBeTrue();
    }

    static void fromAstToleratesBareTokens() {
        // Array element that is a bare token rather than a wrapped 'value' node.
        ASTNode array = new ASTNode("array", List.of(
                tok("LBRACKET", "["), tok("NUMBER", "1"), tok("COMMA", ","),
                new ASTNode("value", List.of(tok("TRUE", "true"))), tok("RBRACKET", "]")));
        expect(JsonValues.fromAst(array)).toBe(new JsonArray(List.of(num(1), JsonBool.TRUE)));
        // Pair whose value is a bare token.
        ASTNode object = new ASTNode("object", List.of(
                tok("LBRACE", "{"),
                new ASTNode("pair", List.of(tok("STRING", "\"k\""), tok("COLON", ":"), tok("NULL", "null"))),
                tok("RBRACE", "}")));
        expect(JsonValues.fromAst(object)).toBe(new JsonObject(Map.of("k", JsonNull.INSTANCE)));
        // Doubly wrapped value (what the generic parser produces at the root).
        ASTNode wrapped = new ASTNode("value", List.of(
                new ASTNode("value", List.of(tok("STRING", "\"x\"")))));
        expect(JsonValues.fromAst(wrapped)).toBe(str("x"));
    }

    static void fromTokenRejectsStructuralTokens() {
        expect(failsWith(() -> JsonValues.fromToken(tok("LBRACE", "{")))).toBeTrue();
        expect(JsonValues.fromToken(tok("FALSE", "false"))).toBe(JsonBool.FALSE);
        expect(failsWith(() -> JsonValues.fromToken(tok("NUMBER", "1e")))).toBeTrue();
    }

    static void decodeStringDirect() {
        expect(JsonValues.decodeString("\"\"")).toBe("");
        expect(JsonValues.decodeString("\"a\\u0041\"")).toBe("aA");
        expect(failsWith(() -> JsonValues.decodeString("abc"))).toBeTrue(); // no quotes
        expect(failsWith(() -> JsonValues.decodeString("\""))).toBeTrue(); // single quote char
        expect(failsWith(() -> JsonValues.decodeString("\"\\\""))).toBeTrue(); // dangling backslash
        expect(failsWith(() -> JsonValues.decodeString("\"\\u00\""))).toBeTrue(); // truncated
        // Malformed content the lexer would normally filter out is still caught here.
        expect(failsWith(() -> JsonValues.decodeString("\"\\u12G4\""))).toBeTrue(); // bad hex digit
        expect(failsWith(() -> JsonValues.decodeString("\"\\qx\""))).toBeTrue(); // unknown escape
        expect(failsWith(() -> JsonValues.decodeString("\"a\nb\""))).toBeTrue(); // raw control char
    }

    static void depthLimitsApplyToAstAndNative() {
        int levels = JsonValues.MAX_DEPTH + 50;
        // Hand-built AST: array(value(array(value(... )))) nested past the limit.
        ASTNode ast = new ASTNode("array");
        for (int i = 0; i < levels; i++) {
            ast = new ASTNode("array", List.of(new ASTNode("value", List.of(ast))));
        }
        ASTNode deepAst = ast;
        expect(failsWith(() -> JsonValues.fromAst(deepAst))).toBeTrue();

        JsonValue value = JsonArray.empty();
        for (int i = 0; i < levels; i++) {
            value = new JsonArray(List.of(value));
        }
        JsonValue deepValue = value;
        expect(failsWith(() -> JsonValues.toNative(deepValue))).toBeTrue();
        expect(failsWith(() -> JsonValues.toNative(null))).toBeTrue();

        // Nesting right at a modest depth is fine.
        JsonValue ok = JsonArray.empty();
        for (int i = 0; i < 100; i++) {
            ok = new JsonArray(List.of(ok));
        }
        expect(JsonValues.fromNative(JsonValues.toNative(ok))).toBe(ok);
    }
}
