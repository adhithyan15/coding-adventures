package com.codingadventures.polynomial;

import static com.codingadventures.testbootstrap.l0.Expect.expect;

import com.codingadventures.testbootstrap.l0.BootstrapAssertionError;
import com.codingadventures.testbootstrap.l0.Expect;
import com.codingadventures.testbootstrap.l0.FailureIds;
import com.codingadventures.testbootstrap.l0.L0Runner;
import com.codingadventures.testbootstrap.l0.Suite;
import com.codingadventures.testbootstrap.l0.Verdict;

/**
 * Unit tests for polynomial arithmetic.
 *
 * <p>Tests are organized in three sections:
 * <ol>
 *   <li>Integer arithmetic — verifies the worked examples from spec MA00.</li>
 *   <li>GF(256) arithmetic — verifies field-specific behavior (XOR addition, etc.).</li>
 *   <li>Edge cases — zero polynomial, empty inputs, degree conventions.</li>
 * </ol>
 */
/**
 * Cases run on test-bootstrap's L0 runner (no JUnit).
 */
public final class PolynomialTest {

    public static void main(String[] args) {
        Suite suite = new Suite();
        register(suite);
        System.exit(L0Runner.runMain(suite, args));
    }

    static void register(Suite suite) {
        add(suite, "normalize_emptyIsZero", PolynomialTest::normalize_emptyIsZero);
        add(suite, "normalize_stripsTrailingZeros", PolynomialTest::normalize_stripsTrailingZeros);
        add(suite, "normalize_allZerosIsEmpty", PolynomialTest::normalize_allZerosIsEmpty);
        add(suite, "normalize_alreadyNormalized", PolynomialTest::normalize_alreadyNormalized);
        add(suite, "degree_zeroPolynomial", PolynomialTest::degree_zeroPolynomial);
        add(suite, "degree_constant", PolynomialTest::degree_constant);
        add(suite, "degree_linear", PolynomialTest::degree_linear);
        add(suite, "degree_quadratic", PolynomialTest::degree_quadratic);
        add(suite, "add_int_differentLengths", PolynomialTest::add_int_differentLengths);
        add(suite, "add_int_addsToZero", PolynomialTest::add_int_addsToZero);
        add(suite, "add_int_identityZero", PolynomialTest::add_int_identityZero);
        add(suite, "sub_int_cancelLeadingTerm", PolynomialTest::sub_int_cancelLeadingTerm);
        add(suite, "mul_int_example", PolynomialTest::mul_int_example);
        add(suite, "mul_int_byZero", PolynomialTest::mul_int_byZero);
        add(suite, "mul_int_byOne", PolynomialTest::mul_int_byOne);
        add(suite, "mul_int_degreeSumRule", PolynomialTest::mul_int_degreeSumRule);
        add(suite, "divmod_int_specExample", PolynomialTest::divmod_int_specExample);
        add(suite, "divmod_int_exactDivision", PolynomialTest::divmod_int_exactDivision);
        add(suite, "divmod_int_dividendLowerDegree", PolynomialTest::divmod_int_dividendLowerDegree);
        add(suite, "divmod_int_byZeroThrows", PolynomialTest::divmod_int_byZeroThrows);
        add(suite, "divmod_int_divisionTheorem", PolynomialTest::divmod_int_divisionTheorem);
        add(suite, "evaluate_int_specExample", PolynomialTest::evaluate_int_specExample);
        add(suite, "evaluate_int_zeroPolynomial", PolynomialTest::evaluate_int_zeroPolynomial);
        add(suite, "evaluate_int_constant", PolynomialTest::evaluate_int_constant);
        add(suite, "evaluate_int_atZero", PolynomialTest::evaluate_int_atZero);
        add(suite, "gcd_gf256_withZero", PolynomialTest::gcd_gf256_withZero);
        add(suite, "gcd_gf256_exactFactor", PolynomialTest::gcd_gf256_exactFactor);
        add(suite, "gcd_gf256_coprime", PolynomialTest::gcd_gf256_coprime);
        add(suite, "add_gf256_isXor", PolynomialTest::add_gf256_isXor);
        add(suite, "sub_gf256_equalsAdd", PolynomialTest::sub_gf256_equalsAdd);
        add(suite, "mul_gf256_generatorNCheck2", PolynomialTest::mul_gf256_generatorNCheck2);
        add(suite, "evaluate_gf256_generatorRoots", PolynomialTest::evaluate_gf256_generatorRoots);
        add(suite, "divmod_gf256_exactDivision", PolynomialTest::divmod_gf256_exactDivision);
        add(suite, "mul_int_commutativity", PolynomialTest::mul_int_commutativity);
        add(suite, "add_int_commutativity", PolynomialTest::add_int_commutativity);
        add(suite, "divmod_gf256_byZeroThrows", PolynomialTest::divmod_gf256_byZeroThrows);
        add(suite, "evaluate_gf256_zeroPolynomial", PolynomialTest::evaluate_gf256_zeroPolynomial);
    }

