// ============================================================================
// RngTest.kt — Unit Tests for Lcg, Xorshift64, and Pcg32
// ============================================================================
//
// Test strategy:
//   1. Known reference values (seed=1) — cross-checked against the Go
//      implementation to confirm identical bit-for-bit output.
//   2. Reproducibility — same seed -> same sequence (independent instances).
//   3. Different seeds produce different sequences.
//   4. nextU64 consistency — must equal (hi shl 32) or lo.
//   5. nextFloat in [0.0, 1.0).
//   6. nextIntInRange bounds and edge cases.
//   7. Edge cases: seed 0 (Xorshift64), large seeds, PCG32 seed 0 non-trivial.
// ============================================================================

package com.codingadventures.rng

import com.codingadventures.testbootstrapkt.l0.BootstrapAssertionError
import com.codingadventures.testbootstrapkt.l0.L0Runner
import com.codingadventures.testbootstrapkt.l0.Suite
import com.codingadventures.testbootstrapkt.l0.Verdict
import com.codingadventures.testbootstrapkt.l0.expect
import kotlin.system.exitProcess

fun main(args: Array<String>) {
    val suite = Suite()
    registerRngTests(suite)
    registerConformanceTests(suite)
    exitProcess(L0Runner.runMain(suite, args))
}

private fun check(condition: Boolean, message: String) {
    if (!condition) {
        throw BootstrapAssertionError(message)
    }
}

