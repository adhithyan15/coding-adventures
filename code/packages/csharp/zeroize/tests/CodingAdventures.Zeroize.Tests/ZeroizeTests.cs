using System.Text;
using CodingAdventures.TestBootstrap.L0;
using static CodingAdventures.TestBootstrap.L0.Assertions;
using ZeroizeAlgorithm = CodingAdventures.Zeroize.Zeroize;

namespace CodingAdventures.Zeroize.Tests;

/// <summary>
/// Standalone Level 0 TAP v14 test runner for <see cref="ZeroizeAlgorithm"/> and <see cref="ZeroizingBuffer"/>.
/// Exercises byte, char, and generic array clearing, idempotent disposal, and null validation
/// without external test framework dependencies.
/// </summary>
public static class ZeroizeTests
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

        suite.Add("zeroize/zeroize-bytes-clears-buffer", _ =>
        {
            var secret = new byte[] { 1, 2, 3, 4 };

            ZeroizeAlgorithm.ZeroizeBytes(secret);

            foreach (var value in secret)
            {
                Expect(value).ToBe((byte)0);
            }

            return Verdict.Pass;
        });

        suite.Add("zeroize/zeroize-chars-and-arrays-clear-buffers", _ =>
        {
            var chars = "secret".ToCharArray();
            var numbers = new[] { 1, 2, 3 };

            ZeroizeAlgorithm.ZeroizeChars(chars);
            ZeroizeAlgorithm.ZeroizeArray(numbers);

            foreach (var value in chars)
            {
                Expect(value).ToBe('\0');
            }

            foreach (var value in numbers)
            {
                Expect(value).ToBe(0);
            }

            return Verdict.Pass;
        });

        suite.Add("zeroize/disposable-buffer-zeroizes-on-dispose-and-is-idempotent", _ =>
        {
            var secret = new byte[] { 9, 8, 7 };
            var wrapper = new ZeroizingBuffer(secret);

            wrapper.Dispose();
            wrapper.Dispose();

            Expect(ReferenceEquals(secret, wrapper.Buffer)).ToBeTrue();
            foreach (var value in secret)
            {
                Expect(value).ToBe((byte)0);
            }

            return Verdict.Pass;
        });

        suite.Add("zeroize/validation-rejects-null", _ =>
        {
            Expect(() => ZeroizeAlgorithm.ZeroizeBytes(null!)).ToThrow<ArgumentNullException>();
            Expect(() => ZeroizeAlgorithm.ZeroizeChars(null!)).ToThrow<ArgumentNullException>();
            Expect(() => ZeroizeAlgorithm.ZeroizeArray<int>(null!)).ToThrow<ArgumentNullException>();
            Expect(() => new ZeroizingBuffer(null!)).ToThrow<ArgumentNullException>();
            return Verdict.Pass;
        });

        return suite;
    }
}
