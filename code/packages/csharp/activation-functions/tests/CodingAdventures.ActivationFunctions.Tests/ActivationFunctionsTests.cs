using System.Text;
using CodingAdventures.TestBootstrap.L0;
using static CodingAdventures.TestBootstrap.L0.Assertions;
using Activation = CodingAdventures.ActivationFunctions.ActivationFunctions;

namespace CodingAdventures.ActivationFunctions.Tests;

/// <summary>
/// Standalone Level 0 TAP v14 test runner for <see cref="Activation"/>.
/// Exercises spec-vector accuracy, overflow clamping, and derivative symmetry
/// without external test framework dependencies.
/// </summary>
public static class ActivationFunctionsTests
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

        suite.Add("activation/linear-and-derivative-match-identity", _ =>
        {
            AssertClose(-3.0, Activation.Linear(-3.0));
            AssertClose(0.0, Activation.Linear(0.0));
            AssertClose(5.0, Activation.Linear(5.0));

            AssertClose(1.0, Activation.LinearDerivative(-3.0));
            AssertClose(1.0, Activation.LinearDerivative(0.0));
            AssertClose(1.0, Activation.LinearDerivative(5.0));
            return Verdict.Pass;
        });

        suite.Add("activation/sigmoid-matches-spec-vectors", _ =>
        {
            AssertClose(0.5, Activation.Sigmoid(0.0));
            AssertClose(0.7310585786300049, Activation.Sigmoid(1.0));
            AssertClose(0.2689414213699951, Activation.Sigmoid(-1.0));
            AssertClose(0.9999546021312976, Activation.Sigmoid(10.0));
            AssertClose(0.0, Activation.Sigmoid(-710.0));
            AssertClose(1.0, Activation.Sigmoid(710.0));
            return Verdict.Pass;
        });

        suite.Add("activation/sigmoid-derivative-matches-spec-vectors", _ =>
        {
            AssertClose(0.25, Activation.SigmoidDerivative(0.0));
            AssertClose(0.19661193324148185, Activation.SigmoidDerivative(1.0));
            AssertClose(0.00004539580773595167, Activation.SigmoidDerivative(10.0));
            return Verdict.Pass;
        });

        suite.Add("activation/relu-and-derivative-match-piecewise", _ =>
        {
            AssertClose(5.0, Activation.Relu(5.0));
            AssertClose(0.0, Activation.Relu(-3.0));
            AssertClose(0.0, Activation.Relu(0.0));

            AssertClose(1.0, Activation.ReluDerivative(5.0));
            AssertClose(0.0, Activation.ReluDerivative(-3.0));
            AssertClose(0.0, Activation.ReluDerivative(0.0));
            return Verdict.Pass;
        });

        suite.Add("activation/leaky-relu-and-derivative-keep-negative-slope", _ =>
        {
            AssertClose(5.0, Activation.LeakyRelu(5.0));
            AssertClose(-0.03, Activation.LeakyRelu(-3.0));
            AssertClose(0.0, Activation.LeakyRelu(0.0));

            AssertClose(1.0, Activation.LeakyReluDerivative(5.0));
            AssertClose(0.01, Activation.LeakyReluDerivative(-3.0));
            AssertClose(0.01, Activation.LeakyReluDerivative(0.0));
            return Verdict.Pass;
        });

        suite.Add("activation/tanh-and-derivative-match-reference", _ =>
        {
            AssertClose(0.0, Activation.Tanh(0.0));
            AssertClose(0.7615941559557649, Activation.Tanh(1.0));
            AssertClose(-0.7615941559557649, Activation.Tanh(-1.0));

            AssertClose(1.0, Activation.TanhDerivative(0.0));
            AssertClose(0.41997434161402614, Activation.TanhDerivative(1.0));
            return Verdict.Pass;
        });

        suite.Add("activation/softplus-and-derivative-match-reference", _ =>
        {
            AssertClose(0.6931471805599453, Activation.Softplus(0.0));
            AssertClose(1.3132616875182228, Activation.Softplus(1.0));
            AssertClose(0.31326168751822286, Activation.Softplus(-1.0));
            Expect(Activation.Softplus(1000.0)).ToBeGreaterThan(999.0);

            AssertClose(0.5, Activation.SoftplusDerivative(0.0));
            AssertClose(Activation.Sigmoid(1.0), Activation.SoftplusDerivative(1.0));
            AssertClose(Activation.Sigmoid(-1.0), Activation.SoftplusDerivative(-1.0));
            return Verdict.Pass;
        });

        suite.Add("activation/symmetry-and-range-properties", _ =>
        {
            foreach (double sample in new[] { -6.0, -1.5, -0.5, 0.5, 1.5, 6.0 })
            {
                double sigmoid = Activation.Sigmoid(sample);
                Expect(sigmoid).ToBeGreaterThanOrEqual(0.0);
                Expect(sigmoid).ToBeLessThanOrEqual(1.0);
                AssertClose(sigmoid, 1.0 - Activation.Sigmoid(-sample), 1e-10);

                double tanh = Activation.Tanh(sample);
                Expect(tanh).ToBeGreaterThanOrEqual(-1.0);
                Expect(tanh).ToBeLessThanOrEqual(1.0);
                AssertClose(tanh, -Activation.Tanh(-sample), 1e-10);

                Expect(Activation.SigmoidDerivative(sample)).ToBeGreaterThanOrEqual(0.0);
                Expect(Activation.ReluDerivative(sample)).ToBeGreaterThanOrEqual(0.0);
                Expect(Activation.LeakyReluDerivative(sample)).ToBeGreaterThanOrEqual(0.0);
                Expect(Activation.TanhDerivative(sample)).ToBeGreaterThanOrEqual(0.0);
                Expect(Activation.SoftplusDerivative(sample)).ToBeGreaterThanOrEqual(0.0);
            }

            return Verdict.Pass;
        });

        return suite;
    }

    private static void AssertClose(double expected, double actual, double tolerance = 1e-12)
    {
        Expect(Math.Abs(expected - actual)).ToBeLessThanOrEqual(tolerance);
    }
}
