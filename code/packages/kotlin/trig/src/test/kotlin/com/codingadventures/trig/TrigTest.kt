// ============================================================================
// TrigTest.kt — Unit Tests for Trig (Kotlin)
// ============================================================================
//
// Tests mirror the Java implementation with idiomatic Kotlin style.
// Sections:
//   1. sin — special values, odd-function symmetry
//   2. cos — special values, even-function symmetry
//   3. Pythagorean identity
//   4. tan — special values, pole guard
//   5. sqrt — Newton's method, domain error
//   6. radians / degrees conversions
//   7. Roundtrip conversions
//   8. Large inputs (stress range reduction)
//   9. atan — special values, round-trip
//  10. atan2 — all four quadrants and axes
// ============================================================================

package com.codingadventures.trig

import com.codingadventures.testbootstrapkt.l0.BootstrapAssertionError
import com.codingadventures.testbootstrapkt.l0.L0Runner
import com.codingadventures.testbootstrapkt.l0.Suite
import com.codingadventures.testbootstrapkt.l0.Verdict
import com.codingadventures.testbootstrapkt.l0.expect
import com.codingadventures.testbootstrapkt.l0.expectThrown
import kotlin.math.abs
import kotlin.system.exitProcess

private const val TOL = 1e-10

fun main(args: Array<String>) {
    val suite = Suite()
    registerTrigTests(suite)
    registerConstantsTests(suite)
    registerConformanceTests(suite)
    exitProcess(L0Runner.runMain(suite, args))
}

private fun assertClose(expected: Double, actual: Double, tol: Double = TOL, message: String = "") {
    if (expected.isNaN() || actual.isNaN() || abs(expected - actual) > tol) {
        val prefix = if (message.isNotEmpty()) "$message: " else ""
        throw BootstrapAssertionError("${prefix}expected $actual to be within $tol of $expected")
    }
}

private fun check(condition: Boolean, message: String) {
    if (!condition) throw BootstrapAssertionError(message)
}

