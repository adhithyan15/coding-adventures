// ============================================================================
// ConformanceTest.java — bit-exact conformance against the TRIG-REF-1 vectors
// ============================================================================
//
// code/specs/fixtures/trig-reference-v1 holds every vector as one row
//
//     op <TAB> x <TAB> y <TAB> cr <TAB> flags
//
// where x and y are IEEE binary64 *bit patterns* (16 lowercase hex digits),
// never decimals.  This test decodes x with Double.longBitsToDouble, calls the
// public function, encodes the result with Double.doubleToRawLongBits and
// compares the two 64-bit integers (PHY00a 6.5).  Printed doubles are never
// compared: they hide the last digits.  The only relaxation is NaN, which
// matches any NaN (VER04p "same": payload and sign of a NaN are not portable).
//
// Three kinds of check live here:
//
//   1. fixture integrity  — the files on disk are the ones the manifest hashes;
//   2. bit-for-bit match  — every row, per group, with failing rows counted per op;
//   3. accuracy vs `cr`   — every row that carries a correctly rounded value is
//                           within the stated number of representable steps.
//
// plus the constants (their bits are asserted, PHY00a 6.5 e) and the named
// contract points of PHY00a 3.3.

package com.codingadventures.trig;

import static com.codingadventures.testbootstrap.l0.Expect.expect;
import static com.codingadventures.testbootstrap.l0.Expect.expectThrown;

import com.codingadventures.testbootstrap.l0.BootstrapAssertionError;
import com.codingadventures.testbootstrap.l0.L0Runner;
import com.codingadventures.testbootstrap.l0.Suite;
import com.codingadventures.testbootstrap.l0.Verdict;
import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.Paths;
import java.security.MessageDigest;
import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import java.util.TreeMap;
import java.util.regex.Matcher;
import java.util.regex.Pattern;

class ConformanceTest {

    /** Gradle runs tests with the project directory (code/packages/java/trig) as cwd. */
    private static final Path FIXTURE =
        Paths.get("../../../specs/fixtures/trig-reference-v1");

    private static final String[] GROUPS = {"edge", "sweep-binade", "sweep-cw", "sweep-prng"};
    private static final long QNAN_BITS = 0x7FF8000000000000L;

    /** One parsed fixture row. */
    private record Row(String op, String x, String y, String cr, String flags) {}

    @FunctionalInterface
    private interface CheckedAction {
        void run() throws Exception;
    }

    private static void addChecked(Suite suite, String id, CheckedAction action) {
        suite.add(id, ctx -> {
            try {
                action.run();
                return Verdict.PASS;
            } catch (BootstrapAssertionError e) {
                throw e;
            } catch (Exception e) {
                throw new RuntimeException(e);
            }
        });
    }

    private static void assertTrue(boolean condition, String message) {
        if (!condition) {
            throw new BootstrapAssertionError(message);
        }
    }

    private static void assertClose(double expected, double actual, double delta) {
        if (Double.compare(expected, actual) != 0 && !(Math.abs(expected - actual) <= delta)) {
            throw new BootstrapAssertionError(
                "expected " + actual + " to be within " + delta + " of " + expected);
        }
    }

    // -------------------------------------------------------------------------
    // Helpers: bit casts, parsing, dispatch
    // -------------------------------------------------------------------------

    private static double fromHex(String hex) {
        return Double.longBitsToDouble(Long.parseUnsignedLong(hex, 16));
    }

    private static long bitsOf(double v) {
        return Double.doubleToRawLongBits(v);
    }

    private static List<Row> load(String group) throws IOException {
        String text = Files.readString(FIXTURE.resolve(group + ".tsv"), StandardCharsets.UTF_8);
        assertTrue(text.endsWith("\n"), group + ": final newline");
        List<Row> rows = new ArrayList<>();
        for (String line : text.split("\n", -1)) {
            if (line.isEmpty()) {
                continue;
            }
            String[] f = line.split("\t", -1);
            assertTrue(f.length == 5, "expected 5 fields on line: " + line);
            rows.add(new Row(f[0], f[1], f[2], f[3], f[4]));
        }
        return rows;
    }

    /** Call the public function named by {@code op}; an unknown op fails the test. */
    private static double call(String op, String x) {
        if (op.equals("atan2")) {
            int comma = x.indexOf(',');
            return Trig.atan2(fromHex(x.substring(0, comma)), fromHex(x.substring(comma + 1)));
        }
        double v = fromHex(x);
        switch (op) {
            case "sin":     return Trig.sin(v);
            case "cos":     return Trig.cos(v);
            case "tan":     return Trig.tan(v);
            case "radians": return Trig.radians(v);
            case "degrees": return Trig.degrees(v);
            case "sqrt":    return Trig.sqrt(v);
            case "atan":    return Trig.atan(v);
            default:
                throw new BootstrapAssertionError("unknown op in fixture: " + op);
        }
    }

