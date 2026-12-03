using System.Buffers.Binary;
using System.Text;
using CodingAdventures.Lzss;
using CodingAdventures.TestBootstrap.L0;
using static CodingAdventures.TestBootstrap.L0.Assertions;

namespace CodingAdventures.Lzss.Tests;

public static class LzssTests
{
    private static byte[] EncodeText(string value) => Encoding.UTF8.GetBytes(value);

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
        suite.Add("LzssTests/EmptyInput_ProducesNoTokens", _ =>
        {
            Expect(Lzss.Encode([])).ToHaveLength(0);
            return Verdict.Pass;
        });

        suite.Add("LzssTests/SingleByte_ProducesLiteral", _ =>
        {
            ExpectSequenceEqual(Lzss.Encode(EncodeText("A")), [new LzssLiteral((byte)'A')]);
            return Verdict.Pass;
        });

        suite.Add("LzssTests/Aabcbbabc_MatchesSpecVectorTail", _ =>
        {
            var tokens = Lzss.Encode(EncodeText("AABCBBABC"));
            Expect(tokens.Count).ToBe(7);
            Expect(tokens[^1]).ToBe(new LzssMatch(5, 3));
            return Verdict.Pass;
        });

        suite.Add("LzssTests/Ababab_UsesMatchToken", _ =>
        {
            ExpectSequenceEqual(
                Lzss.Encode(EncodeText("ABABAB")),
                [new LzssLiteral((byte)'A'), new LzssLiteral((byte)'B'), new LzssMatch(2, 4)]);
            return Verdict.Pass;
        });

        suite.Add("LzssTests/AllSameBytes_UseSelfReferentialMatch", _ =>
        {
            ExpectSequenceEqual(
                Lzss.Encode(EncodeText("AAAAAAA")),
                [new LzssLiteral((byte)'A'), new LzssMatch(1, 6)]);
            return Verdict.Pass;
        });

        suite.Add("LzssTests/Decode_HandlesOverlappingMatches", _ =>
        {
            var output = Lzss.Decode([new LzssLiteral((byte)'A'), new LzssMatch(1, 6)], 7);
            Expect(output).ToEqual(EncodeText("AAAAAAA"));
            return Verdict.Pass;
        });

        (string Id, string Value)[] roundTripCases =
        [
            ("empty", string.Empty),
            ("A", "A"),
            ("ABCDE", "ABCDE"),
            ("AAAAAAA", "AAAAAAA"),
            ("ABABAB", "ABABAB"),
            ("AABCBBABC", "AABCBBABC"),
            ("hello-world", "hello world")
        ];
        foreach (var (id, value) in roundTripCases)
        {
            suite.Add($"LzssTests/CompressAndDecompress_RoundTripAsciiInputs/{id}", _ =>
            {
                var data = EncodeText(value);
                Expect(Lzss.Decompress(Lzss.Compress(data))).ToEqual(data);
                return Verdict.Pass;
            });
        }

        suite.Add("LzssTests/BinaryAndRepeatedData_RoundTrip", _ =>
        {
            var data = new byte[300];
            for (var index = 0; index < data.Length; index++)
            {
                data[index] = (byte)(index % 3);
            }

            Expect(Lzss.Decompress(Lzss.Compress(data))).ToEqual(data);
            return Verdict.Pass;
        });

        suite.Add("LzssTests/SerialiseAndDeserialise_AreSymmetric", _ =>
        {
            var tokens = new List<LzssToken>
            {
                new LzssLiteral((byte)'A'),
                new LzssLiteral((byte)'B'),
                new LzssMatch(2, 4)
            };

            var bytes = Lzss.SerialiseTokens(tokens, 6);
            var (recovered, originalLength) = Lzss.DeserialiseTokens(bytes);

            Expect(originalLength).ToBe(6);
            ExpectSequenceEqual(recovered, tokens);
            return Verdict.Pass;
        });

        suite.Add("LzssTests/Deserialise_CapsCraftedLargeBlockCount", _ =>
        {
            var bad = new byte[16];
            BinaryPrimitives.WriteUInt32BigEndian(bad.AsSpan(4, 4), 0x40000000);
            var output = Lzss.Decompress(bad);
            Expect(output).ToNotBeNull();
            return Verdict.Pass;
        });

        suite.Add("LzssTests/Decode_RejectsOffsetsBeforeOutputBuffer", _ =>
        {
            var error = ExpectThrows<InvalidOperationException>(() => Lzss.Decode([new LzssMatch(4, 1)]));
            Expect(error.Message).ToContain("before the output buffer");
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