    private static void add(Suite suite, String id, Expect.ThrowingRunnable body) {
        suite.add(id, ctx -> {
            try {
                body.run();
                return Verdict.PASS;
            } catch (BootstrapAssertionError e) {
                return Verdict.fail(FailureIds.NOT_DEEP_EQUAL, e.getMessage());
            } catch (Throwable t) {
                return Verdict.fail(FailureIds.NOT_DEEP_EQUAL, "unexpected " + t);
            }
        });
    }

    /** Asserts the action throws {@code type} (or a subtype) and returns the exception. */
    private static <T extends Throwable> T thrown(Class<T> type, Expect.ThrowingRunnable action) {
        try {
            action.run();
        } catch (Throwable t) {
            expect(t).toBeInstanceOf(type);
            return type.cast(t);
        }
        throw new BootstrapAssertionError("expected " + type.getName() + " but nothing was thrown");
    }

    /**
     * Element-wise array comparison (any array type, nested arrays included).
     * The bootstrap's deep equality covers byte[] only, so the arrays are
     * compared through their exact textual form; Double.toString round-trips,
     * so distinct values (including -0.0 and +0.0) stay distinct.
     */
    private static void arrayEquals(Object expected, Object actual) {
        expect(java.util.Arrays.deepToString(new Object[] {actual}))
            .toBe(java.util.Arrays.deepToString(new Object[] {expected}));
    }

    private static final FieldOps INT = FieldOps.INTEGER_OPS;
    private static final FieldOps GF  = FieldOps.GF256_OPS;

    // =========================================================================
    // normalize
    // =========================================================================

    static void normalize_emptyIsZero() {
        arrayEquals(new int[0], Polynomial.normalize(new int[0]));
    }

    static void normalize_stripsTrailingZeros() {
        arrayEquals(new int[]{1}, Polynomial.normalize(new int[]{1, 0, 0}));
    }

    static void normalize_allZerosIsEmpty() {
        arrayEquals(new int[0], Polynomial.normalize(new int[]{0}));
        arrayEquals(new int[0], Polynomial.normalize(new int[]{0, 0, 0}));
    }

    static void normalize_alreadyNormalized() {
        int[] p = {1, 2, 3};
        // normalize should return the same array (no copy needed)
        arrayEquals(p, Polynomial.normalize(p));
    }

    // =========================================================================
    // degree
    // =========================================================================

    static void degree_zeroPolynomial() {
        expect(Polynomial.degree(new int[0])).toBe(-1);
        expect(Polynomial.degree(new int[]{0})).toBe(-1);
    }

    static void degree_constant() {
        expect(Polynomial.degree(new int[]{7})).toBe(0);
    }

    static void degree_linear() {
        expect(Polynomial.degree(new int[]{3, 2})).toBe(1);
    }

    static void degree_quadratic() {
        expect(Polynomial.degree(new int[]{3, 0, 2})).toBe(2);
    }

    // =========================================================================
    // add (integer)
    // =========================================================================