    /** True when the row's result matches the reference under VER04p "same". */
    private static boolean matches(Row r) {
        if (r.y().equals("error")) {
            // sqrt of a negative: this port's idiomatic error is ArithmeticException.
            try {
                call(r.op(), r.x());
            } catch (ArithmeticException expected) {
                return true;
            }
            return false;
        }
        double got = call(r.op(), r.x());
        long want = Long.parseUnsignedLong(r.y(), 16);
        if (want == QNAN_BITS) {
            return Double.isNaN(got);
        }
        return bitsOf(got) == want;
    }

    // -------------------------------------------------------------------------
    // 1. Fixture integrity
    // -------------------------------------------------------------------------

    private static String manifest() throws IOException {
        return Files.readString(FIXTURE.resolve("manifest.json"), StandardCharsets.UTF_8);
    }

    private static long manifestConstant(String name) throws IOException {
        Matcher c = Pattern.compile("\"" + name + "\": \"([0-9a-f]{16})\"").matcher(manifest());
        assertTrue(c.find(), "manifest constant " + name);
        return Long.parseUnsignedLong(c.group(1), 16);
    }

    // -------------------------------------------------------------------------
    // 2. Bit-for-bit match, per group, failing rows counted per op
    // -------------------------------------------------------------------------

    private static void checkGroup(String group) throws IOException {
        Map<String, Integer> failing = new TreeMap<>();
        List<String> first = new ArrayList<>();
        int checked = 0;
        for (Row r : load(group)) {
            checked++;
            if (!matches(r)) {
                failing.merge(r.op(), 1, Integer::sum);
                if (first.size() < 8) {
                    first.add(r.op() + " " + r.x() + " want " + r.y());
                }
            }
        }
        assertTrue(checked > 0, group + " has rows");
        assertTrue(failing.isEmpty(),
            group + ": failing rows per op " + failing + "; first " + first);
    }

    /** Map a double's bits onto a monotone integer line so that steps can be counted. */
    private static long ordered(long bits) {
        long mag = bits & 0x7FFFFFFFFFFFFFFFL;
        return bits < 0 ? -mag : mag;
    }

