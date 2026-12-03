// ============================================================================
// RngTest.java — Unit Tests for Lcg, Xorshift64, and Pcg32
// ============================================================================
//
// Test strategy:
//   1. Known reference values (seed=1) — cross-checked against the Go
//      implementation to confirm identical bit-for-bit output.
//   2. Independence — each fresh instance from the same seed produces
//      the same sequence.
//   3. Different seeds produce different sequences.
//   4. nextU64 consistency — should equal (hi << 32) | lo.
//   5. nextFloat in [0.0, 1.0).
//   6. nextIntInRange distribution and boundary conditions.
//   7. Edge cases: seed 0 (Xorshift64 replaces it with 1), large seeds.
// ============================================================================

package com.codingadventures.rng;

import com.codingadventures.testbootstrap.l0.BootstrapAssertionError;
import com.codingadventures.testbootstrap.l0.L0Runner;
import com.codingadventures.testbootstrap.l0.Suite;
import com.codingadventures.testbootstrap.l0.Verdict;

import static com.codingadventures.testbootstrap.l0.Expect.expect;

public final class RngTest {

    private RngTest() {}

    public static void main(String[] args) {
        Suite suite = new Suite();
        register(suite);
        ConformanceTest.register(suite);
        System.exit(L0Runner.runMain(suite, args));
    }

    private static void check(boolean condition, String message) {
        if (!condition) {
            throw new BootstrapAssertionError(message);
        }
    }