    /**
     * From spec MA00: [1,2,3] + [4,5] = [5,7,3].
     */
    static void add_int_differentLengths() {
        int[] a = {1, 2, 3};
        int[] b = {4, 5};
        arrayEquals(new int[]{5, 7, 3}, Polynomial.add(a, b, INT));
    }

    static void add_int_addsToZero() {
        int[] a = {1, 2, 3};
        int[] b = {-1, -2, -3};
        arrayEquals(new int[0], Polynomial.add(a, b, INT));
    }

    static void add_int_identityZero() {
        int[] a = {1, 2, 3};
        arrayEquals(a, Polynomial.add(a, new int[0], INT));
        arrayEquals(a, Polynomial.add(new int[0], a, INT));
    }

    // =========================================================================
    // sub (integer)
    // =========================================================================

    /**
     * From spec MA00: [5,7,3] - [1,2,3] = [4,5].
     * The x² term cancels and is stripped by normalize.
     */
    static void sub_int_cancelLeadingTerm() {
        int[] a = {5, 7, 3};
        int[] b = {1, 2, 3};
        arrayEquals(new int[]{4, 5}, Polynomial.sub(a, b, INT));
    }

    // =========================================================================
    // mul (integer)
    // =========================================================================

    /**
     * From spec MA00: [1,2] × [3,4] = [3,10,8].
     * Verify: (1+2x)(3+4x) = 3+4x+6x+8x² = 3+10x+8x²  ✓
     */
    static void mul_int_example() {
        int[] a = {1, 2};
        int[] b = {3, 4};
        arrayEquals(new int[]{3, 10, 8}, Polynomial.mul(a, b, INT));
    }

    static void mul_int_byZero() {
        int[] a = {1, 2, 3};
        arrayEquals(new int[0], Polynomial.mul(a, new int[0], INT));
        arrayEquals(new int[0], Polynomial.mul(new int[0], a, INT));
    }

    static void mul_int_byOne() {
        int[] a = {1, 2, 3};
        arrayEquals(a, Polynomial.mul(a, new int[]{1}, INT));
        arrayEquals(a, Polynomial.mul(new int[]{1}, a, INT));
    }

    /**
     * Verify degree: deg(a) + deg(b) = deg(a*b) for non-zero polynomials.
     */
    static void mul_int_degreeSumRule() {
        int[] a = {1, 2, 3};      // degree 2
        int[] b = {4, 5, 6, 7};   // degree 3
        int[] c = Polynomial.mul(a, b, INT);
        expect(Polynomial.degree(c)).toBe(Polynomial.degree(a) + Polynomial.degree(b));
    }

    // =========================================================================
    // divmod (integer)
    // =========================================================================

    /**
     * From spec MA00 detailed example:
     *   divide [5,1,3,2] (= 5 + x + 3x² + 2x³)  by  [2,1] (= 2 + x)
     *   → quotient [3,-1,2]  remainder [-1]
     *
     * Verify: (x+2)(3-x+2x²) + (-1) = 3x-x²+2x³+6-2x+4x² - 1 = 5+x+3x²+2x³  ✓
     */
    static void divmod_int_specExample() {
        int[] a = {5, 1, 3, 2};
        int[] b = {2, 1};
        int[][] result = Polynomial.divmod(a, b, INT);
        arrayEquals(new int[]{3, -1, 2}, result[0]);
        arrayEquals(new int[]{-1}, result[1]);
    }

    static void divmod_int_exactDivision() {
        // (x+2)(x+3) = 6 + 5x + x² → dividing by (x+2) = [2,1]
        int[] product = {6, 5, 1};  // x² + 5x + 6
        int[] b = {2, 1};           // x + 2
        int[][] result = Polynomial.divmod(product, b, INT);
        arrayEquals(new int[]{3, 1}, result[0]);
        arrayEquals(new int[0], result[1]);
    }

    static void divmod_int_dividendLowerDegree() {
        // [1,2] divided by [3,4,5]: quotient=0, remainder=[1,2]
        int[] a = {1, 2};
        int[] b = {3, 4, 5};
        int[][] result = Polynomial.divmod(a, b, INT);
        arrayEquals(new int[0], result[0]);
        arrayEquals(new int[]{1, 2}, result[1]);
    }

