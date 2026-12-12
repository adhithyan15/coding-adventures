// ============================================================================
// TrigTest.java — Unit Tests for Trig
// ============================================================================
//
// Tests are organized into 12 sections:
//   1. sin — special values, symmetry (odd function)
//   2. cos — special values, symmetry (even function)
//   3. Pythagorean identity
//   4. tan — special values, near-pole guard
//   5. sqrt — exact squares, Newton convergence, negative domain error
//   6. radians — degree → radian conversions
//   7. degrees — radian → degree conversions
//   8. roundtrip — degrees ↔ radians inverse
//   9. large inputs — stress range reduction
//  10. integration — sin/cos with degree input
//  11. atan — special values, range reduction, round-trip
//  12. atan2 — quadrant correctness, axes, origin
// ============================================================================

package com.codingadventures.trig;

import static com.codingadventures.testbootstrap.l0.Expect.expect;
import static com.codingadventures.testbootstrap.l0.Expect.expectThrown;

import com.codingadventures.testbootstrap.l0.BootstrapAssertionError;
import com.codingadventures.testbootstrap.l0.L0Runner;
import com.codingadventures.testbootstrap.l0.Suite;
import com.codingadventures.testbootstrap.l0.Verdict;

class TrigTest {

    /** Absolute tolerance used for all approximate equality checks. */
    private static final double TOL = 1e-10;

    private static void assertClose(double expected, double actual, double delta) {
        if (Double.compare(expected, actual) != 0 && !(Math.abs(expected - actual) <= delta)) {
            throw new BootstrapAssertionError(
                "expected " + actual + " to be within " + delta + " of " + expected);
        }
    }

    private static void assertClose(double expected, double actual, double delta, String message) {
        if (Double.compare(expected, actual) != 0 && !(Math.abs(expected - actual) <= delta)) {
            throw new BootstrapAssertionError(
                message + ": expected " + actual + " to be within " + delta + " of " + expected);
        }
    }

    private static void assertTrue(boolean condition, String message) {
        if (!condition) {
            throw new BootstrapAssertionError(message);
        }
    }

