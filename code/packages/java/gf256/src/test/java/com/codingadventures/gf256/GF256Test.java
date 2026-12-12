package com.codingadventures.gf256;

import static com.codingadventures.testbootstrap.l0.Expect.expect;
import static com.codingadventures.testbootstrap.l0.Expect.expectThrown;

import com.codingadventures.testbootstrap.l0.BootstrapAssertionError;
import com.codingadventures.testbootstrap.l0.Expect;
import com.codingadventures.testbootstrap.l0.FailureIds;
import com.codingadventures.testbootstrap.l0.L0Runner;
import com.codingadventures.testbootstrap.l0.Suite;
import com.codingadventures.testbootstrap.l0.Verdict;

/**
 * Unit tests for GF(256) arithmetic.
 *
 * <p>These tests verify the fundamental properties of the Galois Field:
 * <ul>
 *   <li>Field axioms (commutativity, associativity, distributivity)</li>
 *   <li>Specific spot-check test vectors from the spec</li>
 *   <li>Edge cases (zero, one, overflow)</li>
 * </ul>
 *
 * <p>Cross-validated against the TypeScript, Python, Go, and Rust implementations.
 */
public final class GF256Test {

    private GF256Test() {}

    public static void main(String[] args) {
        Suite suite = new Suite();
        test(suite, "expTable_firstEntries", GF256Test::expTable_firstEntries);
        test(suite, "expTable_lastEntry", GF256Test::expTable_lastEntry);
        test(suite, "expTable_doubledRegion", GF256Test::expTable_doubledRegion);
        test(suite, "logTable_zeroSentinel", GF256Test::logTable_zeroSentinel);
        test(suite, "logAndExp_inverses", GF256Test::logAndExp_inverses);
        test(suite, "add_isXor", GF256Test::add_isXor);
        test(suite, "add_selfIsZero", GF256Test::add_selfIsZero);
        test(suite, "sub_equalsAdd", GF256Test::sub_equalsAdd);
        test(suite, "mul_zeroAbsorbing", GF256Test::mul_zeroAbsorbing);
        test(suite, "mul_identityOne", GF256Test::mul_identityOne);
        test(suite, "mul_commutative", GF256Test::mul_commutative);
        test(suite, "mul_inverseSpotCheck", GF256Test::mul_inverseSpotCheck);
        test(suite, "mul_generatorOrder255", GF256Test::mul_generatorOrder255);
        test(suite, "mul_associative", GF256Test::mul_associative);
        test(suite, "mul_distributive", GF256Test::mul_distributive);
        test(suite, "div_byZeroThrows", GF256Test::div_byZeroThrows);
        test(suite, "div_zeroNumerator", GF256Test::div_zeroNumerator);
        test(suite, "div_inverseMul", GF256Test::div_inverseMul);
        test(suite, "div_byOneIdentity", GF256Test::div_byOneIdentity);
        test(suite, "pow_zeroExponent", GF256Test::pow_zeroExponent);
        test(suite, "pow_zeroBase", GF256Test::pow_zeroBase);
        test(suite, "pow_matchesExpTable", GF256Test::pow_matchesExpTable);
        test(suite, "pow_negativeExponentThrows", GF256Test::pow_negativeExponentThrows);
        test(suite, "inv_zeroThrows", GF256Test::inv_zeroThrows);
        test(suite, "inv_timesOriginalIsOne", GF256Test::inv_timesOriginalIsOne);
        test(suite, "inv_oneIsOwnInverse", GF256Test::inv_oneIsOwnInverse);
        test(suite, "inv_spotCheck", GF256Test::inv_spotCheck);
        test(suite, "expTable_allNonZeroElementsPresent", GF256Test::expTable_allNonZeroElementsPresent);
        System.exit(L0Runner.runMain(suite, args));
    }

    private static void test(Suite suite, String id, Expect.ThrowingRunnable body) {
        suite.add(
                id,
                ctx -> {
                    try {
                        body.run();
                        return Verdict.PASS;
                    } catch (BootstrapAssertionError e) {
                        return Verdict.fail(FailureIds.NOT_DEEP_EQUAL, e.getMessage());
                    } catch (RuntimeException | Error e) {
                        throw e;
                    } catch (Throwable t) {
                        throw new AssertionError(t);
                    }
                });
    }

    // =========================================================================
    // Table construction
    // =========================================================================

    static void expTable_firstEntries() {
        expect(GF256.EXP_TABLE[0]).toBe(1);
        expect(GF256.EXP_TABLE[1]).toBe(2);
        expect(GF256.EXP_TABLE[2]).toBe(4);
        expect(GF256.EXP_TABLE[3]).toBe(8);
        expect(GF256.EXP_TABLE[4]).toBe(16);
        expect(GF256.EXP_TABLE[5]).toBe(32);
        expect(GF256.EXP_TABLE[6]).toBe(64);
        expect(GF256.EXP_TABLE[7]).toBe(128);
        expect(GF256.EXP_TABLE[8]).toBe(29);   // first reduction step
        expect(GF256.EXP_TABLE[9]).toBe(58);
    }

    static void expTable_lastEntry() {
        expect(GF256.EXP_TABLE[254]).toBe(142);
    }

    static void expTable_doubledRegion() {
        for (int i = 0; i < 255; i++) {
            expect(GF256.EXP_TABLE[i + 255]).toBe(GF256.EXP_TABLE[i]);
        }
    }

    static void logTable_zeroSentinel() {
        expect(GF256.LOG_TABLE[0]).toBe(-1);
    }

