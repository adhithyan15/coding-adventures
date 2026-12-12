using System.Text;
using CodingAdventures.Lz78;
using CodingAdventures.TestBootstrap.L0;
using static CodingAdventures.TestBootstrap.L0.Assertions;

namespace CodingAdventures.Lz78.Tests;

public static class Lz78Tests
{
    private static byte[] EncodeText(string value) => Encoding.UTF8.GetBytes(value);

    private static string DecodeText(byte[] value) => Encoding.UTF8.GetString(value);

    private static void ExpectSequenceEqual<T>(IReadOnlyList<T> actual, IReadOnlyList<T> expected)
    {
        Expect(actual.Count).ToBe(expected.Count);
        for (var i = 0; i < expected.Count; i++)
        {
            Expect(actual[i]).ToBe(expected[i]);
        }
    }

    private static TException ExpectThrows<TException>(Action action)
        where TException : Exception
    {
        try
        {
            action();
        }
        catch (TException ex)
        {
            return ex;
        }
        catch (Exception ex)
        {
            throw new AssertionFailedException(
                $"expected exception {typeof(TException).Name}, got {ex.GetType().Name}",
                ex.GetType(),
                typeof(TException),
                L0FailureIds.WrongError);
        }

        throw new AssertionFailedException(
            $"expected exception {typeof(TException).Name}, none thrown",
            null,
            typeof(TException),
            L0FailureIds.NoError);
    }

    public static void Register(Suite suite)
    {
        suite.Add("Lz78Tests/EmptyInput_ProducesNoTokens", _ =>
        {
            Expect(Lz78.Encode([])).ToHaveLength(0);
            Expect(Lz78.Decode([], 0)).ToHaveLength(0);
            return Verdict.Pass;
        });

        suite.Add("Lz78Tests/SingleByte_ProducesSingleLiteralToken", _ =>
        {
            var tokens = Lz78.Encode(EncodeText("A"));
            ExpectSequenceEqual(tokens, [new Lz78Token(0, (byte)'A')]);
            Expect(DecodeText(Lz78.Decode(tokens, 1))).ToBe("A");
            return Verdict.Pass;
        });

        suite.Add("Lz78Tests/Aabcbbabc_MatchesSpecVector", _ =>
        {
            var tokens = Lz78.Encode(EncodeText("AABCBBABC"));
            ExpectSequenceEqual(
                tokens,
                [
                    new Lz78Token(0, (byte)'A'),
                    new Lz78Token(1, (byte)'B'),
                    new Lz78Token(0, (byte)'C'),
                    new Lz78Token(0, (byte)'B'),
                    new Lz78Token(4, (byte)'A'),
                    new Lz78Token(4, (byte)'C')
                ]);
            Expect(DecodeText(Lz78.Decompress(Lz78.Compress(EncodeText("AABCBBABC"))))).ToBe("AABCBBABC");
            return Verdict.Pass;
        });

        suite.Add("Lz78Tests/Ababab_UsesFlushToken", _ =>
        {
            var tokens = Lz78.Encode(EncodeText("ABABAB"));
            ExpectSequenceEqual(
                tokens,
                [
                    new Lz78Token(0, (byte)'A'),
                    new Lz78Token(0, (byte)'B'),
                    new Lz78Token(1, (byte)'B'),
                    new Lz78Token(3, 0)
                ]);
            return Verdict.Pass;
        });

        (string Id, string Value)[] roundTripCases =
        [
            ("empty", string.Empty),
            ("A", "A"),
            ("ABCDE", "ABCDE"),
            ("AAAAAAA", "AAAAAAA"),
            ("ABABABAB", "ABABABAB"),
            ("hello-world", "hello world")
        ];
        foreach (var (id, value) in roundTripCases)
        {
            suite.Add($"Lz78Tests/CompressAndDecompress_RoundTripAsciiInputs/{id}", _ =>
            {
                var data = EncodeText(value);
                Expect(Lz78.Decompress(Lz78.Compress(data))).ToEqual(data);
                return Verdict.Pass;
            });
        }

        suite.Add("Lz78Tests/BinaryInputs_RoundTrip", _ =>
        {
            var data = new byte[] { 0, 0, 0, 255, 255, 0, 1, 2, 0, 1, 2 };
            Expect(Lz78.Decompress(Lz78.Compress(data))).ToEqual(data);
            return Verdict.Pass;
        });

        suite.Add("Lz78Tests/MaxDictionarySize_IsRespected", _ =>
        {
            var tokens = Lz78.Encode(EncodeText("ABCABCABCABCABC"), maxDictSize: 10);
            foreach (var token in tokens)
            {
                Expect(token.DictIndex).ToBeGreaterThanOrEqual(0);
                Expect(token.DictIndex).ToBeLessThanOrEqual(9);
            }

            return Verdict.Pass;
        });

        suite.Add("Lz78Tests/MaxDictionarySizeOne_ForcesAllLiterals", _ =>
        {
            var tokens = Lz78.Encode(EncodeText("AAAA"), maxDictSize: 1);
            foreach (var token in tokens)
            {
                Expect(token.DictIndex).ToBe(0);
            }

            return Verdict.Pass;
        });

        suite.Add("Lz78Tests/SerialiseAndDeserialise_AreSymmetric", _ =>
        {
            var tokens = new List<Lz78Token>
            {
                new(0, (byte)'A'),
                new(1, (byte)'B')
            };

            var serialised = Lz78.SerialiseTokens(tokens, 3);
            var (deserialised, originalLength) = Lz78.DeserialiseTokens(serialised);

            Expect(originalLength).ToBe(3);
            ExpectSequenceEqual(deserialised, tokens);
            return Verdict.Pass;
        });

        suite.Add("Lz78Tests/Decode_RejectsUnknownDictionaryIndex", _ =>
        {
            var error = ExpectThrows<InvalidOperationException>(() => Lz78.Decode([new Lz78Token(1, (byte)'A')]));
            Expect(error.Message).ToContain("does not exist");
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
        HostileHeadersTests.Register(suite);
        return RunMain.Run(suite, args);
    }
}
