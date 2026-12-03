package com.codingadventures.rng;

import com.codingadventures.testbootstrap.l0.BootstrapAssertionError;
import com.codingadventures.testbootstrap.l0.L0Runner;
import com.codingadventures.testbootstrap.l0.Suite;
import com.codingadventures.testbootstrap.l0.Verdict;
import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.List;

import static com.codingadventures.testbootstrap.l0.Expect.expect;
import static com.codingadventures.testbootstrap.l0.Expect.expectThrown;

/**
 * The shared rng corpus (spec rng.md, "Conformance corpus"), read from its
 * flat form {@code code/specs/fixtures/rng-v1/cases.txt}.
 *
 * <p>The corpus pins exact outputs every language's rng package must
 * reproduce; its results come from the independent reference
 * {@code code/scripts/rng_conformance.py}. Each line is whitespace-separated:
 *
 * <pre>
 *   case &lt;id&gt; &lt;generator&gt; &lt;seed&gt;
 *   next_u32 &lt;result&gt;
 *   next_u64 &lt;result&gt;
 *   next_float &lt;16 hex digits of the IEEE-754 bits&gt;
 *   next_int_in_range &lt;min&gt; &lt;max&gt; &lt;result | error&gt;
 *   end
 * </pre>
 *
 * <p>Gradle runs tests from the project directory, so the path is relative
 * to {@code code/packages/java/rng}. Java has no unsigned long; u32 and u64
 * values are compared through {@link Long#parseUnsignedLong}.
 */
public final class ConformanceTest {

    private ConformanceTest() {}

    public static void main(String[] args) {
        Suite suite = new Suite();
        register(suite);
        System.exit(L0Runner.runMain(suite, args));
    }

    /** The three generators behind one interface. */
    private interface AnyRng {
        long u32();
        long u64();
        double f64();
        long inRange(long min, long max);
    }

    private static AnyRng make(String name, long seed) {
        switch (name) {
            case "lcg": {
                Rng.Lcg g = Rng.Lcg.of(seed);
                return new AnyRng() {
                    public long u32() { return g.nextU32(); }
                    public long u64() { return g.nextU64(); }
                    public double f64() { return g.nextFloat(); }
                    public long inRange(long a, long b) { return g.nextIntInRange(a, b); }
                };
            }
            case "xorshift64": {
                Rng.Xorshift64 g = Rng.Xorshift64.of(seed);
                return new AnyRng() {
                    public long u32() { return g.nextU32(); }
                    public long u64() { return g.nextU64(); }
                    public double f64() { return g.nextFloat(); }
                    public long inRange(long a, long b) { return g.nextIntInRange(a, b); }
                };
            }
            case "pcg32": {
                Rng.Pcg32 g = Rng.Pcg32.of(seed);
                return new AnyRng() {
                    public long u32() { return g.nextU32(); }
                    public long u64() { return g.nextU64(); }
                    public double f64() { return g.nextFloat(); }
                    public long inRange(long a, long b) { return g.nextIntInRange(a, b); }
                };
            }
            default:
                throw new IllegalArgumentException("unknown generator " + name);
        }
    }

    private static void check(boolean condition, String message) {
        if (!condition) {
            throw new BootstrapAssertionError(message);
        }
    }

    static void register(Suite suite) {
        suite.add("conformance/every_corpus_case_matches", ctx -> {
            List<String> lines;
            try {
                lines = Files.readAllLines(
                        Path.of("../../../specs/fixtures/rng-v1/cases.txt"), StandardCharsets.UTF_8);
            } catch (IOException e) {
                throw new BootstrapAssertionError("failed reading corpus: " + e.getMessage());
            }
            int cases = 0;
            int calls = 0;
            String id = "";
            AnyRng g = null;
            for (String line : lines) {
                if (line.startsWith("#") || line.isEmpty()) {
                    continue;
                }
                String[] t = line.split(" ");
                switch (t[0]) {
                    case "case":
                        id = t[1];
                        g = make(t[2], Long.parseUnsignedLong(t[3]));
                        cases++;
                        break;
                    case "end":
                        g = null;
                        break;
                    case "next_u32":
                        calls++;
                        expect(g.u32()).toBe(Long.parseUnsignedLong(t[1]));
                        break;
                    case "next_u64":
                        calls++;
                        expect(g.u64()).toBe(Long.parseUnsignedLong(t[1]));
                        break;
                    case "next_float":
                        calls++;
                        expect(Double.doubleToRawLongBits(g.f64())).toBe(Long.parseUnsignedLong(t[1], 16));
                        break;
                    case "next_int_in_range": {
                        calls++;
                        final long min = Long.parseLong(t[1]);
                        final long max = Long.parseLong(t[2]);
                        final AnyRng gen = g;
                        if (t[3].equals("error")) {
                            // Thrown before any draw, so the sequence carries on.
                            expectThrown(() -> gen.inRange(min, max))
                                .toThrow(IllegalArgumentException.class);
                        } else {
                            expect(gen.inRange(min, max)).toBe(Long.parseLong(t[3]));
                        }
                        break;
                    }
                    default:
                        throw new BootstrapAssertionError("malformed corpus line: " + line);
                }
            }
            // Guard against a truncated or empty file passing vacuously.
            check(cases >= 27, "cases: " + cases);
            check(calls >= 150, "calls: " + calls);
            return Verdict.PASS;
        });

        // ── Regressions for the v1 range bug ─────────────────────────────────────

        suite.add("regression/whole_long_domain_no_divide_by_zero", ctx -> {
            Rng.Lcg g = Rng.Lcg.of(3);
            boolean negative = false;
            boolean positive = false;
            for (int i = 0; i < 64; i++) {
                long v = g.nextIntInRange(Long.MIN_VALUE, Long.MAX_VALUE);
                negative |= v < 0;
                positive |= v > 0;
            }
            expect(negative && positive).toBeTrue();
            return Verdict.PASS;
        });

        suite.add("regression/wide_ranges_reach_beyond_2_to_32", ctx -> {
            Rng.Pcg32 g = Rng.Pcg32.of(3);
            boolean beyond = false;
            for (int i = 0; i < 64; i++) {
                beyond |= g.nextIntInRange(0, 1L << 40) >= 1L << 32;
            }
            expect(beyond).toBeTrue();
            return Verdict.PASS;
        });

        suite.add("regression/half_domain_plus_one_terminates", ctx -> {
            Rng.Xorshift64 g = Rng.Xorshift64.of(3);
            for (int i = 0; i < 100; i++) {
                expect(g.nextIntInRange(Long.MIN_VALUE, 0) <= 0).toBeTrue();
            }
            return Verdict.PASS;
        });
    }
}