internal fun registerTrigTests(suite: Suite) {
    // =========================================================================
    // 1. sin — special values
    // =========================================================================

    suite.add("trig/sin_zero") {
        assertClose(0.0, Trig.sin(0.0))
        Verdict.PASS
    }

    suite.add("trig/sin_pi_over_2") {
        assertClose(1.0, Trig.sin(Trig.PI / 2))
        Verdict.PASS
    }

    suite.add("trig/sin_pi") {
        assertClose(0.0, Trig.sin(Trig.PI))
        Verdict.PASS
    }

    suite.add("trig/sin_3pi_over_2") {
        assertClose(-1.0, Trig.sin(3 * Trig.PI / 2))
        Verdict.PASS
    }

    suite.add("trig/sin_2pi") {
        assertClose(0.0, Trig.sin(2 * Trig.PI))
        Verdict.PASS
    }

    suite.add("trig/sin_pi_over_6") {
        assertClose(0.5, Trig.sin(Trig.PI / 6))
        Verdict.PASS
    }

    suite.add("trig/sin_pi_over_4") {
        // sin(π/4) = √2/2 ≈ 0.7071067811865476
        assertClose(0.7071067811865476, Trig.sin(Trig.PI / 4))
        Verdict.PASS
    }

    suite.add("trig/sin_pi_over_3") {
        // sin(π/3) = √3/2 ≈ 0.8660254037844386
        assertClose(0.8660254037844386, Trig.sin(Trig.PI / 3))
        Verdict.PASS
    }

    // sin is an ODD function: sin(-x) = -sin(x)
    suite.add("trig/sin_is_odd") {
        listOf(0.5, 1.0, 1.5, 2.0, 2.7, Trig.PI / 4, Trig.PI / 3).forEach { a ->
            assertClose(-Trig.sin(a), Trig.sin(-a), TOL, "sin(-$a) should equal -sin($a)")
        }
        Verdict.PASS
    }

    // =========================================================================
    // 2. cos — special values
    // =========================================================================

    suite.add("trig/cos_zero") {
        assertClose(1.0, Trig.cos(0.0))
        Verdict.PASS
    }

    suite.add("trig/cos_pi_over_2") {
        assertClose(0.0, Trig.cos(Trig.PI / 2))
        Verdict.PASS
    }

    suite.add("trig/cos_pi") {
        assertClose(-1.0, Trig.cos(Trig.PI))
        Verdict.PASS
    }

    suite.add("trig/cos_3pi_over_2") {
        assertClose(0.0, Trig.cos(3 * Trig.PI / 2))
        Verdict.PASS
    }

    suite.add("trig/cos_2pi") {
        assertClose(1.0, Trig.cos(2 * Trig.PI))
        Verdict.PASS
    }

    suite.add("trig/cos_pi_over_6") {
        // cos(π/6) = √3/2 ≈ 0.8660254037844386
        assertClose(0.8660254037844386, Trig.cos(Trig.PI / 6))
        Verdict.PASS
    }

    suite.add("trig/cos_pi_over_4") {
        // cos(π/4) = √2/2 ≈ 0.7071067811865476
        assertClose(0.7071067811865476, Trig.cos(Trig.PI / 4))
        Verdict.PASS
    }

    suite.add("trig/cos_pi_over_3") {
        assertClose(0.5, Trig.cos(Trig.PI / 3))
        Verdict.PASS
    }

    // cos is an EVEN function: cos(-x) = cos(x)
    suite.add("trig/cos_is_even") {
        listOf(0.5, 1.0, 1.5, 2.0, 2.7, Trig.PI / 4, Trig.PI / 3).forEach { a ->
            assertClose(Trig.cos(a), Trig.cos(-a), TOL, "cos(-$a) should equal cos($a)")
        }
        Verdict.PASS
    }

    // =========================================================================
    // 3. Pythagorean identity: sin²(x) + cos²(x) = 1
    // =========================================================================

    suite.add("trig/pythagorean_identity") {
        listOf(
            0.0,
            Trig.PI / 6,
            Trig.PI / 4,
            Trig.PI / 3,
            Trig.PI / 2,
            Trig.PI,
            3 * Trig.PI / 2,
            2 * Trig.PI,
            -1.0,
            -2.5,
            0.1,
            3.0,
            5.5,
        ).forEach { x ->
            val s = Trig.sin(x)
            val c = Trig.cos(x)
            assertClose(1.0, s * s + c * c, TOL, "sin²($x) + cos²($x) should equal 1")
        }
        Verdict.PASS
    }

    // =========================================================================
    // 4. tan — special values and pole guard
    // =========================================================================

    suite.add("trig/tan_zero") {
        assertClose(0.0, Trig.tan(0.0))
        Verdict.PASS
    }

    suite.add("trig/tan_pi_over_4") {
        assertClose(1.0, Trig.tan(Trig.PI / 4))
        Verdict.PASS
    }

    suite.add("trig/tan_pi_over_6") {
        // tan(π/6) = 1/√3
        assertClose(1.0 / Trig.sqrt(3.0), Trig.tan(Trig.PI / 6))
        Verdict.PASS
    }

    suite.add("trig/tan_negative_pi_over_4") {
        assertClose(-1.0, Trig.tan(-Trig.PI / 4))
        Verdict.PASS
    }

    suite.add("trig/tan_near_pole_is_large_finite") {
        val t = Trig.tan(Trig.PI / 2)
        check(t.isFinite(), "tan(π/2) should be finite")
        check(abs(t) > 1e100, "tan(π/2) should have very large magnitude")
        Verdict.PASS
    }

    // =========================================================================
    // 5. sqrt
    // =========================================================================

    suite.add("trig/sqrt_zero") {
        assertClose(0.0, Trig.sqrt(0.0))
        Verdict.PASS
    }

    suite.add("trig/sqrt_one") {
        assertClose(1.0, Trig.sqrt(1.0))
        Verdict.PASS
    }

    suite.add("trig/sqrt_four") {
        assertClose(2.0, Trig.sqrt(4.0))
        Verdict.PASS
    }

    suite.add("trig/sqrt_nine") {
        assertClose(3.0, Trig.sqrt(9.0))
        Verdict.PASS
    }

    suite.add("trig/sqrt_two") {
        assertClose(1.41421356237, Trig.sqrt(2.0))
        Verdict.PASS
    }

    suite.add("trig/sqrt_quarter") {
        assertClose(0.5, Trig.sqrt(0.25))
        Verdict.PASS
    }

    suite.add("trig/sqrt_large") {
        assertClose(1e5, Trig.sqrt(1e10), 1e5 * 1e-9)
        Verdict.PASS
    }

    suite.add("trig/sqrt_covers_full_binary64_range") {
        assertClose(1e-50, Trig.sqrt(1e-100), 1e-62)
        assertClose(2.2227587494850775e-162, Trig.sqrt(Double.MIN_VALUE), 2.3e-174)
        assertClose(1.3407807929942596e154, Trig.sqrt(Double.MAX_VALUE), 1.4e142)
        expect(Trig.sqrt(-0.0).toRawBits()).toBe(Long.MIN_VALUE)
        expect(Trig.sqrt(Double.POSITIVE_INFINITY)).toBe(Double.POSITIVE_INFINITY)
        expect(Trig.sqrt(Double.NaN).isNaN()).toBeTrue()
        Verdict.PASS
    }

    suite.add("trig/sqrt_roundtrip") {
        val s = Trig.sqrt(2.0)
        assertClose(2.0, s * s)
        Verdict.PASS
    }

    suite.add("trig/sqrt_negative_throws") {
        expectThrown { Trig.sqrt(-1.0) }.toThrow<ArithmeticException>()
        Verdict.PASS
    }

    // =========================================================================
    // 6. radians / degrees conversions
    // =========================================================================

    suite.add("trig/radians_0") {
        assertClose(0.0, Trig.radians(0.0))
        Verdict.PASS
    }

    suite.add("trig/radians_90") {
        assertClose(Trig.PI / 2, Trig.radians(90.0))
        Verdict.PASS
    }

    suite.add("trig/radians_180") {
        assertClose(Trig.PI, Trig.radians(180.0))
        Verdict.PASS
    }

    suite.add("trig/radians_360") {
        assertClose(2 * Trig.PI, Trig.radians(360.0))
        Verdict.PASS
    }

    suite.add("trig/degrees_0") {
        assertClose(0.0, Trig.degrees(0.0))
        Verdict.PASS
    }

    suite.add("trig/degrees_pi_over_2") {
        assertClose(90.0, Trig.degrees(Trig.PI / 2))
        Verdict.PASS
    }

    suite.add("trig/degrees_pi") {
        assertClose(180.0, Trig.degrees(Trig.PI))
        Verdict.PASS
    }

    // =========================================================================
    // 7. Roundtrip conversions
    // =========================================================================

    suite.add("trig/roundtrip_degrees_to_radians") {
        listOf(0, 30, 45, 60, 90, 120, 180, 270, 360).forEach { d ->
            assertClose(
                d.toDouble(),
                Trig.degrees(Trig.radians(d.toDouble())),
                TOL,
                "degrees(radians($d)) should be $d",
            )
        }
        Verdict.PASS
    }

    suite.add("trig/roundtrip_radians_to_degrees") {
        listOf(
            0.0,
            Trig.PI / 6,
            Trig.PI / 4,
            Trig.PI / 3,
            Trig.PI / 2,
            Trig.PI,
            2 * Trig.PI,
        ).forEach { r ->
            assertClose(r, Trig.radians(Trig.degrees(r)), TOL, "radians(degrees($r)) should be $r")
        }
        Verdict.PASS
    }

    // =========================================================================
    // 8. Large inputs — stress range reduction
    // =========================================================================

    suite.add("trig/sin_1000_pi") {
        assertClose(0.0, Trig.sin(1000 * Trig.PI))
        Verdict.PASS
    }

    suite.add("trig/cos_1000_pi") {
        // 1000 is even → cos(1000π) = cos(0) = 1
        assertClose(1.0, Trig.cos(1000 * Trig.PI))
        Verdict.PASS
    }

    suite.add("trig/pythagorean_large_input") {
        val s = Trig.sin(100.0)
        val c = Trig.cos(100.0)
        assertClose(1.0, s * s + c * c)
        Verdict.PASS
    }

    suite.add("trig/sin_large_negative_is_odd") {
        assertClose(-Trig.sin(100.0), Trig.sin(-100.0))
        Verdict.PASS
    }

    // =========================================================================
    // 9. Integration — sin/cos with degree input
    // =========================================================================

    suite.add("trig/sin_30_degrees") {
        assertClose(0.5, Trig.sin(Trig.radians(30.0)))
        Verdict.PASS
    }

    suite.add("trig/cos_60_degrees") {
        assertClose(0.5, Trig.cos(Trig.radians(60.0)))
        Verdict.PASS
    }

    suite.add("trig/sin_45_degrees") {
        assertClose(0.7071067811865476, Trig.sin(Trig.radians(45.0)))
        Verdict.PASS
    }

    // =========================================================================
    // 10. atan
    // =========================================================================

    suite.add("trig/atan_zero") {
        assertClose(0.0, Trig.atan(0.0))
        Verdict.PASS
    }

    suite.add("trig/atan_preserves_tiny_inputs_and_negative_zero") {
        expect(Trig.atan(-0.0).toRawBits()).toBe(Long.MIN_VALUE)
        expect(Trig.atan(Math.scalb(1.0, -30))).toBe(Math.scalb(1.0, -30))
        expect(Trig.atan(Double.MIN_VALUE)).toBe(Double.MIN_VALUE)
        expect(Trig.atan(-Double.MIN_VALUE)).toBe(-Double.MIN_VALUE)
        Verdict.PASS
    }

    suite.add("trig/atan_one") {
        assertClose(Trig.PI / 4, Trig.atan(1.0))
        Verdict.PASS
    }

    suite.add("trig/atan_minus_one") {
        assertClose(-Trig.PI / 4, Trig.atan(-1.0))
        Verdict.PASS
    }

    suite.add("trig/atan_sqrt3") {
        // atan(√3) = π/3
        assertClose(Trig.PI / 3, Trig.atan(Trig.sqrt(3.0)))
        Verdict.PASS
    }

    suite.add("trig/atan_inv_sqrt3") {
        // atan(1/√3) = π/6
        assertClose(Trig.PI / 6, Trig.atan(1.0 / Trig.sqrt(3.0)))
        Verdict.PASS
    }

    suite.add("trig/atan_large_approaches_pi_over_2") {
        assertClose(Trig.PI / 2, Trig.atan(1e10), 1e-5)
        Verdict.PASS
    }

    suite.add("trig/atan_large_negative_approaches_minus_pi_over_2") {
        assertClose(-Trig.PI / 2, Trig.atan(-1e10), 1e-5)
        Verdict.PASS
    }

    suite.add("trig/atan_tan_roundtrip") {
        assertClose(Trig.PI / 4, Trig.atan(Trig.tan(Trig.PI / 4)))
        Verdict.PASS
    }

    // =========================================================================
    // 11. atan2 — quadrant correctness
    // =========================================================================

    suite.add("trig/atan2_positive_x_axis") {
        assertClose(0.0, Trig.atan2(0.0, 1.0))
        Verdict.PASS
    }

    suite.add("trig/atan2_positive_y_axis") {
        assertClose(Trig.PI / 2, Trig.atan2(1.0, 0.0))
        Verdict.PASS
    }

    suite.add("trig/atan2_negative_x_axis") {
        assertClose(Trig.PI, Trig.atan2(0.0, -1.0))
        Verdict.PASS
    }

    suite.add("trig/atan2_negative_y_axis") {
        assertClose(-Trig.PI / 2, Trig.atan2(-1.0, 0.0))
        Verdict.PASS
    }

    suite.add("trig/atan2_q1") {
        assertClose(Trig.PI / 4, Trig.atan2(1.0, 1.0))
        Verdict.PASS
    }

    suite.add("trig/atan2_q2") {
        assertClose(3 * Trig.PI / 4, Trig.atan2(1.0, -1.0))
        Verdict.PASS
    }

    suite.add("trig/atan2_q3") {
        assertClose(-3 * Trig.PI / 4, Trig.atan2(-1.0, -1.0))
        Verdict.PASS
    }

    suite.add("trig/atan2_q4") {
        assertClose(-Trig.PI / 4, Trig.atan2(-1.0, 1.0))
        Verdict.PASS
    }

    suite.add("trig/atan2_origin") {
        assertClose(0.0, Trig.atan2(0.0, 0.0))
        Verdict.PASS
    }
}
