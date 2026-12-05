using CodingAdventures.GradientDescent;
using CodingAdventures.TestBootstrap.L0;
using static CodingAdventures.TestBootstrap.L0.Assertions;

namespace CodingAdventures.GradientDescent.Tests;

public static class GradientDescentTests
{
    public static int Main(string[] args)
    {
        Suite suite = new();
        Register(suite);
        return RunMain.Run(suite, args);
    }

    private static void Check(Suite suite, string id, Action body)
    {
        suite.Add(id, _ =>
        {
            try
            {
                body();
                return Verdict.Pass;
            }
            catch (AssertionFailedException ex)
            {
                return Verdict.Fail(ex.FailureId, ex.Message);
            }
        });
    }

    public static void Register(Suite suite)
    {
        Check(suite, "gradient-descent/sgd-applies-weight-updates", () =>
        {
            var updated = GradientDescent.Sgd([1.0, -0.5, 2.0], [0.1, -0.2, 0.0], 0.1);

            Expect(updated[0]).ToBeCloseTo(0.99, 9);
            Expect(updated[1]).ToBeCloseTo(-0.48, 9);
            Expect(updated[2]).ToBeCloseTo(2.0, 9);
        });

        Check(suite, "gradient-descent/sgd-rejects-invalid-inputs", () =>
        {
            Expect(() => GradientDescent.Sgd(null!, [1.0], 0.1)).ToThrow<ArgumentNullException>();
            Expect(() => GradientDescent.Sgd([1.0], null!, 0.1)).ToThrow<ArgumentNullException>();
            Expect(() => GradientDescent.Sgd([], [], 0.1)).ToThrow<ArgumentException>();
            Expect(() => GradientDescent.Sgd([1.0], [], 0.1)).ToThrow<ArgumentException>();
        });
    }
}
