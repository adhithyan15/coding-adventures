using System.Text;
using CodingAdventures.TestBootstrap.L0;
using static CodingAdventures.TestBootstrap.L0.Assertions;
using Norm = CodingAdventures.FeatureNormalization.FeatureNormalization;

namespace CodingAdventures.FeatureNormalization.Tests;

/// <summary>
/// Standalone Level 0 TAP v14 test runner for <see cref="Norm"/>.
/// Exercises standard scaling, min-max scaling, and constant-column handling
/// without external test framework dependencies.
/// </summary>
public static class FeatureNormalizationTests
{
    private static readonly IReadOnlyList<IReadOnlyList<double>> Rows =
    [
        [1000.0, 3.0, 1.0],
        [1500.0, 4.0, 0.0],
        [2000.0, 5.0, 1.0],
    ];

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

        suite.Add("feature-normalization/standard-scaler-centers-and-scales-columns", _ =>
        {
            var scaler = Norm.FitStandardScaler(Rows);
            AssertClose(1500.0, scaler.Means[0]);
            AssertClose(4.0, scaler.Means[1]);

            var transformed = Norm.TransformStandard(Rows, scaler);
            AssertClose(-1.224744871391589, transformed[0][0]);
            AssertClose(0.0, transformed[1][0]);
            AssertClose(1.224744871391589, transformed[2][0]);
            return Verdict.Pass;
        });

        suite.Add("feature-normalization/min-max-scaler-maps-columns-to-unit-range", _ =>
        {
            var transformed = Norm.TransformMinMax(Rows, Norm.FitMinMaxScaler(Rows));
            Expect(transformed[0]).ToEqual(new[] { 0.0, 0.0, 1.0 });
            Expect(transformed[1]).ToEqual(new[] { 0.5, 0.5, 0.0 });
            Expect(transformed[2]).ToEqual(new[] { 1.0, 1.0, 1.0 });
            return Verdict.Pass;
        });

        suite.Add("feature-normalization/constant-columns-map-to-zero", _ =>
        {
            IReadOnlyList<IReadOnlyList<double>> rows = [[1.0, 7.0], [2.0, 7.0]];
            var standard = Norm.TransformStandard(rows, Norm.FitStandardScaler(rows));
            var minMax = Norm.TransformMinMax(rows, Norm.FitMinMaxScaler(rows));
            AssertClose(0.0, standard[0][1]);
            AssertClose(0.0, minMax[0][1]);
            return Verdict.Pass;
        });

        return suite;
    }

    private static void AssertClose(double expected, double actual) =>
        Expect(Math.Abs(expected - actual)).ToBeLessThanOrEqual(1e-9);
}
