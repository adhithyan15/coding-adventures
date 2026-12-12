using System.Text;
using CodingAdventures.TestBootstrap.L0;
using static CodingAdventures.TestBootstrap.L0.Assertions;
using CsprngAlgorithm = CodingAdventures.Csprng.Csprng;

namespace CodingAdventures.Csprng.Tests;

/// <summary>
/// Standalone Level 0 TAP v14 test runner for <see cref="CsprngAlgorithm"/>.
/// Exercises OS entropy generation and argument validation without external test framework dependencies.
/// </summary>
public static class CsprngTests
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

        suite.Add("csprng/random-bytes-returns-requested-length-and-entropy", _ =>
        {
            var bytes = CsprngAlgorithm.RandomBytes(32);

            Expect(bytes.Length).ToBe(32);
            Expect(bytes.Any(value => value != 0)).ToBeTrue();
            return Verdict.Pass;
        });

        suite.Add("csprng/fill-random-mutates-buffer", _ =>
        {
            var buffer = new byte[32];

            CsprngAlgorithm.FillRandom(buffer);

            Expect(buffer.Any(value => value != 0)).ToBeTrue();
            return Verdict.Pass;
        });

        suite.Add("csprng/random-integers-return-values", ctx =>
        {
            _ = ctx;
            _ = CsprngAlgorithm.RandomUInt32();
            _ = CsprngAlgorithm.RandomUInt64();
            return Verdict.Pass;
        });

        suite.Add("csprng/validation-rejects-invalid-requests", _ =>
        {
            Expect(() => CsprngAlgorithm.FillRandom(null!)).ToThrow<ArgumentNullException>();
            Expect(() => CsprngAlgorithm.FillRandom([])).ToThrow<ArgumentException>();
            Expect(() => CsprngAlgorithm.RandomBytes(0)).ToThrow<ArgumentOutOfRangeException>();
            Expect(() => CsprngAlgorithm.RandomBytes(-1)).ToThrow<ArgumentOutOfRangeException>();
            return Verdict.Pass;
        });

        return suite;
    }
}
