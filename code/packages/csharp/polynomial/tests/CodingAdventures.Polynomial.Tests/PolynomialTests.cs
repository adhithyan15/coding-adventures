using System.Text;
using CodingAdventures.TestBootstrap.L0;
using static CodingAdventures.TestBootstrap.L0.Assertions;

namespace CodingAdventures.Polynomial.Tests;

// PolynomialTests.cs -- Comprehensive tests for the Polynomial library
// =====================================================================
//
// Each section matches a function in Polynomial.cs. Tests are arranged from
// simplest (constants, degree) through arithmetic to GCD, verifying both
// normal use and edge cases.

public static class PolynomialTests
{
    // =========================================================================
    // Helpers: small polynomials we reuse throughout
    // =========================================================================

    // p0 = [] (the zero polynomial)
    private static readonly double[] P0 = [];
    // p1 = [1]  (constant polynomial 1)
    private static readonly double[] P1 = [1.0];
    // p12 = [1, 2]  = 1 + 2x
    private static readonly double[] P12 = [1.0, 2.0];
    // p34 = [3, 4]  = 3 + 4x
    private static readonly double[] P34 = [3.0, 4.0];
    // p123 = [1, 2, 3] = 1 + 2x + 3x²
    private static readonly double[] P123 = [1.0, 2.0, 3.0];
    // p573 = [5, 7, 3] = 5 + 7x + 3x²  (= P12 + P34 shifted one term? No — used as test literal)
    private static readonly double[] P573 = [5.0, 7.0, 3.0];

