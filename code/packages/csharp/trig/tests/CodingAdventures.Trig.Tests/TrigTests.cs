using System.Text;
using CodingAdventures.TestBootstrap.L0;
using static CodingAdventures.TestBootstrap.L0.Assertions;

namespace CodingAdventures.Trig.Tests;

/// <summary>
/// Standalone Level 0 TAP v14 test runner for <see cref="Trig"/>.
/// Exercises TRIG-REF-1 bit-exact conformance, manifest constants, and identities
/// without external test framework dependencies.
/// </summary>
public static class TrigTests
{
    public static int Main(string[] args)
    {
        try
        {
            Console.OutputEncoding = new UTF8Encoding(encoderShouldEmitUTF8Identifier: false);
        }
        catch (IOException)
        {
            // RunMain reports unusable standard output cleanly.
        }

        return RunMain.Run(BuildSuite(), args);
    }

    public static Suite BuildSuite()
    {
        Suite suite = new();

        ConformanceTests.Register(suite);
        ConstantsTests.Register(suite);

        suite.Add("trig/sin-matches-known-points", _ =>
        {
            AssertClose(0.0, Trig.Sin(0.0));
            AssertClose(1.0, Trig.Sin(Trig.PI / 2.0));
            AssertClose(0.0, Trig.Sin(Trig.PI));
            AssertClose(-1.0, Trig.Sin(3.0 * Trig.PI / 2.0));
            return Verdict.Pass;
        });

        suite.Add("trig/cos-matches-known-points", _ =>
        {
            AssertClose(1.0, Trig.Cos(0.0));
            AssertClose(0.0, Trig.Cos(Trig.PI / 2.0));
            AssertClose(-1.0, Trig.Cos(Trig.PI));
            return Verdict.Pass;
        });

        suite.Add("trig/sin-and-cos-odd-even-symmetry", _ =>
        {
            var values = new[] { 0.5, 1.0, 2.0, Trig.PI / 4.0, Trig.PI / 3.0 };
            foreach (var value in values)
            {
                AssertClose(-Trig.Sin(value), Trig.Sin(-value));
                AssertClose(Trig.Cos(value), Trig.Cos(-value));
            }

            return Verdict.Pass;
        });

        suite.Add("trig/pythagorean-identity-holds", _ =>
        {
            var values = new[] { 0.0, 0.5, 1.0, Trig.PI / 6.0, Trig.PI / 4.0, Trig.PI / 3.0, Trig.PI / 2.0, Trig.PI, 2.5, 5.0 };
            foreach (var value in values)
            {
                var sine = Trig.Sin(value);
                var cosine = Trig.Cos(value);
                AssertClose(1.0, sine * sine + cosine * cosine);
            }

            return Verdict.Pass;
        });

        suite.Add("trig/range-reduction-large-inputs", _ =>
        {
            AssertClose(0.0, Trig.Sin(1000.0 * Trig.PI));
            AssertClose(1.0, Trig.Cos(500.0 * 2.0 * Trig.PI));
            return Verdict.Pass;
        });

        suite.Add("trig/angle-conversions-round-trip", _ =>
        {
            AssertClose(Trig.PI, Trig.Radians(180.0));
            AssertClose(Trig.PI / 2.0, Trig.Radians(90.0));
            AssertClose(180.0, Trig.Degrees(Trig.PI));
            AssertClose(90.0, Trig.Degrees(Trig.PI / 2.0));

            foreach (var degrees in new[] { 0.0, 45.0, 90.0, 180.0, 270.0, 360.0 })
            {
                AssertClose(degrees, Trig.Degrees(Trig.Radians(degrees)));
            }

            return Verdict.Pass;
        });

        suite.Add("trig/sqrt-matches-known-values", _ =>
        {
            static bool Relative(double actual, double expected) =>
                Math.Abs(actual - expected) / Math.Abs(expected) <= 1e-12;

            Expect(Trig.Sqrt(0.0)).ToBe(0.0);
            AssertClose(1.0, Trig.Sqrt(1.0));
            AssertClose(2.0, Trig.Sqrt(4.0));
            AssertClose(3.0, Trig.Sqrt(9.0));
            AssertClose(1.41421356237, Trig.Sqrt(2.0));
            AssertClose(0.5, Trig.Sqrt(0.25));
            Expect(Math.Abs(Trig.Sqrt(1e10) - 1e5)).ToBeLessThan(1e-4);
            Expect(Relative(Trig.Sqrt(1e-100), 1e-50)).ToBeTrue();
            Expect(Relative(Trig.Sqrt(double.Epsilon), 2.2227587494850775e-162)).ToBeTrue();
            Expect(Relative(Trig.Sqrt(double.MaxValue), 1.3407807929942596e154)).ToBeTrue();
            Expect(BitConverter.DoubleToInt64Bits(Trig.Sqrt(-0.0))).ToBeLessThan(0L);
            Expect(double.IsPositiveInfinity(Trig.Sqrt(double.PositiveInfinity))).ToBeTrue();
            Expect(Trig.Sqrt(double.NaN)).ToBeNaN();
            return Verdict.Pass;
        });

        suite.Add("trig/sqrt-rejects-negative-inputs", _ =>
        {
            Expect(() => Trig.Sqrt(-1.0)).ToThrow<ArgumentOutOfRangeException>();
            return Verdict.Pass;
        });

        suite.Add("trig/tan-matches-known-values", _ =>
        {
            AssertClose(0.0, Trig.Tan(0.0));
            AssertClose(1.0, Trig.Tan(Trig.PI / 4.0));
            AssertClose(1.0 / Trig.Sqrt(3.0), Trig.Tan(Trig.PI / 6.0));
            AssertClose(-1.0, Trig.Tan(-Trig.PI / 4.0));
            return Verdict.Pass;
        });

        suite.Add("trig/atan-matches-known-values", _ =>
        {
            Expect(Trig.Atan(0.0)).ToBe(0.0);
            AssertClose(Trig.PI / 4.0, Trig.Atan(1.0));
            AssertClose(-Trig.PI / 4.0, Trig.Atan(-1.0));
            AssertClose(Trig.PI / 3.0, Trig.Atan(Trig.Sqrt(3.0)));
            AssertClose(Trig.PI / 6.0, Trig.Atan(1.0 / Trig.Sqrt(3.0)));
            Expect(Math.Abs(Trig.Atan(1e10) - Trig.PI / 2.0)).ToBeLessThan(1e-5);
            Expect(Math.Abs(Trig.Atan(-1e10) + Trig.PI / 2.0)).ToBeLessThan(1e-5);
            return Verdict.Pass;
        });

        suite.Add("trig/atan-preserves-tiny-and-negative-zero", _ =>
        {
            Expect(BitConverter.DoubleToInt64Bits(Trig.Atan(-0.0))).ToBe(long.MinValue);
            Expect(Trig.Atan(Math.ScaleB(1.0, -30))).ToBe(Math.ScaleB(1.0, -30));
            Expect(Trig.Atan(double.Epsilon)).ToBe(double.Epsilon);
            Expect(Trig.Atan(-double.Epsilon)).ToBe(-double.Epsilon);
            return Verdict.Pass;
        });

        suite.Add("trig/atan2-handles-axes-and-quadrants", _ =>
        {
            AssertClose(0.0, Trig.Atan2(0.0, 1.0));
            AssertClose(Trig.PI / 2.0, Trig.Atan2(1.0, 0.0));
            AssertClose(Trig.PI, Trig.Atan2(0.0, -1.0));
            AssertClose(-Trig.PI / 2.0, Trig.Atan2(-1.0, 0.0));
            AssertClose(Trig.PI / 4.0, Trig.Atan2(1.0, 1.0));
            AssertClose(3.0 * Trig.PI / 4.0, Trig.Atan2(1.0, -1.0));
            AssertClose(-3.0 * Trig.PI / 4.0, Trig.Atan2(-1.0, -1.0));
            AssertClose(-Trig.PI / 4.0, Trig.Atan2(-1.0, 1.0));
            return Verdict.Pass;
        });

        return suite;
    }

    private static void AssertClose(double expected, double actual, double tolerance = 1e-10)
    {
        Expect(Math.Abs(expected - actual)).ToBeLessThan(tolerance);
    }
}