    static void register(Suite suite) {

        // =====================================================================
        // Known reference values (seed = 1, verified against Go implementation)
        // =====================================================================

        suite.add("rng/lcg_seed_1_first_three_values", ctx -> {
            Rng.Lcg g = Rng.Lcg.of(1L);
            expect(g.nextU32()).toBe(1817669548L);
            expect(g.nextU32()).toBe(2187888307L);
            expect(g.nextU32()).toBe(2784682393L);
            return Verdict.PASS;
        });

        suite.add("rng/xorshift64_seed_1_first_three_values", ctx -> {
            Rng.Xorshift64 g = Rng.Xorshift64.of(1L);
            expect(g.nextU32()).toBe(1082269761L);
            expect(g.nextU32()).toBe(201397313L);
            expect(g.nextU32()).toBe(1854285353L);
            return Verdict.PASS;
        });

        suite.add("rng/pcg32_seed_1_first_three_values", ctx -> {
            Rng.Pcg32 g = Rng.Pcg32.of(1L);
            expect(g.nextU32()).toBe(1412771199L);
            expect(g.nextU32()).toBe(1791099446L);
            expect(g.nextU32()).toBe(124312908L);
            return Verdict.PASS;
        });

        // =====================================================================
        // Reproducibility — same seed -> same sequence
        // =====================================================================

        suite.add("rng/lcg_reproducible", ctx -> {
            Rng.Lcg a = Rng.Lcg.of(42L);
            Rng.Lcg b = Rng.Lcg.of(42L);
            for (int i = 0; i < 10; i++) {
                expect(a.nextU32()).toBe(b.nextU32());
            }
            return Verdict.PASS;
        });

        suite.add("rng/xorshift64_reproducible", ctx -> {
            Rng.Xorshift64 a = Rng.Xorshift64.of(42L);
            Rng.Xorshift64 b = Rng.Xorshift64.of(42L);
            for (int i = 0; i < 10; i++) {
                expect(a.nextU32()).toBe(b.nextU32());
            }
            return Verdict.PASS;
        });

        suite.add("rng/pcg32_reproducible", ctx -> {
            Rng.Pcg32 a = Rng.Pcg32.of(42L);
            Rng.Pcg32 b = Rng.Pcg32.of(42L);
            for (int i = 0; i < 10; i++) {
                expect(a.nextU32()).toBe(b.nextU32());
            }
            return Verdict.PASS;
        });

        // =====================================================================
        // Different seeds -> different sequences
        // =====================================================================

        suite.add("rng/lcg_different_seeds_different_output", ctx -> {
            Rng.Lcg a = Rng.Lcg.of(1L);
            Rng.Lcg b = Rng.Lcg.of(2L);
            expect(a.nextU32()).not().toBe(b.nextU32());
            return Verdict.PASS;
        });

        suite.add("rng/xorshift64_different_seeds_different_output", ctx -> {
            Rng.Xorshift64 a = Rng.Xorshift64.of(1L);
            Rng.Xorshift64 b = Rng.Xorshift64.of(2L);
            expect(a.nextU32()).not().toBe(b.nextU32());
            return Verdict.PASS;
        });

        suite.add("rng/pcg32_different_seeds_different_output", ctx -> {
            Rng.Pcg32 a = Rng.Pcg32.of(1L);
            Rng.Pcg32 b = Rng.Pcg32.of(2L);
            expect(a.nextU32()).not().toBe(b.nextU32());
            return Verdict.PASS;
        });

        // =====================================================================
        // nextU32 range — all values must be in [0, 2^32)
        // =====================================================================

        suite.add("rng/lcg_next_u32_in_range", ctx -> {
            Rng.Lcg g = Rng.Lcg.of(999L);
            for (int i = 0; i < 1000; i++) {
                long v = g.nextU32();
                check(v >= 0 && v < 4294967296L, "LCG nextU32 out of range: " + v);
            }
            return Verdict.PASS;
        });

        suite.add("rng/xorshift64_next_u32_in_range", ctx -> {
            Rng.Xorshift64 g = Rng.Xorshift64.of(999L);
            for (int i = 0; i < 1000; i++) {
                long v = g.nextU32();
                check(v >= 0 && v < 4294967296L, "Xorshift64 nextU32 out of range: " + v);
            }
            return Verdict.PASS;
        });

        suite.add("rng/pcg32_next_u32_in_range", ctx -> {
            Rng.Pcg32 g = Rng.Pcg32.of(999L);
            for (int i = 0; i < 1000; i++) {
                long v = g.nextU32();
                check(v >= 0 && v < 4294967296L, "PCG32 nextU32 out of range: " + v);
            }
            return Verdict.PASS;
        });

        // =====================================================================
        // nextU64 consistency — should equal (hi << 32) | lo from nextU32 pairs
        // =====================================================================

        suite.add("rng/lcg_next_u64_consistent_with_next_u32_pairs", ctx -> {
            Rng.Lcg ref = Rng.Lcg.of(7L);
            long hi = ref.nextU32();
            long lo = ref.nextU32();
            long expected = (hi << 32) | lo;

            Rng.Lcg g = Rng.Lcg.of(7L);
            expect(g.nextU64()).toBe(expected);
            return Verdict.PASS;
        });

        suite.add("rng/xorshift64_next_u64_consistent_with_next_u32_pairs", ctx -> {
            Rng.Xorshift64 ref = Rng.Xorshift64.of(7L);
            long hi = ref.nextU32();
            long lo = ref.nextU32();
            long expected = (hi << 32) | lo;

            Rng.Xorshift64 g = Rng.Xorshift64.of(7L);
            expect(g.nextU64()).toBe(expected);
            return Verdict.PASS;
        });

        suite.add("rng/pcg32_next_u64_consistent_with_next_u32_pairs", ctx -> {
            Rng.Pcg32 ref = Rng.Pcg32.of(7L);
            long hi = ref.nextU32();
            long lo = ref.nextU32();
            long expected = (hi << 32) | lo;

            Rng.Pcg32 g = Rng.Pcg32.of(7L);
            expect(g.nextU64()).toBe(expected);
            return Verdict.PASS;
        });

        // =====================================================================
        // nextFloat — must be in [0.0, 1.0)
        // =====================================================================

        suite.add("rng/lcg_next_float_in_range", ctx -> {
            Rng.Lcg g = Rng.Lcg.of(5L);
            for (int i = 0; i < 1000; i++) {
                double v = g.nextFloat();
                check(v >= 0.0 && v < 1.0, "LCG nextFloat out of range: " + v);
            }
            return Verdict.PASS;
        });

        suite.add("rng/xorshift64_next_float_in_range", ctx -> {
            Rng.Xorshift64 g = Rng.Xorshift64.of(5L);
            for (int i = 0; i < 1000; i++) {
                double v = g.nextFloat();
                check(v >= 0.0 && v < 1.0, "Xorshift64 nextFloat out of range: " + v);
            }
            return Verdict.PASS;
        });

        suite.add("rng/pcg32_next_float_in_range", ctx -> {
            Rng.Pcg32 g = Rng.Pcg32.of(5L);
            for (int i = 0; i < 1000; i++) {
                double v = g.nextFloat();
                check(v >= 0.0 && v < 1.0, "PCG32 nextFloat out of range: " + v);
            }
            return Verdict.PASS;
        });

        // =====================================================================
        // nextIntInRange — boundary and distribution checks
        // =====================================================================

        suite.add("rng/lcg_next_int_in_range_all_in_bounds", ctx -> {
            Rng.Lcg g = Rng.Lcg.of(3L);
            for (int i = 0; i < 1000; i++) {
                long v = g.nextIntInRange(1, 6);
                check(v >= 1 && v <= 6, "LCG die roll out of range: " + v);
            }
            return Verdict.PASS;
        });

        suite.add("rng/xorshift64_next_int_in_range_all_in_bounds", ctx -> {
            Rng.Xorshift64 g = Rng.Xorshift64.of(3L);
            for (int i = 0; i < 1000; i++) {
                long v = g.nextIntInRange(1, 6);
                check(v >= 1 && v <= 6, "Xorshift64 die roll out of range: " + v);
            }
            return Verdict.PASS;
        });

        suite.add("rng/pcg32_next_int_in_range_all_in_bounds", ctx -> {
            Rng.Pcg32 g = Rng.Pcg32.of(3L);
            for (int i = 0; i < 1000; i++) {
                long v = g.nextIntInRange(1, 6);
                check(v >= 1 && v <= 6, "PCG32 die roll out of range: " + v);
            }
            return Verdict.PASS;
        });

        suite.add("rng/next_int_in_range_size_one", ctx -> {
            Rng.Lcg lcg = Rng.Lcg.of(0L);
            Rng.Xorshift64 xs = Rng.Xorshift64.of(0L);
            Rng.Pcg32 pcg = Rng.Pcg32.of(0L);
            for (int i = 0; i < 20; i++) {
                expect(lcg.nextIntInRange(7, 7)).toBe(7L);
                expect(xs.nextIntInRange(7, 7)).toBe(7L);
                expect(pcg.nextIntInRange(7, 7)).toBe(7L);
            }
            return Verdict.PASS;
        });

        // =====================================================================
        // Edge case: Xorshift64 seed 0 is replaced with 1
        // =====================================================================

        suite.add("rng/xorshift64_seed_0_equivalent_to_seed_1", ctx -> {
            Rng.Xorshift64 fromZero = Rng.Xorshift64.of(0L);
            Rng.Xorshift64 fromOne = Rng.Xorshift64.of(1L);
            for (int i = 0; i < 5; i++) {
                expect(fromZero.nextU32()).toBe(fromOne.nextU32());
            }
            return Verdict.PASS;
        });

        // =====================================================================
        // Large seeds — verify generators work with large / negative-looking longs
        // =====================================================================

        suite.add("rng/lcg_large_seed_does_not_throw", ctx -> {
            Rng.Lcg g = Rng.Lcg.of(Long.MAX_VALUE);
            for (int i = 0; i < 100; i++) g.nextU32();
            return Verdict.PASS;
        });

        suite.add("rng/xorshift64_large_seed_does_not_throw", ctx -> {
            Rng.Xorshift64 g = Rng.Xorshift64.of(Long.MAX_VALUE);
            for (int i = 0; i < 100; i++) g.nextU32();
            return Verdict.PASS;
        });

        suite.add("rng/pcg32_large_seed_does_not_throw", ctx -> {
            Rng.Pcg32 g = Rng.Pcg32.of(Long.MAX_VALUE);
            for (int i = 0; i < 100; i++) g.nextU32();
            return Verdict.PASS;
        });

        // =====================================================================
        // PCG32 seed=0 produces non-zero output (initseq warms up state)
        // =====================================================================

        suite.add("rng/pcg32_seed_0_is_non_trivial", ctx -> {
            Rng.Pcg32 g = Rng.Pcg32.of(0L);
            long v = g.nextU32();
            check(v > 0, "PCG32 seed=0 first output should be non-zero");
            return Verdict.PASS;
        });
    }
}