    static void register(Suite suite) {
        addChecked(suite, "conformance_manifestHashesAndCountsMatchTheFiles", () -> {
            String m = manifest();
            assertTrue(m.contains("\"algorithm\": \"TRIG-REF-1\""), "manifest algorithm");
            for (String group : GROUPS) {
                byte[] data = Files.readAllBytes(FIXTURE.resolve(group + ".tsv"));
                StringBuilder sha = new StringBuilder();
                for (byte b : MessageDigest.getInstance("SHA-256").digest(data)) {
                    sha.append(String.format("%02x", b));
                }
                Matcher g = Pattern.compile(
                    "\"file\": \"" + group + "\\.tsv\",\\s*\"name\": \"" + group
                        + "\",\\s*\"rows\": (\\d+),\\s*\"sha256\": \"([0-9a-f]{64})\"").matcher(m);
                assertTrue(g.find(), "manifest group " + group);
                expect(sha.toString()).toBe(g.group(2));
                long newlines = 0;
                for (byte b : data) {
                    if (b == '\n') {
                        newlines++;
                    }
                }
                expect(newlines).toBe(Long.parseLong(g.group(1)));
            }
        });

        addChecked(suite, "conformance_rowSyntaxIsClosed", () -> {
            Pattern hex = Pattern.compile("[0-9a-f]{16}");
            List<String> ops = List.of("sin", "cos", "tan", "radians", "degrees", "sqrt", "atan", "atan2");
            for (String group : GROUPS) {
                for (Row r : load(group)) {
                    assertTrue(ops.contains(r.op()), "op " + r.op());
                    String[] inputs = r.op().equals("atan2") ? r.x().split(",") : new String[] {r.x()};
                    expect(inputs.length).toBe(r.op().equals("atan2") ? 2 : 1);
                    for (String in : inputs) {
                        assertTrue(hex.matcher(in).matches(), "x field " + in);
                    }
                    assertTrue(r.y().equals("error") || hex.matcher(r.y()).matches(), "y " + r.y());
                    assertTrue(r.cr().equals("-") || hex.matcher(r.cr()).matches(), "cr " + r.cr());
                }
            }
        });

        addChecked(suite, "conformance_constantsMatchTheManifest", () -> {
            expect(bitsOf(Trig.PI)).toBe(manifestConstant("PI"));
            expect(bitsOf(Trig.TWO_PI)).toBe(manifestConstant("TWO_PI"));
            expect(bitsOf(Trig.HALF_PI)).toBe(manifestConstant("HALF_PI"));
            expect(bitsOf(Trig.INV_PIO2)).toBe(manifestConstant("INV_PIO2"));
            for (int i = 0; i < 5; i++) {
                expect(bitsOf(Trig.PIO2[i])).toBe(manifestConstant("PIO2_" + (i + 1)));
            }
            expect(bitsOf(Trig.MAGIC)).toBe(manifestConstant("MAGIC"));
            expect(bitsOf(Trig.LIMIT)).toBe(manifestConstant("LIMIT"));
            expect(bitsOf(Trig.TINY)).toBe(manifestConstant("TINY"));
            for (int n = 1; n <= 9; n++) {
                expect(bitsOf(Trig.S[n])).toBe(manifestConstant("S" + n));
            }
            for (int n = 2; n <= 9; n++) {
                expect(bitsOf(Trig.C[n])).toBe(manifestConstant("C" + n));
            }
            expect(bitsOf(Trig.RAD_PER_DEG)).toBe(manifestConstant("RAD_PER_DEG"));
            expect(bitsOf(Trig.DEG_PER_RAD)).toBe(manifestConstant("DEG_PER_RAD"));
        });

        suite.add("conformance_decimalLiteralsHaveThePinnedBits", ctx -> {
            expect(bitsOf(1e-15)).toBe(0x3CD203AF9EE75616L);
            expect(bitsOf(1.0e308)).toBe(0x7FE1CCF385EBC8A0L);
            expect(bitsOf(1e-17)).toBe(0x3C670EF54646D497L);
            expect(bitsOf(1e-300)).toBe(0x01A56E1FC2F8F359L);
            expect(bitsOf(7.450580596923828e-9)).toBe(0x3E40000000000000L);
            return Verdict.PASS;
        });

        suite.add("conformance_degreeConstantsEqualTheDivisions", ctx -> {
            expect(Trig.PI / 180.0).toBe(Trig.RAD_PER_DEG);
            expect(180.0 / Trig.PI).toBe(Trig.DEG_PER_RAD);
            return Verdict.PASS;
        });

        addChecked(suite, "conformance_edgeVectorsMatchBitForBit", () -> checkGroup("edge"));
        addChecked(suite, "conformance_sweepBinadeVectorsMatchBitForBit", () -> checkGroup("sweep-binade"));
        addChecked(suite, "conformance_sweepCwVectorsMatchBitForBit", () -> checkGroup("sweep-cw"));
        addChecked(suite, "conformance_sweepPrngVectorsMatchBitForBit", () -> checkGroup("sweep-prng"));

        addChecked(suite, "conformance_accuracyAgainstTheCorrectlyRoundedColumn", () -> {
            Map<String, Long> limit = Map.of("sin", 3L, "cos", 3L, "radians", 1L, "degrees", 1L);
            String noClaim = "tan";
            Map<String, Long> worst = new TreeMap<>();
            for (String group : GROUPS) {
                for (Row r : load(group)) {
                    if (r.cr().equals("-") || r.op().equals(noClaim)) {
                        continue;
                    }
                    assertTrue(limit.containsKey(r.op()),
                        "op " + r.op() + " has a cr value but no accuracy limit");
                    long got = bitsOf(call(r.op(), r.x()));
                    long steps = Math.abs(ordered(got) - ordered(Long.parseUnsignedLong(r.cr(), 16)));
                    worst.merge(r.op(), steps, Math::max);
                }
            }
            for (Map.Entry<String, Long> e : limit.entrySet()) {
                long w = worst.getOrDefault(e.getKey(), 0L);
                assertTrue(w <= e.getValue(), e.getKey() + ": worst " + w + " steps > " + e.getValue());
            }
        });

        suite.add("conformance_anUnknownOpFails", ctx -> {
            expectThrown(() -> call("sinh", "0000000000000000"))
                .toThrow(BootstrapAssertionError.class);
            return Verdict.PASS;
        });

        suite.add("conformance_sinOfNegativeZeroIsNegativeZero", ctx -> {
            expect(bitsOf(Trig.sin(-0.0))).toBe(0x8000000000000000L);
            expect(bitsOf(Trig.sin(0.0))).toBe(0L);
            return Verdict.PASS;
        });

        suite.add("conformance_cosOfZeroIsOne", ctx -> {
            expect(Trig.cos(0.0)).toBe(1.0);
            expect(Trig.cos(-0.0)).toBe(1.0);
            return Verdict.PASS;
        });

        suite.add("conformance_tinyArgumentsAreReturnedUnchanged", ctx -> {
            double tiny = fromHex("3e3fffffffffffff");
            expect(bitsOf(Trig.sin(tiny))).toBe(bitsOf(tiny));
            expect(bitsOf(Trig.sin(Double.MIN_VALUE))).toBe(bitsOf(Double.MIN_VALUE));
            expect(Trig.cos(tiny)).toBe(1.0);
            return Verdict.PASS;
        });

        suite.add("conformance_outsideTheDomainIsNaN", ctx -> {
            double[] xs = {
                Double.NaN, Double.POSITIVE_INFINITY, Double.NEGATIVE_INFINITY, 1e20,
                536870912.0 * (1.0 + 0x1p-52), Double.MAX_VALUE,
            };
            for (double x : xs) {
                assertTrue(Double.isNaN(Trig.sin(x)), "sin " + x);
                assertTrue(Double.isNaN(Trig.cos(x)), "cos " + x);
                assertTrue(Double.isNaN(Trig.tan(x)), "tan " + x);
            }
            return Verdict.PASS;
        });

        suite.add("conformance_theLastInDomainValueIsFinite", ctx -> {
            expect(bitsOf(Trig.sin(536870912.0))).toBe(0x3FD4E67C0E2622DFL);
            expect(bitsOf(Trig.cos(536870912.0))).toBe(0xBFEE3EDD2DFEEF90L);
            return Verdict.PASS;
        });

        suite.add("conformance_radiansAndDegreesAreSingleMultiplies", ctx -> {
            expect(Trig.radians(180.0)).toBe(Trig.PI);
            expect(Trig.degrees(Trig.PI)).toBe(180.0);
            expect(Trig.degrees(1.7e308)).toBe(Double.POSITIVE_INFINITY);
            expect(Trig.radians(Double.NaN)).toBeNaN();
            expect(bitsOf(Trig.radians(-0.0))).toBe(0x8000000000000000L);
            expect(bitsOf(Trig.degrees(-0.0))).toBe(0x8000000000000000L);
            return Verdict.PASS;
        });

        suite.add("conformance_tanPoleSentinel", ctx -> {
            expect(Trig.tan(Trig.HALF_PI)).toBe(1e308);
            expect(Trig.tan(-Trig.HALF_PI)).toBe(-1e308);
            return Verdict.PASS;
        });

        suite.add("conformance_atan2OfNaNIsNaN", ctx -> {
            double nan = Double.NaN;
            expect(Trig.atan2(nan, 1.0)).toBeNaN();
            expect(Trig.atan2(1.0, nan)).toBeNaN();
            expect(Trig.atan2(-1.0, nan)).toBeNaN();
            expect(Trig.atan2(nan, nan)).toBeNaN();
            expect(Trig.atan2(nan, -1.0)).toBeNaN();
            expect(Trig.atan2(nan, 0.0)).toBeNaN();
            return Verdict.PASS;
        });

        suite.add("conformance_atan2PinnedConventions", ctx -> {
            expect(Trig.atan2(-0.0, -1.0)).toBe(Trig.PI);
            expect(Trig.atan2(0.0, 0.0)).toBe(0.0);
            expect(Trig.atan2(Double.POSITIVE_INFINITY, Double.POSITIVE_INFINITY)).toBeNaN();
            expect(Trig.atan2(1e300, 1e-300)).toBe(Trig.HALF_PI);
            return Verdict.PASS;
        });

        suite.add("conformance_atanKeepsTheSignOfZero", ctx -> {
            expect(bitsOf(Trig.atan(-0.0))).toBe(0x8000000000000000L);
            return Verdict.PASS;
        });

        suite.add("conformance_negativeQuadrantArithmetic", ctx -> {
            expect(Trig.sin(-Trig.HALF_PI)).toBe(-Trig.sin(Trig.HALF_PI));
            assertClose(0.0, Trig.cos(-5 * Trig.HALF_PI), 1e-15);
            expect(Double.isNaN(Trig.sin(-5 * Trig.HALF_PI))).toBeFalse();
            return Verdict.PASS;
        });
    }

    public static void main(String[] args) {
        Suite suite = new Suite();
        register(suite);
        System.exit(L0Runner.runMain(suite, args));
    }
}