    static void register(Suite suite) {
        // =====================================================================
        // 1. sin — special values
        // =====================================================================

        suite.add("sinZero", ctx -> {
            assertClose(0.0, Trig.sin(0.0), TOL);
            return Verdict.PASS;
        });

        suite.add("sinPiOver2", ctx -> {
            assertClose(1.0, Trig.sin(Trig.PI / 2), TOL);
            return Verdict.PASS;
        });

        suite.add("sinPi", ctx -> {
            assertClose(0.0, Trig.sin(Trig.PI), TOL);
            return Verdict.PASS;
        });

        suite.add("sin3PiOver2", ctx -> {
            assertClose(-1.0, Trig.sin(3 * Trig.PI / 2), TOL);
            return Verdict.PASS;
        });

        suite.add("sin2Pi", ctx -> {
            assertClose(0.0, Trig.sin(2 * Trig.PI), TOL);
            return Verdict.PASS;
        });

        suite.add("sinPiOver6", ctx -> {
            assertClose(0.5, Trig.sin(Trig.PI / 6), TOL);
            return Verdict.PASS;
        });

        suite.add("sinPiOver4", ctx -> {
            assertClose(0.7071067811865476, Trig.sin(Trig.PI / 4), TOL);
            return Verdict.PASS;
        });

        suite.add("sinPiOver3", ctx -> {
            assertClose(0.8660254037844386, Trig.sin(Trig.PI / 3), TOL);
            return Verdict.PASS;
        });

        suite.add("sinIsOdd", ctx -> {
            double[] angles = {0.5, 1.0, 1.5, 2.0, 2.7, Trig.PI / 4, Trig.PI / 3};
            for (double a : angles) {
                assertClose(-Trig.sin(a), Trig.sin(-a), TOL,
                    "sin(-" + a + ") should equal -sin(" + a + ")");
            }
            return Verdict.PASS;
        });

        // =====================================================================
        // 2. cos — special values
        // =====================================================================

        suite.add("cosZero", ctx -> {
            assertClose(1.0, Trig.cos(0.0), TOL);
            return Verdict.PASS;
        });

        suite.add("cosPiOver2", ctx -> {
            assertClose(0.0, Trig.cos(Trig.PI / 2), TOL);
            return Verdict.PASS;
        });

        suite.add("cosPi", ctx -> {
            assertClose(-1.0, Trig.cos(Trig.PI), TOL);
            return Verdict.PASS;
        });

        suite.add("cos3PiOver2", ctx -> {
            assertClose(0.0, Trig.cos(3 * Trig.PI / 2), TOL);
            return Verdict.PASS;
        });

        suite.add("cos2Pi", ctx -> {
            assertClose(1.0, Trig.cos(2 * Trig.PI), TOL);
            return Verdict.PASS;
        });

        suite.add("cosPiOver6", ctx -> {
            assertClose(0.8660254037844386, Trig.cos(Trig.PI / 6), TOL);
            return Verdict.PASS;
        });

        suite.add("cosPiOver4", ctx -> {
            assertClose(0.7071067811865476, Trig.cos(Trig.PI / 4), TOL);
            return Verdict.PASS;
        });

        suite.add("cosPiOver3", ctx -> {
            assertClose(0.5, Trig.cos(Trig.PI / 3), TOL);
            return Verdict.PASS;
        });

        suite.add("cosIsEven", ctx -> {
            double[] angles = {0.5, 1.0, 1.5, 2.0, 2.7, Trig.PI / 4, Trig.PI / 3};
            for (double a : angles) {
                assertClose(Trig.cos(a), Trig.cos(-a), TOL,
                    "cos(-" + a + ") should equal cos(" + a + ")");
            }
            return Verdict.PASS;
        });

        // =====================================================================
        // 3. Pythagorean identity: sin²(x) + cos²(x) = 1
        // =====================================================================

        suite.add("pythagoreanIdentity", ctx -> {
            double[] angles = {
                0, Trig.PI / 6, Trig.PI / 4, Trig.PI / 3, Trig.PI / 2,
                Trig.PI, 3 * Trig.PI / 2, 2 * Trig.PI,
                -1.0, -2.5, 0.1, 3.0, 5.5
            };
            for (double x : angles) {
                double s = Trig.sin(x);
                double c = Trig.cos(x);
                assertClose(1.0, s * s + c * c, TOL,
                    "sin²(" + x + ") + cos²(" + x + ") should equal 1");
            }
            return Verdict.PASS;
        });

        // =====================================================================
        // 4. tan — special values and pole guard
        // =====================================================================

        suite.add("tanZero", ctx -> {
            assertClose(0.0, Trig.tan(0.0), TOL);
            return Verdict.PASS;
        });

        suite.add("tanPiOver4", ctx -> {
            assertClose(1.0, Trig.tan(Trig.PI / 4), TOL);
            return Verdict.PASS;
        });

        suite.add("tanPiOver6", ctx -> {
            assertClose(1.0 / Trig.sqrt(3.0), Trig.tan(Trig.PI / 6), TOL);
            return Verdict.PASS;
        });

        suite.add("tanNegativePiOver4", ctx -> {
            assertClose(-1.0, Trig.tan(-Trig.PI / 4), TOL);
            return Verdict.PASS;
        });

        suite.add("tanNearPoleIsLargeFinite", ctx -> {
            double t = Trig.tan(Trig.PI / 2);
            assertTrue(Double.isFinite(t), "tan(π/2) should be finite (not NaN/Inf)");
            assertTrue(Math.abs(t) > 1e100, "tan(π/2) should have very large magnitude");
            return Verdict.PASS;
        });

        // =====================================================================
        // 5. sqrt
        // =====================================================================

        suite.add("sqrtZero", ctx -> {
            assertClose(0.0, Trig.sqrt(0.0), TOL);
            return Verdict.PASS;
        });

        suite.add("sqrtOne", ctx -> {
            assertClose(1.0, Trig.sqrt(1.0), TOL);
            return Verdict.PASS;
        });

        suite.add("sqrtFour", ctx -> {
            assertClose(2.0, Trig.sqrt(4.0), TOL);
            return Verdict.PASS;
        });

        suite.add("sqrtNine", ctx -> {
            assertClose(3.0, Trig.sqrt(9.0), TOL);
            return Verdict.PASS;
        });

        suite.add("sqrtTwo", ctx -> {
            assertClose(1.41421356237, Trig.sqrt(2.0), TOL);
            return Verdict.PASS;
        });

        suite.add("sqrtQuarter", ctx -> {
            assertClose(0.5, Trig.sqrt(0.25), TOL);
            return Verdict.PASS;
        });

        suite.add("sqrtLarge", ctx -> {
            assertClose(1e5, Trig.sqrt(1e10), 1e5 * 1e-9);
            return Verdict.PASS;
        });

        suite.add("sqrtCoversFullBinary64Range", ctx -> {
            assertClose(1e-50, Trig.sqrt(1e-100), 1e-62);
            assertClose(2.2227587494850775e-162, Trig.sqrt(Double.MIN_VALUE), 2.3e-174);
            assertClose(1.3407807929942596e154, Trig.sqrt(Double.MAX_VALUE), 1.4e142);
            expect(Double.doubleToRawLongBits(Trig.sqrt(-0.0))).toBe(Long.MIN_VALUE);
            expect(Trig.sqrt(Double.POSITIVE_INFINITY)).toBe(Double.POSITIVE_INFINITY);
            expect(Trig.sqrt(Double.NaN)).toBeNaN();
            return Verdict.PASS;
        });

        suite.add("sqrtRoundtrip", ctx -> {
            double s = Trig.sqrt(2.0);
            assertClose(2.0, s * s, TOL);
            return Verdict.PASS;
        });

        suite.add("sqrtNegativeThrows", ctx -> {
            expectThrown(() -> Trig.sqrt(-1.0)).toThrow(ArithmeticException.class);
            return Verdict.PASS;
        });

        // =====================================================================
        // 6. radians — degree → radian conversion
        // =====================================================================

        suite.add("radians0", ctx -> {
            assertClose(0.0, Trig.radians(0.0), TOL);
            return Verdict.PASS;
        });

        suite.add("radians90", ctx -> {
            assertClose(Trig.PI / 2, Trig.radians(90.0), TOL);
            return Verdict.PASS;
        });

        suite.add("radians180", ctx -> {
            assertClose(Trig.PI, Trig.radians(180.0), TOL);
            return Verdict.PASS;
        });

        suite.add("radians360", ctx -> {
            assertClose(2 * Trig.PI, Trig.radians(360.0), TOL);
            return Verdict.PASS;
        });

        // =====================================================================
        // 7. degrees — radian → degree conversion
        // =====================================================================

        suite.add("degrees0", ctx -> {
            assertClose(0.0, Trig.degrees(0.0), TOL);
            return Verdict.PASS;
        });

        suite.add("degreesPiOver2", ctx -> {
            assertClose(90.0, Trig.degrees(Trig.PI / 2), TOL);
            return Verdict.PASS;
        });

        suite.add("degreesPi", ctx -> {
            assertClose(180.0, Trig.degrees(Trig.PI), TOL);
            return Verdict.PASS;
        });

        // =====================================================================
        // 8. Roundtrip — degrees ↔ radians
        // =====================================================================

        suite.add("roundtripDegreesToRadians", ctx -> {
            int[] degs = {0, 30, 45, 60, 90, 120, 180, 270, 360};
            for (int d : degs) {
                assertClose((double) d, Trig.degrees(Trig.radians(d)), TOL,
                    "degrees(radians(" + d + ")) should be " + d);
            }
            return Verdict.PASS;
        });

        suite.add("roundtripRadiansToDegrees", ctx -> {
            double[] rads = {0, Trig.PI / 6, Trig.PI / 4, Trig.PI / 3,
                             Trig.PI / 2, Trig.PI, 2 * Trig.PI};
            for (double r : rads) {
                assertClose(r, Trig.radians(Trig.degrees(r)), TOL,
                    "radians(degrees(" + r + ")) should be " + r);
            }
            return Verdict.PASS;
        });

        // =====================================================================
        // 9. Large inputs — stress range reduction
        // =====================================================================

        suite.add("sin1000Pi", ctx -> {
            assertClose(0.0, Trig.sin(1000 * Trig.PI), TOL);
            return Verdict.PASS;
        });

        suite.add("cos1000Pi", ctx -> {
            assertClose(1.0, Trig.cos(1000 * Trig.PI), TOL);
            return Verdict.PASS;
        });

        suite.add("pythagoreanIdentityLargeInput", ctx -> {
            double s = Trig.sin(100.0);
            double c = Trig.cos(100.0);
            assertClose(1.0, s * s + c * c, TOL);
            return Verdict.PASS;
        });

        suite.add("sinLargeNegativeIsOdd", ctx -> {
            assertClose(-Trig.sin(100.0), Trig.sin(-100.0), TOL);
            return Verdict.PASS;
        });

        // =====================================================================
        // 10. Integration — sin/cos with degree input
        // =====================================================================

        suite.add("sin30Degrees", ctx -> {
            assertClose(0.5, Trig.sin(Trig.radians(30)), TOL);
            return Verdict.PASS;
        });

        suite.add("cos60Degrees", ctx -> {
            assertClose(0.5, Trig.cos(Trig.radians(60)), TOL);
            return Verdict.PASS;
        });

        suite.add("sin45Degrees", ctx -> {
            assertClose(0.7071067811865476, Trig.sin(Trig.radians(45)), TOL);
            return Verdict.PASS;
        });

        // =====================================================================
        // 11. atan
        // =====================================================================

        suite.add("atanZero", ctx -> {
            assertClose(0.0, Trig.atan(0.0), TOL);
            return Verdict.PASS;
        });

        suite.add("atanPreservesTinyInputsAndNegativeZero", ctx -> {
            expect(Double.doubleToRawLongBits(Trig.atan(-0.0))).toBe(Long.MIN_VALUE);
            expect(Trig.atan(Math.scalb(1.0, -30))).toBe(Math.scalb(1.0, -30));
            expect(Trig.atan(Double.MIN_VALUE)).toBe(Double.MIN_VALUE);
            expect(Trig.atan(-Double.MIN_VALUE)).toBe(-Double.MIN_VALUE);
            return Verdict.PASS;
        });

        suite.add("atanOne", ctx -> {
            assertClose(Trig.PI / 4, Trig.atan(1.0), TOL);
            return Verdict.PASS;
        });

        suite.add("atanMinusOne", ctx -> {
            assertClose(-Trig.PI / 4, Trig.atan(-1.0), TOL);
            return Verdict.PASS;
        });

        suite.add("atanSqrt3", ctx -> {
            assertClose(Trig.PI / 3, Trig.atan(Trig.sqrt(3.0)), TOL);
            return Verdict.PASS;
        });

        suite.add("atanInvSqrt3", ctx -> {
            assertClose(Trig.PI / 6, Trig.atan(1.0 / Trig.sqrt(3.0)), TOL);
            return Verdict.PASS;
        });

        suite.add("atanLargeApproachesPiOver2", ctx -> {
            assertClose(Trig.PI / 2, Trig.atan(1e10), 1e-5);
            return Verdict.PASS;
        });

        suite.add("atanLargeNegativeApproachesMinusPiOver2", ctx -> {
            assertClose(-Trig.PI / 2, Trig.atan(-1e10), 1e-5);
            return Verdict.PASS;
        });

        suite.add("atanTanRoundtrip", ctx -> {
            assertClose(Trig.PI / 4, Trig.atan(Trig.tan(Trig.PI / 4)), TOL);
            return Verdict.PASS;
        });

        // =====================================================================
        // 12. atan2 — quadrant correctness
        // =====================================================================

        suite.add("atan2PositiveXAxis", ctx -> {
            assertClose(0.0, Trig.atan2(0, 1), TOL);
            return Verdict.PASS;
        });

        suite.add("atan2PositiveYAxis", ctx -> {
            assertClose(Trig.PI / 2, Trig.atan2(1, 0), TOL);
            return Verdict.PASS;
        });

        suite.add("atan2NegativeXAxis", ctx -> {
            assertClose(Trig.PI, Trig.atan2(0, -1), TOL);
            return Verdict.PASS;
        });

        suite.add("atan2NegativeYAxis", ctx -> {
            assertClose(-Trig.PI / 2, Trig.atan2(-1, 0), TOL);
            return Verdict.PASS;
        });

        suite.add("atan2Q1", ctx -> {
            assertClose(Trig.PI / 4, Trig.atan2(1, 1), TOL);
            return Verdict.PASS;
        });

        suite.add("atan2Q2", ctx -> {
            assertClose(3 * Trig.PI / 4, Trig.atan2(1, -1), TOL);
            return Verdict.PASS;
        });

        suite.add("atan2Q3", ctx -> {
            assertClose(-3 * Trig.PI / 4, Trig.atan2(-1, -1), TOL);
            return Verdict.PASS;
        });

        suite.add("atan2Q4", ctx -> {
            assertClose(-Trig.PI / 4, Trig.atan2(-1, 1), TOL);
            return Verdict.PASS;
        });

        suite.add("atan2Origin", ctx -> {
            assertClose(0.0, Trig.atan2(0, 0), TOL);
            return Verdict.PASS;
        });
    }

    public static void main(String[] args) {
        Suite suite = new Suite();
        register(suite);
        ConformanceTest.register(suite);
        System.exit(L0Runner.runMain(suite, args));
    }
}