internal fun registerRngTests(suite: Suite) {

    // =========================================================================
    // Known reference values (seed = 1, verified against Go implementation)
    // =========================================================================

    suite.add("rng/lcg_seed_1_first_three_values") {
        val g = Lcg(1L)
        expect(g.nextU32()).toBe(1817669548L)
        expect(g.nextU32()).toBe(2187888307L)
        expect(g.nextU32()).toBe(2784682393L)
        Verdict.PASS
    }

    suite.add("rng/xorshift64_seed_1_first_three_values") {
        val g = Xorshift64(1L)
        expect(g.nextU32()).toBe(1082269761L)
        expect(g.nextU32()).toBe(201397313L)
        expect(g.nextU32()).toBe(1854285353L)
        Verdict.PASS
    }

    suite.add("rng/pcg32_seed_1_first_three_values") {
        val g = Pcg32(1L)
        expect(g.nextU32()).toBe(1412771199L)
        expect(g.nextU32()).toBe(1791099446L)
        expect(g.nextU32()).toBe(124312908L)
        Verdict.PASS
    }

    // =========================================================================
    // Reproducibility — same seed -> same sequence
    // =========================================================================

    suite.add("rng/lcg_reproducible") {
        val a = Lcg(42L)
        val b = Lcg(42L)
        repeat(10) { i ->
            check(a.nextU32() == b.nextU32(), "LCG mismatch at step $i")
        }
        Verdict.PASS
    }

    suite.add("rng/xorshift64_reproducible") {
        val a = Xorshift64(42L)
        val b = Xorshift64(42L)
        repeat(10) { i ->
            check(a.nextU32() == b.nextU32(), "Xorshift64 mismatch at step $i")
        }
        Verdict.PASS
    }

    suite.add("rng/pcg32_reproducible") {
        val a = Pcg32(42L)
        val b = Pcg32(42L)
        repeat(10) { i ->
            check(a.nextU32() == b.nextU32(), "PCG32 mismatch at step $i")
        }
        Verdict.PASS
    }

    // =========================================================================
    // Different seeds -> different sequences
    // =========================================================================

    suite.add("rng/lcg_different_seeds_different_output") {
        val a = Lcg(1L)
        val b = Lcg(2L)
        expect(a.nextU32()).not().toBe(b.nextU32())
        Verdict.PASS
    }

    suite.add("rng/xorshift64_different_seeds_different_output") {
        val a = Xorshift64(1L)
        val b = Xorshift64(2L)
        expect(a.nextU32()).not().toBe(b.nextU32())
        Verdict.PASS
    }

    suite.add("rng/pcg32_different_seeds_different_output") {
        val a = Pcg32(1L)
        val b = Pcg32(2L)
        expect(a.nextU32()).not().toBe(b.nextU32())
        Verdict.PASS
    }

    // =========================================================================
    // nextU32 range — all values must be in [0, 2^32)
    // =========================================================================

    suite.add("rng/lcg_next_u32_in_range") {
        val g = Lcg(999L)
        repeat(1000) {
            val v = g.nextU32()
            check(v in 0L..4294967295L, "LCG nextU32 out of range: $v")
        }
        Verdict.PASS
    }

    suite.add("rng/xorshift64_next_u32_in_range") {
        val g = Xorshift64(999L)
        repeat(1000) {
            val v = g.nextU32()
            check(v in 0L..4294967295L, "Xorshift64 nextU32 out of range: $v")
        }
        Verdict.PASS
    }

    suite.add("rng/pcg32_next_u32_in_range") {
        val g = Pcg32(999L)
        repeat(1000) {
            val v = g.nextU32()
            check(v in 0L..4294967295L, "PCG32 nextU32 out of range: $v")
        }
        Verdict.PASS
    }

    // =========================================================================
    // nextU64 consistency — must equal (hi shl 32) or lo from nextU32 pairs
    // =========================================================================

    suite.add("rng/lcg_next_u64_consistent_with_next_u32_pairs") {
        val ref = Lcg(7L)
        val hi = ref.nextU32()
        val lo = ref.nextU32()
        val expected = (hi shl 32) or lo

        val g = Lcg(7L)
        expect(g.nextU64()).toBe(expected)
        Verdict.PASS
    }

    suite.add("rng/xorshift64_next_u64_consistent_with_next_u32_pairs") {
        val ref = Xorshift64(7L)
        val hi = ref.nextU32()
        val lo = ref.nextU32()
        val expected = (hi shl 32) or lo

        val g = Xorshift64(7L)
        expect(g.nextU64()).toBe(expected)
        Verdict.PASS
    }

    suite.add("rng/pcg32_next_u64_consistent_with_next_u32_pairs") {
        val ref = Pcg32(7L)
        val hi = ref.nextU32()
        val lo = ref.nextU32()
        val expected = (hi shl 32) or lo

        val g = Pcg32(7L)
        expect(g.nextU64()).toBe(expected)
        Verdict.PASS
    }

    // =========================================================================
    // nextFloat — must be in [0.0, 1.0)
    // =========================================================================

    suite.add("rng/lcg_next_float_in_range") {
        val g = Lcg(5L)
        repeat(1000) {
            val v = g.nextFloat()
            check(v >= 0.0 && v < 1.0, "LCG nextFloat out of range: $v")
        }
        Verdict.PASS
    }

    suite.add("rng/xorshift64_next_float_in_range") {
        val g = Xorshift64(5L)
        repeat(1000) {
            val v = g.nextFloat()
            check(v >= 0.0 && v < 1.0, "Xorshift64 nextFloat out of range: $v")
        }
        Verdict.PASS
    }

    suite.add("rng/pcg32_next_float_in_range") {
        val g = Pcg32(5L)
        repeat(1000) {
            val v = g.nextFloat()
            check(v >= 0.0 && v < 1.0, "PCG32 nextFloat out of range: $v")
        }
        Verdict.PASS
    }

    // =========================================================================
    // nextIntInRange — boundary and distribution checks
    // =========================================================================

    suite.add("rng/lcg_next_int_in_range_all_in_bounds") {
        val g = Lcg(3L)
        repeat(1000) {
            val v = g.nextIntInRange(1L, 6L)
            check(v in 1L..6L, "LCG die roll out of range: $v")
        }
        Verdict.PASS
    }

    suite.add("rng/xorshift64_next_int_in_range_all_in_bounds") {
        val g = Xorshift64(3L)
        repeat(1000) {
            val v = g.nextIntInRange(1L, 6L)
            check(v in 1L..6L, "Xorshift64 die roll out of range: $v")
        }
        Verdict.PASS
    }

    suite.add("rng/pcg32_next_int_in_range_all_in_bounds") {
        val g = Pcg32(3L)
        repeat(1000) {
            val v = g.nextIntInRange(1L, 6L)
            check(v in 1L..6L, "PCG32 die roll out of range: $v")
        }
        Verdict.PASS
    }

    suite.add("rng/next_int_in_range_size_one") {
        val lcg = Lcg(0L)
        val xs = Xorshift64(0L)
        val pcg = Pcg32(0L)
        repeat(20) {
            expect(lcg.nextIntInRange(7L, 7L)).toBe(7L)
            expect(xs.nextIntInRange(7L, 7L)).toBe(7L)
            expect(pcg.nextIntInRange(7L, 7L)).toBe(7L)
        }
        Verdict.PASS
    }

    // =========================================================================
    // Edge case: Xorshift64 seed 0 is replaced with 1
    // =========================================================================

    suite.add("rng/xorshift64_seed_0_equivalent_to_seed_1") {
        val fromZero = Xorshift64(0L)
        val fromOne = Xorshift64(1L)
        repeat(5) { i ->
            check(
                fromOne.nextU32() == fromZero.nextU32(),
                "Xorshift64 seed=0 should behave like seed=1 at step $i",
            )
        }
        Verdict.PASS
    }

    // =========================================================================
    // Large seeds — verify generators work with large / negative-looking longs
    // =========================================================================

    suite.add("rng/lcg_large_seed_does_not_throw") {
        val g = Lcg(Long.MAX_VALUE)
        repeat(100) { g.nextU32() }
        Verdict.PASS
    }

    suite.add("rng/xorshift64_large_seed_does_not_throw") {
        val g = Xorshift64(Long.MAX_VALUE)
        repeat(100) { g.nextU32() }
        Verdict.PASS
    }

    suite.add("rng/pcg32_large_seed_does_not_throw") {
        val g = Pcg32(Long.MAX_VALUE)
        repeat(100) { g.nextU32() }
        Verdict.PASS
    }

    // =========================================================================
    // PCG32 seed=0 produces non-zero output (initseq warms up state)
    // =========================================================================

    suite.add("rng/pcg32_seed_0_is_non_trivial") {
        val g = Pcg32(0L)
        val v = g.nextU32()
        expect(v).toBeGreaterThan(0L)
        Verdict.PASS
    }
}