    static void logAndExp_inverses() {
        for (int x = 1; x <= 255; x++) {
            expect(GF256.EXP_TABLE[GF256.LOG_TABLE[x]]).toBe(x);
        }
    }

    // =========================================================================
    // add / sub
    // =========================================================================

    static void add_isXor() {
        expect(GF256.add(0x00, 0x00)).toBe(0x00);
        expect(GF256.add(0x53, 0xCA)).toBe(0x53 ^ 0xCA);
        expect(GF256.add(0xFF, 0xFF)).toBe(0xFF ^ 0xFF); // = 0
    }

    static void add_selfIsZero() {
        for (int x = 0; x <= 255; x++) {
            expect(GF256.add(x, x)).toBe(0);
        }
    }

    static void sub_equalsAdd() {
        for (int a = 0; a < 256; a += 17) {
            for (int b = 0; b < 256; b += 13) {
                expect(GF256.sub(a, b)).toBe(GF256.add(a, b));
            }
        }
    }

    // =========================================================================
    // mul
    // =========================================================================

    static void mul_zeroAbsorbing() {
        for (int x = 0; x <= 255; x++) {
            expect(GF256.mul(0, x)).toBe(0);
            expect(GF256.mul(x, 0)).toBe(0);
        }
    }

    static void mul_identityOne() {
        for (int x = 0; x <= 255; x++) {
            expect(GF256.mul(1, x)).toBe(x);
            expect(GF256.mul(x, 1)).toBe(x);
        }
    }

    static void mul_commutative() {
        int[] vals = {0, 1, 2, 3, 29, 57, 128, 200, 255};
        for (int a : vals) {
            for (int b : vals) {
                expect(GF256.mul(b, a)).toBe(GF256.mul(a, b));
            }
        }
    }

    static void mul_inverseSpotCheck() {
        expect(GF256.mul(0x53, 0x8C)).toBe(1);
    }

    static void mul_generatorOrder255() {
        int result = 1;
        for (int i = 0; i < 255; i++) {
            result = GF256.mul(result, 2);
        }
        expect(result).toBe(1);
    }

    static void mul_associative() {
        int[] vals = {1, 2, 3, 7, 29, 53, 100, 200};
        for (int a : vals) {
            for (int b : vals) {
                for (int c : vals) {
                    expect(GF256.mul(a, GF256.mul(b, c)))
                            .toBe(GF256.mul(GF256.mul(a, b), c));
                }
            }
        }
    }

    static void mul_distributive() {
        int[] vals = {1, 2, 3, 7, 29, 53, 100, 200};
        for (int a : vals) {
            for (int b : vals) {
                for (int c : vals) {
                    int lhs = GF256.mul(a, GF256.add(b, c));
                    int rhs = GF256.add(GF256.mul(a, b), GF256.mul(a, c));
                    expect(rhs).toBe(lhs);
                }
            }
        }
    }

    // =========================================================================
    // div
    // =========================================================================

    static void div_byZeroThrows() {
        expectThrown(() -> GF256.div(5, 0)).toThrow(ArithmeticException.class);
        expectThrown(() -> GF256.div(0, 0)).toThrow(ArithmeticException.class);
    }

    static void div_zeroNumerator() {
        for (int b = 1; b <= 255; b++) {
            expect(GF256.div(0, b)).toBe(0);
        }
    }

    static void div_inverseMul() {
        for (int a = 1; a <= 255; a += 7) {
            for (int b = 1; b <= 255; b += 11) {
                int product = GF256.mul(a, b);
                expect(GF256.div(product, b)).toBe(a);
            }
        }
    }

    static void div_byOneIdentity() {
        for (int x = 1; x <= 255; x++) {
            expect(GF256.div(x, 1)).toBe(x);
        }
    }

    // =========================================================================
    // pow
    // =========================================================================

    static void pow_zeroExponent() {
        for (int a = 0; a <= 255; a++) {
            expect(GF256.pow(a, 0)).toBe(1);
        }
    }

    static void pow_zeroBase() {
        for (int n = 1; n <= 10; n++) {
            expect(GF256.pow(0, n)).toBe(0);
        }
    }

    static void pow_matchesExpTable() {
        for (int i = 0; i < 255; i++) {
            expect(GF256.pow(2, i)).toBe(GF256.EXP_TABLE[i]);
        }
    }

    static void pow_negativeExponentThrows() {
        expectThrown(() -> GF256.pow(2, -1)).toThrow(ArithmeticException.class);
    }

    // =========================================================================
    // inv
    // =========================================================================

    static void inv_zeroThrows() {
        expectThrown(() -> GF256.inv(0)).toThrow(ArithmeticException.class);
    }

    static void inv_timesOriginalIsOne() {
        for (int a = 1; a <= 255; a++) {
            expect(GF256.mul(a, GF256.inv(a))).toBe(1);
        }
    }

    static void inv_oneIsOwnInverse() {
        expect(GF256.inv(1)).toBe(1);
    }

    static void inv_spotCheck() {
        expect(GF256.inv(0x53)).toBe(0x8C);
        expect(GF256.inv(0x8C)).toBe(0x53);
    }

    // =========================================================================
    // Comprehensive field property verification
    // =========================================================================

    static void expTable_allNonZeroElementsPresent() {
        boolean[] seen = new boolean[256];
        for (int i = 0; i < 255; i++) {
            int v = GF256.EXP_TABLE[i];
            expect(seen[v]).toBeFalse();
            expect(v >= 1 && v <= 255).toBeTrue();
            seen[v] = true;
        }
        for (int v = 1; v <= 255; v++) {
            expect(seen[v]).toBeTrue();
        }
    }
}