    public static void Register(Suite suite)
    {
        // =========================================================================
        // VERSION
        // =========================================================================

        suite.Add("PolynomialTests/ExposesExpectedVersion", _ =>
        {
            Expect(Polynomial.VERSION).ToBe("0.1.0");
            return Verdict.Pass;
        });

        // =========================================================================
        // Normalize
        // =========================================================================

        suite.Add("PolynomialTests/NormalizeStripsTrailingZeros", _ =>
        {
            // [1, 0, 0] represents the same constant polynomial as [1].
            Expect(Polynomial.Normalize([1.0, 0.0, 0.0])).ToEqual(new double[] { 1.0 });
            return Verdict.Pass;
        });

        suite.Add("PolynomialTests/NormalizeHandlesAllZeros", _ =>
        {
            // [0], [0, 0], [0, 0, 0] are all the zero polynomial.
            Expect(Polynomial.Normalize([0.0])).ToEqual(Array.Empty<double>());
            Expect(Polynomial.Normalize([0.0, 0.0])).ToEqual(Array.Empty<double>());
            return Verdict.Pass;
        });

        suite.Add("PolynomialTests/NormalizeHandlesEmptyArray", _ =>
        {
            Expect(Polynomial.Normalize([])).ToEqual(Array.Empty<double>());
            return Verdict.Pass;
        });

        suite.Add("PolynomialTests/NormalizeAlreadyNormalizedIsIdentity", _ =>
        {
            // A polynomial with no trailing zeros should be returned as-is.
            var result = Polynomial.Normalize([1.0, 2.0, 3.0]);
            Expect(result).ToEqual(new double[] { 1.0, 2.0, 3.0 });
            return Verdict.Pass;
        });

        suite.Add("PolynomialTests/NormalizeMiddleZerosAreKept", _ =>
        {
            // Interior zeros (non-trailing) must be kept — they represent missing terms.
            // [1, 0, 3] = 1 + 0x + 3x² is already normalized.
            Expect(Polynomial.Normalize([1.0, 0.0, 3.0])).ToEqual(new double[] { 1.0, 0.0, 3.0 });
            return Verdict.Pass;
        });

        // =========================================================================
        // Degree
        // =========================================================================

        suite.Add("PolynomialTests/DegreeOfZeroPolynomialIsMinusOne", _ =>
        {
            // The zero polynomial has degree -1 by convention (allows divmod to terminate).
            Expect(Polynomial.Degree([])).ToBe(-1);
            return Verdict.Pass;
        });

        suite.Add("PolynomialTests/DegreeOfAllZeroCoeffsIsMinusOne", _ =>
        {
            Expect(Polynomial.Degree([0.0, 0.0])).ToBe(-1);
            return Verdict.Pass;
        });

        suite.Add("PolynomialTests/DegreeOfConstantIsZero", _ =>
        {
            // Any non-zero constant has degree 0.
            Expect(Polynomial.Degree([7.0])).ToBe(0);
            return Verdict.Pass;
        });

        suite.Add("PolynomialTests/DegreeOfLinearIsOne", _ =>
        {
            Expect(Polynomial.Degree([3.0, 5.0])).ToBe(1);
            return Verdict.Pass;
        });

        suite.Add("PolynomialTests/DegreeOfQuadraticIsTwo", _ =>
        {
            Expect(Polynomial.Degree([1.0, 2.0, 3.0])).ToBe(2);
            return Verdict.Pass;
        });

        suite.Add("PolynomialTests/DegreeIgnoresTrailingZeros", _ =>
        {
            // [3, 0, 0] normalizes to [3] which has degree 0.
            Expect(Polynomial.Degree([3.0, 0.0, 0.0])).ToBe(0);
            return Verdict.Pass;
        });

        // =========================================================================
        // Zero and One
        // =========================================================================

        suite.Add("PolynomialTests/ZeroReturnsEmptyArray", _ =>
        {
            Expect(Polynomial.Zero()).ToEqual(Array.Empty<double>());
            return Verdict.Pass;
        });

        suite.Add("PolynomialTests/OneReturnsArrayWithSingleOne", _ =>
        {
            Expect(Polynomial.One()).ToEqual(new double[] { 1.0 });
            return Verdict.Pass;
        });

        suite.Add("PolynomialTests/ZeroIsAdditiveIdentity", _ =>
        {
            // p + 0 = p for any polynomial p.
            var sum = Polynomial.Add(P123, Polynomial.Zero());
            Expect(sum).ToEqual(P123);
            return Verdict.Pass;
        });

        suite.Add("PolynomialTests/OneIsMultiplicativeIdentity", _ =>
        {
            // p * 1 = p for any polynomial p.
            var product = Polynomial.Multiply(P123, Polynomial.One());
            Expect(product).ToEqual(P123);
            return Verdict.Pass;
        });

        // =========================================================================
        // Add
        // =========================================================================

        suite.Add("PolynomialTests/AddTwoConstantsGivesTheirSum", _ =>
        {
            // [3] + [4] = [7]
            Expect(Polynomial.Add([3.0], [4.0])).ToEqual(new double[] { 7.0 });
            return Verdict.Pass;
        });

        suite.Add("PolynomialTests/AddPolynomialsOfSameLength", _ =>
        {
            // [1, 2] + [3, 4] = [4, 6]  (1+3, 2+4)
            Expect(Polynomial.Add(P12, P34)).ToEqual(new double[] { 4.0, 6.0 });
            return Verdict.Pass;
        });

        suite.Add("PolynomialTests/AddPolynomialsOfDifferentLengths", _ =>
        {
            // [1, 2, 3] + [4, 5] = [5, 7, 3]
            Expect(Polynomial.Add(P123, [4.0, 5.0])).ToEqual(new double[] { 5.0, 7.0, 3.0 });
            return Verdict.Pass;
        });

        suite.Add("PolynomialTests/AddWithZeroPolynomialIsIdentity", _ =>
        {
            Expect(Polynomial.Add(P123, P0)).ToEqual(P123);
            Expect(Polynomial.Add(P0, P123)).ToEqual(P123);
            return Verdict.Pass;
        });

        suite.Add("PolynomialTests/AddCancellationNormalizes", _ =>
        {
            // [5, 7, 3] + [−5, −7, −3] = [0, 0, 0] → normalize → []
            Expect(Polynomial.Add(P573, [-5.0, -7.0, -3.0])).ToEqual(Array.Empty<double>());
            return Verdict.Pass;
        });

        suite.Add("PolynomialTests/AddIsCommutative", _ =>
        {
            Expect(Polynomial.Add(P12, P123)).ToEqual(Polynomial.Add(P123, P12));
            return Verdict.Pass;
        });

        // =========================================================================
        // Subtract
        // =========================================================================

        suite.Add("PolynomialTests/SubtractSamePolynomialGivesZero", _ =>
        {
            // p - p = 0 for any p.
            Expect(Polynomial.Subtract(P123, P123)).ToEqual(Array.Empty<double>());
            return Verdict.Pass;
        });

        suite.Add("PolynomialTests/SubtractFromZeroNegates", _ =>
        {
            // 0 - [1, 2] = [-1, -2]
            Expect(Polynomial.Subtract(P0, P12)).ToEqual(new double[] { -1.0, -2.0 });
            return Verdict.Pass;
        });

        suite.Add("PolynomialTests/SubtractStripsTrailingZero", _ =>
        {
            // [5, 7, 3] - [1, 2, 3] = [4, 5, 0] → normalize → [4, 5]
            Expect(Polynomial.Subtract(P573, P123)).ToEqual(new double[] { 4.0, 5.0 });
            return Verdict.Pass;
        });

        suite.Add("PolynomialTests/SubtractPolynomialsOfDifferentLengths", _ =>
        {
            // [1, 2, 3] - [1, 2] = [0, 0, 3] → normalize → [0, 0, 3] (interior zeros kept)
            Expect(Polynomial.Subtract(P123, P12)).ToEqual(new double[] { 0.0, 0.0, 3.0 });
            return Verdict.Pass;
        });

        // =========================================================================
        // Multiply
        // =========================================================================

        suite.Add("PolynomialTests/MultiplyByZeroPolynomialGivesZero", _ =>
        {
            Expect(Polynomial.Multiply(P123, P0)).ToEqual(Array.Empty<double>());
            Expect(Polynomial.Multiply(P0, P123)).ToEqual(Array.Empty<double>());
            return Verdict.Pass;
        });

        suite.Add("PolynomialTests/MultiplyByOneIsIdentity", _ =>
        {
            Expect(Polynomial.Multiply(P123, P1)).ToEqual(P123);
            Expect(Polynomial.Multiply(P1, P123)).ToEqual(P123);
            return Verdict.Pass;
        });

        suite.Add("PolynomialTests/MultiplyTwoLinearPolynomials", _ =>
        {
            // (1 + 2x)(3 + 4x) = 3 + 4x + 6x + 8x² = 3 + 10x + 8x²
            Expect(Polynomial.Multiply(P12, P34)).ToEqual(new double[] { 3.0, 10.0, 8.0 });
            return Verdict.Pass;
        });

        suite.Add("PolynomialTests/MultiplyIsCommutative", _ =>
        {
            Expect(Polynomial.Multiply(P12, P123)).ToEqual(Polynomial.Multiply(P123, P12));
            return Verdict.Pass;
        });

        suite.Add("PolynomialTests/MultiplyDegreeIsSum", _ =>
        {
            // degree(a * b) = degree(a) + degree(b)
            var product = Polynomial.Multiply(P123, P34);
            Expect(Polynomial.Degree(product)).ToBe(Polynomial.Degree(P123) + Polynomial.Degree(P34));
            return Verdict.Pass;
        });

        suite.Add("PolynomialTests/MultiplyConstantScalesCoefficients", _ =>
        {
            // [3] * [1, 2, 3] = [3, 6, 9]
            Expect(Polynomial.Multiply([3.0], P123)).ToEqual(new double[] { 3.0, 6.0, 9.0 });
            return Verdict.Pass;
        });

        suite.Add("PolynomialTests/MultiplyTwoConstants", _ =>
        {
            // [5] * [4] = [20]
            Expect(Polynomial.Multiply([5.0], [4.0])).ToEqual(new double[] { 20.0 });
            return Verdict.Pass;
        });

        // =========================================================================
        // DivMod
        // =========================================================================

        suite.Add("PolynomialTests/DivModByZeroThrows", _ =>
        {
            Expect(() => Polynomial.DivMod(P12, P0)).ToThrow<InvalidOperationException>();
            return Verdict.Pass;
        });

        suite.Add("PolynomialTests/DivModWhenAHasLowerDegreeThanB", _ =>
        {
            // degree(a) < degree(b) → quotient = [], remainder = a.
            var (q, r) = Polynomial.DivMod([4.0, 5.0], [1.0, 2.0, 3.0]);
            Expect(q).ToEqual(Array.Empty<double>());
            Expect(r).ToEqual(new double[] { 4.0, 5.0 });
            return Verdict.Pass;
        });

        suite.Add("PolynomialTests/DivModExactDivisionHasZeroRemainder", _ =>
        {
            // (3 + 10x + 8x²) / (1 + 2x) should divide exactly: (1+2x)(3+4x) = 3+10x+8x²
            var (q, r) = Polynomial.DivMod([3.0, 10.0, 8.0], P12);
            Expect(q).ToEqual(P34);
            Expect(r).ToEqual(Array.Empty<double>());
            return Verdict.Pass;
        });

        suite.Add("PolynomialTests/DivModSpecExampleFromSpec", _ =>
        {
            // From the spec: divide [5, 1, 3, 2] = 5 + x + 3x² + 2x³  by  [2, 1] = 2 + x
            // Expected: quotient = [3, -1, 2], remainder = [-1]
            var (q, r) = Polynomial.DivMod([5.0, 1.0, 3.0, 2.0], [2.0, 1.0]);
            Expect(q).ToEqual(new double[] { 3.0, -1.0, 2.0 });
            Expect(r).ToEqual(new double[] { -1.0 });
            return Verdict.Pass;
        });

        suite.Add("PolynomialTests/DivModSatisfiesDividendEquality", _ =>
        {
            // Verify a = b*q + r for a general case.
            double[] a = [5.0, 1.0, 3.0, 2.0];
            double[] b = [2.0, 1.0];
            var (q, r) = Polynomial.DivMod(a, b);

            // Reconstruct b*q + r and compare to a.
            var reconstructed = Polynomial.Add(Polynomial.Multiply(b, q), r);
            Expect(reconstructed).ToEqual(Polynomial.Normalize(a));
            return Verdict.Pass;
        });

        suite.Add("PolynomialTests/DivModDivideByItself", _ =>
        {
            // Any poly divided by itself has quotient [1] and remainder [].
            var (q, r) = Polynomial.DivMod(P123, P123);
            Expect(q).ToEqual(new double[] { 1.0 });
            Expect(r).ToEqual(Array.Empty<double>());
            return Verdict.Pass;
        });

        suite.Add("PolynomialTests/DivModDivideByConstant", _ =>
        {
            // [6, 4, 2] / [2] = [3, 2, 1] with no remainder.
            var (q, r) = Polynomial.DivMod([6.0, 4.0, 2.0], [2.0]);
            Expect(q).ToEqual(new double[] { 3.0, 2.0, 1.0 });
            Expect(r).ToEqual(Array.Empty<double>());
            return Verdict.Pass;
        });

        suite.Add("PolynomialTests/DivideReturnsQuotient", _ =>
        {
            var q = Polynomial.Divide([3.0, 10.0, 8.0], P12);
            Expect(q).ToEqual(P34);
            return Verdict.Pass;
        });

        suite.Add("PolynomialTests/ModReturnsRemainder", _ =>
        {
            var r = Polynomial.Mod([5.0, 1.0, 3.0, 2.0], [2.0, 1.0]);
            Expect(r).ToEqual(new double[] { -1.0 });
            return Verdict.Pass;
        });

        // =========================================================================
        // Evaluate
        // =========================================================================

        suite.Add("PolynomialTests/EvaluateZeroPolynomialIsAlwaysZero", _ =>
        {
            Expect(Polynomial.Evaluate(P0, 0.0)).ToBe(0.0);
            Expect(Polynomial.Evaluate(P0, 42.0)).ToBe(0.0);
            Expect(Polynomial.Evaluate(P0, -99.0)).ToBe(0.0);
            return Verdict.Pass;
        });

        suite.Add("PolynomialTests/EvaluateConstantPolynomialAtAnyPoint", _ =>
        {
            // [7] evaluates to 7 regardless of x.
            Expect(Polynomial.Evaluate([7.0], 0.0)).ToBe(7.0);
            Expect(Polynomial.Evaluate([7.0], 100.0)).ToBe(7.0);
            return Verdict.Pass;
        });

        suite.Add("PolynomialTests/EvaluateLinearAtZeroIsConstantTerm", _ =>
        {
            // p(0) = a₀ for any polynomial (Horner step with x=0 kills all other terms).
            Expect(Polynomial.Evaluate([3.0, 5.0], 0.0)).ToBe(3.0);
            return Verdict.Pass;
        });

        suite.Add("PolynomialTests/EvaluateSpecExampleFromSpec", _ =>
        {
            // From spec: [3, 1, 2] = 3 + x + 2x² at x = 4 should give 39.
            Expect(Polynomial.Evaluate([3.0, 1.0, 2.0], 4.0)).ToBe(39.0);
            return Verdict.Pass;
        });

        suite.Add("PolynomialTests/EvaluateAtOneIsCoefficientsSum", _ =>
        {
            // p(1) = sum of all coefficients (every x^i = 1).
            var p = new double[] { 1.0, 2.0, 3.0 };
            Expect(Polynomial.Evaluate(p, 1.0)).ToBe(6.0);
            return Verdict.Pass;
        });

        suite.Add("PolynomialTests/EvaluateAtMinusOne", _ =>
        {
            // [1, 2, 3] at x = -1: 1 - 2 + 3 = 2.
            Expect(Polynomial.Evaluate([1.0, 2.0, 3.0], -1.0)).ToBe(2.0);
            return Verdict.Pass;
        });

        suite.Add("PolynomialTests/EvaluateMatchesNaiveFormula", _ =>
        {
            // Cross-check Horner vs direct calculation: [2, 0, 1] = 2 + x² at x = 3.
            // Naive: 2 + 0*3 + 1*9 = 11.
            Expect(Polynomial.Evaluate([2.0, 0.0, 1.0], 3.0)).ToBe(11.0);
            return Verdict.Pass;
        });

        // =========================================================================
        // Gcd
        // =========================================================================

        suite.Add("PolynomialTests/GcdWithZeroPolynomialReturnsOther", _ =>
        {
            // gcd(p, []) = p for any p.
            Expect(Polynomial.Gcd(P123, P0)).ToEqual(P123);
            // gcd([], p) = p for any p (after the loop, u = P0 then v = first(p)).
            // Actually gcd([], p): u=[], v=p. v.Length>0: r=mod([],p)=[]; u=p; v=[]. Return p.
            Expect(Polynomial.Gcd(P0, P123)).ToEqual(P123);
            return Verdict.Pass;
        });

        suite.Add("PolynomialTests/GcdOfPolynomialWithItselfIsItself", _ =>
        {
            // gcd(p, p) = p (normalized).
            Expect(Polynomial.Gcd(P123, P123)).ToEqual(Polynomial.Normalize(P123));
            return Verdict.Pass;
        });

        suite.Add("PolynomialTests/GcdConstantResultWhenNoCommonFactor", _ =>
        {
            // (x+1)(x+6) and (x+2)(x+3) share no common non-constant factor.
            // The GCD is some constant (a non-zero scalar), so it must have degree 0.
            // We don't assert an exact value because real-number Euclidean GCD is not
            // normalized to monic form; any non-zero constant divisor is correct.
            var g = Polynomial.Gcd([6.0, 7.0, 1.0], [6.0, 5.0, 1.0]);
            Expect(Polynomial.Degree(g)).ToBe(0);                                        // degree 0 = constant
            Expect(Polynomial.Mod([6.0, 7.0, 1.0], g)).ToEqual(Array.Empty<double>()); // divides a
            Expect(Polynomial.Mod([6.0, 5.0, 1.0], g)).ToEqual(Array.Empty<double>()); // divides b
            return Verdict.Pass;
        });

        suite.Add("PolynomialTests/GcdExtractsCommonLinearFactor", _ =>
        {
            // [2, 3] = 2 + 3x and [4, 6] = 2*(2 + 3x). GCD should be a scalar multiple of [2, 3].
            var g = Polynomial.Gcd([2.0, 3.0], [4.0, 6.0]);
            // The GCD must divide both inputs with zero remainder.
            Expect(Polynomial.Mod([2.0, 3.0], g)).ToEqual(Array.Empty<double>());
            Expect(Polynomial.Mod([4.0, 6.0], g)).ToEqual(Array.Empty<double>());
            // The degree must be 1 (linear common factor).
            Expect(Polynomial.Degree(g)).ToBe(1);
            return Verdict.Pass;
        });

        suite.Add("PolynomialTests/GcdIsCommutative", _ =>
        {
            // gcd(a, b) and gcd(b, a) must be scalar multiples of each other (same degree,
            // same divisibility). We verify they share the same degree and each divides both inputs.
            var g1 = Polynomial.Gcd(P12, P34);
            var g2 = Polynomial.Gcd(P34, P12);
            Expect(Polynomial.Degree(g1)).ToBe(Polynomial.Degree(g2));
            // Both results divide both inputs.
            Expect(Polynomial.Mod(P12, g1)).ToEqual(Array.Empty<double>());
            Expect(Polynomial.Mod(P12, g2)).ToEqual(Array.Empty<double>());
            return Verdict.Pass;
        });

        // =========================================================================
        // Format (display helper)
        // =========================================================================

        suite.Add("PolynomialTests/FormatZeroPolynomial", _ =>
        {
            Expect(Polynomial.Format(P0)).ToBe("0");
            return Verdict.Pass;
        });

        suite.Add("PolynomialTests/FormatConstantPolynomial", _ =>
        {
            Expect(Polynomial.Format([3.0])).ToBe("3");
            return Verdict.Pass;
        });

        suite.Add("PolynomialTests/FormatLinearPolynomial", _ =>
        {
            Expect(Polynomial.Format([1.0, 2.0])).ToBe("1 + 2x");
            return Verdict.Pass;
        });

        suite.Add("PolynomialTests/FormatQuadraticPolynomial", _ =>
        {
            Expect(Polynomial.Format([1.0, 2.0, 3.0])).ToBe("1 + 2x + 3x^2");
            return Verdict.Pass;
        });

        // =========================================================================
        // Null-guard checks
        // =========================================================================

        suite.Add("PolynomialTests/NullInputsThrowArgumentNullException", _ =>
        {
            Expect(() => Polynomial.Normalize(null!)).ToThrow<ArgumentNullException>();
            Expect(() => Polynomial.Degree(null!)).ToThrow<ArgumentNullException>();
            Expect(() => Polynomial.Add(null!, P0)).ToThrow<ArgumentNullException>();
            Expect(() => Polynomial.Add(P0, null!)).ToThrow<ArgumentNullException>();
            Expect(() => Polynomial.Subtract(null!, P0)).ToThrow<ArgumentNullException>();
            Expect(() => Polynomial.Subtract(P0, null!)).ToThrow<ArgumentNullException>();
            Expect(() => Polynomial.Multiply(null!, P0)).ToThrow<ArgumentNullException>();
            Expect(() => Polynomial.Multiply(P0, null!)).ToThrow<ArgumentNullException>();
            Expect(() => Polynomial.DivMod(null!, P1)).ToThrow<ArgumentNullException>();
            Expect(() => Polynomial.DivMod(P1, null!)).ToThrow<ArgumentNullException>();
            Expect(() => Polynomial.Evaluate(null!, 0.0)).ToThrow<ArgumentNullException>();
            Expect(() => Polynomial.Gcd(null!, P0)).ToThrow<ArgumentNullException>();
            Expect(() => Polynomial.Gcd(P0, null!)).ToThrow<ArgumentNullException>();
            Expect(() => Polynomial.Format(null!)).ToThrow<ArgumentNullException>();
            return Verdict.Pass;
        });
    }

    public static int Main(string[] args)
    {
        try
        {
            Console.OutputEncoding = new UTF8Encoding(encoderShouldEmitUTF8Identifier: false);
        }
        catch (IOException)
        {
            // RunMain checks stdout usability cleanly below.
        }

        var suite = new Suite();
        Register(suite);
        return RunMain.Run(suite, args);
    }
}