    static void divmod_int_byZeroThrows() {
        thrown(ArithmeticException.class, () -> Polynomial.divmod(new int[]{1, 2}, new int[0], INT));
    }

    /**
     * Division theorem: for all a, b (b non-zero): a = b*q + r.
     */
    static void divmod_int_divisionTheorem() {
        int[] a = {7, 3, 5, 2};
        int[] b = {3, 2, 1};
        int[][] qr = Polynomial.divmod(a, b, INT);
        int[] q = qr[0];
        int[] r = qr[1];
        // Reconstruct: b*q + r should equal a.
        int[] reconstructed = Polynomial.add(Polynomial.mul(b, q, INT), r, INT);
        arrayEquals(Polynomial.normalize(a), reconstructed);
    }

    // =========================================================================
    // evaluate (integer)
    // =========================================================================

    /**
     * From spec MA00: evaluate [3,1,2] (= 3 + x + 2x²) at x=4 → 39.
     * Horner: acc=0 → 2 → 9 → 39.  Verify: 3+4+32=39  ✓
     */
    static void evaluate_int_specExample() {
        int[] p = {3, 1, 2};
        expect(Polynomial.evaluate(p, 4, INT)).toBe(39);
    }

    static void evaluate_int_zeroPolynomial() {
        expect(Polynomial.evaluate(new int[0], 99, INT)).toBe(0);
    }

    static void evaluate_int_constant() {
        expect(Polynomial.evaluate(new int[]{7}, 42, INT)).toBe(7);
    }

    static void evaluate_int_atZero() {
        // p(0) = constant term
        int[] p = {5, 3, 2};
        expect(Polynomial.evaluate(p, 0, INT)).toBe(5);
    }

    // =========================================================================
    // gcd (GF(256))
    // =========================================================================
    //
    // NOTE: The Euclidean polynomial GCD algorithm requires *exact* field division
    // at each step (the quotient must fully eliminate the leading term).
    // INTEGER_OPS uses truncating integer division, which is not exact for
    // non-monic divisors.  GCD tests therefore use GF256_OPS where every non-zero
    // element has a multiplicative inverse and division is always exact.

    /**
     * gcd(p, zero) = p and gcd(zero, p) = p (zero polynomial is the identity for gcd).
     */
    static void gcd_gf256_withZero() {
        int[] a = {1, 2, 3};
        arrayEquals(Polynomial.normalize(a), Polynomial.gcd(a, new int[0], GF));
        arrayEquals(Polynomial.normalize(a), Polynomial.gcd(new int[0], a, GF));
    }

    /**
     * gcd(g, factor) where factor divides g exactly: result must divide g with zero remainder.
     *
     * g(x) = [8,6,1] = (x+2)(x+4).  factor = [2,1] = (x+2).
     * The GCD must be a multiple of [2,1].
     */
    static void gcd_gf256_exactFactor() {
        int[] g      = {8, 6, 1};   // (x+2)(x+4)
        int[] factor = {2, 1};      // (x+2)
        int[] gcdResult = Polynomial.gcd(g, factor, GF);
        // The GCD must divide g with zero remainder.
        arrayEquals(new int[0], Polynomial.mod(g, gcdResult, GF));
        // The GCD must divide factor with zero remainder.
        arrayEquals(new int[0], Polynomial.mod(factor, gcdResult, GF));
        // The GCD must have degree >= 1.
        expect(Polynomial.degree(gcdResult) >= 1).toBeTrue();
    }

    /**
     * Two distinct irreducible linear factors are coprime: their GCD is a unit (degree 0).
     * (x+2) and (x+8) have no common root and are coprime over GF(256).
     */
    static void gcd_gf256_coprime() {
        int[] a = {2, 1};   // x + α   (root = α  = 2)
        int[] b = {8, 1};   // x + α³  (root = α³ = 8)
        int[] g = Polynomial.gcd(a, b, GF);
        // Coprime polynomials have a constant GCD (degree 0).
        expect(Polynomial.degree(g)).toBe(0);
    }

