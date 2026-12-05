using CodingAdventures.TestBootstrap.L0;
using static CodingAdventures.TestBootstrap.L0.Assertions;
using Loss = CodingAdventures.LossFunctions.LossFunctions;

namespace CodingAdventures.LossFunctions.Tests;

public static class LossFunctionsTests
{
    public static int Main(string[] args)
    {
        Suite suite = new();
        suite.Add("CoreLossFunctionsMatchTheSpecVectors", _ => { CoreLossFunctionsMatchTheSpecVectors(); return Verdict.Pass; });
        suite.Add("IdenticalVectorsHaveZeroRegressionLoss", _ => { IdenticalVectorsHaveZeroRegressionLoss(); return Verdict.Pass; });
        suite.Add("DerivativesMatchTheReferenceCalculations", _ => { DerivativesMatchTheReferenceCalculations(); return Verdict.Pass; });
        suite.Add("InvalidShapesThrowForEveryLoss", _ => { InvalidShapesThrowForEveryLoss(); return Verdict.Pass; });
        suite.Add("EmptyVectorsThrowForEveryLoss", _ => { EmptyVectorsThrowForEveryLoss(); return Verdict.Pass; });
        suite.Add("CrossEntropyClampsBoundaryProbabilitiesToStayFinite", _ => { CrossEntropyClampsBoundaryProbabilitiesToStayFinite(); return Verdict.Pass; });
        return RunMain.Run(suite, args);
    }

    private static void AssertClose(double expected, double actual, double tolerance = 1e-9)
    {
        Expect(double.IsNaN(actual)).ToBeFalse();
        Expect(Math.Abs(expected - actual)).ToBeLessThanOrEqual(tolerance);
    }

    private static void AssertClose(double[] expected, double[] actual, double tolerance = 1e-9)
    {
        Expect(actual.Length).ToBe(expected.Length);
        for (var i = 0; i < expected.Length; i++)
        {
            AssertClose(expected[i], actual[i], tolerance);
        }
    }

    private static void CoreLossFunctionsMatchTheSpecVectors()
    {
        AssertClose(0.02, Loss.Mse([1.0, 0.0, 0.0], [0.9, 0.1, 0.2]));
        AssertClose(0.13333333333333333, Loss.Mae([1.0, 0.0, 0.0], [0.9, 0.1, 0.2]));
        AssertClose(0.14462152754328741, Loss.Bce([1.0, 0.0, 1.0], [0.9, 0.1, 0.8]));
        AssertClose(0.07438118377140324, Loss.Cce([1.0, 0.0, 0.0], [0.8, 0.1, 0.1]));
    }

    private static void IdenticalVectorsHaveZeroRegressionLoss()
    {
        var values = new[] { 1.0, 0.0, 0.5 };
        AssertClose(0.0, Loss.Mse(values, values));
        AssertClose(0.0, Loss.Mae(values, values));
    }

    private static void DerivativesMatchTheReferenceCalculations()
    {
        AssertClose([-0.2, 0.2], Loss.MseDerivative([1.0, 0.0], [0.8, 0.2]));
        AssertClose([-1.0 / 3.0, 1.0 / 3.0, 0.0], Loss.MaeDerivative([1.0, 0.0, 0.5], [0.8, 0.2, 0.5]));
        AssertClose([-0.625, 0.625], Loss.BceDerivative([1.0, 0.0], [0.8, 0.2]));
        AssertClose([-0.625, 0.0], Loss.CceDerivative([1.0, 0.0], [0.8, 0.2]));
    }

    private static void InvalidShapesThrowForEveryLoss()
    {
        Expect(() => Loss.Mse([1.0], [0.9, 0.1])).ToThrow<ArgumentException>();
        Expect(() => Loss.Mae([1.0], [0.9, 0.1])).ToThrow<ArgumentException>();
        Expect(() => Loss.Bce([1.0], [0.9, 0.1])).ToThrow<ArgumentException>();
        Expect(() => Loss.Cce([1.0], [0.9, 0.1])).ToThrow<ArgumentException>();
    }

    private static void EmptyVectorsThrowForEveryLoss()
    {
        Expect(() => Loss.Mse([], [])).ToThrow<ArgumentException>();
        Expect(() => Loss.Mae([], [])).ToThrow<ArgumentException>();
        Expect(() => Loss.Bce([], [])).ToThrow<ArgumentException>();
        Expect(() => Loss.Cce([], [])).ToThrow<ArgumentException>();
    }

    private static void CrossEntropyClampsBoundaryProbabilitiesToStayFinite()
    {
        var bce = Loss.Bce([1.0, 0.0], [1.0, 0.0]);
        var cce = Loss.Cce([1.0, 0.0, 0.0], [1.0, 0.0, 0.0]);

        Expect(double.IsFinite(bce)).ToBeTrue();
        Expect(double.IsFinite(cce)).ToBeTrue();
    }
}