    // =========================================================================
    // GF(256) polynomial arithmetic
    // =========================================================================

    /**
     * In GF(256), addition is XOR. [3,5] + [3,7] = [0,2] → normalize → [0,2].
     * 3^3=0, 5^7=2 → result = [0, 2].
     */
    static void add_gf256_isXor() {
        int[] a = {3, 5};
        int[] b = {3, 7};
        arrayEquals(new int[]{0, 2}, Polynomial.add(a, b, GF));
    }

    /**
     * In GF(256), subtraction equals addition (XOR).
     */
    static void sub_gf256_equalsAdd() {
        int[] a = {10, 20, 30};
        int[] b = {5, 15, 25};
        arrayEquals(Polynomial.add(a, b, GF), Polynomial.sub(a, b, GF));
    }

    /**
     * GF(256) polynomial multiply: [2,1] × [4,1] = [8,6,1].
     *
     * This is the RS generator polynomial for nCheck=2:
     *   g(x) = (x+α)(x+α²) = (x+2)(x+4)
     *
     * Coefficients:
     *   [0] = GF.mul(2,4) = 8
     *   [1] = GF.mul(2,1) XOR GF.mul(4,1) = 2 XOR 4 = 6
     *   [2] = 1
     *
     * So [2,1] × [4,1] = [8,6,1]. This is the nCheck=2 generator polynomial.
     */
    static void mul_gf256_generatorNCheck2() {
        int[] a = {2, 1};   // (x + 2) = (x + α)
        int[] b = {4, 1};   // (x + 4) = (x + α²)
        // Expected: [8, 6, 1]
        arrayEquals(new int[]{8, 6, 1}, Polynomial.mul(a, b, GF));
    }

    /**
     * GF(256) evaluate: the generator polynomial [8,6,1] has roots at α=2 and α²=4.
     */
    static void evaluate_gf256_generatorRoots() {
        int[] gen = {8, 6, 1};  // g(x) = x² + 6x + 8 (nCheck=2 generator)
        // g(2)  must be 0:  8 XOR mul(6,2) XOR mul(1,4) = 8 XOR 12 XOR 4 = 0
        expect(Polynomial.evaluate(gen, 2, GF)).toBe(0);
        // g(4)  must be 0:  8 XOR mul(6,4) XOR mul(1,16) = 8 XOR 24 XOR 16 = 0
        expect(Polynomial.evaluate(gen, 4, GF)).toBe(0);
    }

    /**
     * GF(256) divmod: dividing a polynomial by a factor should give zero remainder.
     */
    static void divmod_gf256_exactDivision() {
        // g(x) = [8,6,1] is (x+2)(x+4).  Divide by (x+2) = [2,1].
        int[] g = {8, 6, 1};
        int[] factor = {2, 1};
        int[][] qr = Polynomial.divmod(g, factor, GF);
        // Remainder must be zero.
        arrayEquals(new int[0], qr[1]);
        // Quotient must be [4,1] = (x+4).
        arrayEquals(new int[]{4, 1}, qr[0]);
    }

    // =========================================================================
    // Edge cases
    // =========================================================================

    static void mul_int_commutativity() {
        int[] a = {1, 2, 3};
        int[] b = {4, 5};
        arrayEquals(Polynomial.mul(a, b, INT), Polynomial.mul(b, a, INT));
    }

    static void add_int_commutativity() {
        int[] a = {1, 2, 3};
        int[] b = {4, 5};
        arrayEquals(Polynomial.add(a, b, INT), Polynomial.add(b, a, INT));
    }

    static void divmod_gf256_byZeroThrows() {
        thrown(ArithmeticException.class, () -> Polynomial.divmod(new int[]{1, 2}, new int[0], GF));
    }

    static void evaluate_gf256_zeroPolynomial() {
        expect(Polynomial.evaluate(new int[0], 42, GF)).toBe(0);
    }
}
