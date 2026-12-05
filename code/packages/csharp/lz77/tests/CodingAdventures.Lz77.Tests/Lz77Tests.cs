using System.Text;
using CodingAdventures.TestBootstrap.L0;
using static CodingAdventures.TestBootstrap.L0.Assertions;

namespace CodingAdventures.Lz77.Tests;

public static class Lz77Tests
{
    private static byte[] EncodeText(string value) => Encoding.UTF8.GetBytes(value);

    private static string DecodeText(byte[] value) => Encoding.UTF8.GetString(value);

    public static void Register(Suite suite)
    {
        suite.Add("Lz77Tests/EmptyInput_RoundTripsAsNoTokens", _ => { EmptyInput_RoundTripsAsNoTokens(); return Verdict.Pass; });
        suite.Add("Lz77Tests/AllIdenticalBytes_UseOverlapBackreference", _ => { AllIdenticalBytes_UseOverlapBackreference(); return Verdict.Pass; });
        suite.Add("Lz77Tests/RepeatedPair_UsesSingleBackreference", _ => { RepeatedPair_UsesSingleBackreference(); return Verdict.Pass; });
        suite.Add("Lz77Tests/Aabcbbabc_DefaultMinMatchLeavesAllLiterals", _ => { Aabcbbabc_DefaultMinMatchLeavesAllLiterals(); return Verdict.Pass; });

        suite.Add("Lz77Tests/CompressAndDecompress_RoundTripKnownInputs/empty", _ => { CompressAndDecompress_RoundTripKnownInputs(""); return Verdict.Pass; });
        suite.Add("Lz77Tests/CompressAndDecompress_RoundTripKnownInputs/single_A", _ => { CompressAndDecompress_RoundTripKnownInputs("A"); return Verdict.Pass; });
        suite.Add("Lz77Tests/CompressAndDecompress_RoundTripKnownInputs/ABCDE", _ => { CompressAndDecompress_RoundTripKnownInputs("ABCDE"); return Verdict.Pass; });
        suite.Add("Lz77Tests/CompressAndDecompress_RoundTripKnownInputs/hello_world", _ => { CompressAndDecompress_RoundTripKnownInputs("hello world"); return Verdict.Pass; });
        suite.Add("Lz77Tests/CompressAndDecompress_RoundTripKnownInputs/ABABABABAB", _ => { CompressAndDecompress_RoundTripKnownInputs("ABABABABAB"); return Verdict.Pass; });

        suite.Add("Lz77Tests/Decode_UsesInitialBufferForStreamingStyleBackreferences", _ => { Decode_UsesInitialBufferForStreamingStyleBackreferences(); return Verdict.Pass; });
        suite.Add("Lz77Tests/Encode_RespectsWindowAndMaxMatchLimits", _ => { Encode_RespectsWindowAndMaxMatchLimits(); return Verdict.Pass; });
        suite.Add("Lz77Tests/SerialiseAndDeserialise_AreInverseForTeachingFormat", _ => { SerialiseAndDeserialise_AreInverseForTeachingFormat(); return Verdict.Pass; });
        suite.Add("Lz77Tests/Decode_RejectsOffsetsBeforeTheOutputBuffer", _ => { Decode_RejectsOffsetsBeforeTheOutputBuffer(); return Verdict.Pass; });
    }

    private static void EmptyInput_RoundTripsAsNoTokens()
    {
        Expect(Lz77.Encode([])).ToHaveLength(0);
        Expect(Lz77.Decode([])).ToHaveLength(0);
    }

    private static void AllIdenticalBytes_UseOverlapBackreference()
    {
        var tokens = Lz77.Encode(EncodeText("AAAAAAA"));

        Expect(tokens.Count).ToBe(2);
        Expect(tokens[0]).ToBe(new Lz77Token(0, 0, (byte)'A'));
        Expect(tokens[1].Offset).ToBe(1);
        Expect(tokens[1].Length).ToBe(5);
        Expect(tokens[1].NextChar).ToBe((byte)'A');
        Expect(DecodeText(Lz77.Decode(tokens))).ToBe("AAAAAAA");
    }

    private static void RepeatedPair_UsesSingleBackreference()
    {
        var tokens = Lz77.Encode(EncodeText("ABABABAB"));

        Expect(tokens.Count).ToBe(3);
        Expect(tokens[0]).ToBe(new Lz77Token(0, 0, (byte)'A'));
        Expect(tokens[1]).ToBe(new Lz77Token(0, 0, (byte)'B'));
        Expect(tokens[2].Offset).ToBe(2);
        Expect(tokens[2].Length).ToBe(5);
        Expect(tokens[2].NextChar).ToBe((byte)'B');
        Expect(DecodeText(Lz77.Decode(tokens))).ToBe("ABABABAB");
    }

    private static void Aabcbbabc_DefaultMinMatchLeavesAllLiterals()
    {
        var tokens = Lz77.Encode(EncodeText("AABCBBABC"));

        Expect(tokens.Count).ToBe(9);
        foreach (var token in tokens)
        {
            Expect(token.Offset).ToBe(0);
            Expect(token.Length).ToBe(0);
        }
    }

    private static void CompressAndDecompress_RoundTripKnownInputs(string value)
    {
        var data = EncodeText(value);
        Expect(Lz77.Decompress(Lz77.Compress(data))).ToEqual(data);
    }

    private static void Decode_UsesInitialBufferForStreamingStyleBackreferences()
    {
        var result = Lz77.Decode([new Lz77Token(2, 3, (byte)'Z')], [(byte)'A', (byte)'B']);
        Expect(DecodeText(result)).ToBe("ABABAZ");
    }

    private static void Encode_RespectsWindowAndMaxMatchLimits()
    {
        var data = new byte[1000];
        Array.Fill(data, (byte)'A');
        var tokens = Lz77.Encode(data, windowSize: 100, maxMatch: 50);

        foreach (var token in tokens)
        {
            Expect(token.Offset).ToBeGreaterThanOrEqual(0);
            Expect(token.Offset).ToBeLessThanOrEqual(100);
            Expect(token.Length).ToBeGreaterThanOrEqual(0);
            Expect(token.Length).ToBeLessThanOrEqual(50);
        }
    }

    private static void SerialiseAndDeserialise_AreInverseForTeachingFormat()
    {
        var tokens = new List<Lz77Token>
        {
            new(0, 0, (byte)'A'),
            new(2, 5, (byte)'B'),
            new(1, 3, (byte)'C')
        };

        var serialised = Lz77.SerialiseTokens(tokens);
        var deserialised = Lz77.DeserialiseTokens(serialised);

        Expect(tokens.SequenceEqual(deserialised)).ToBeTrue();
    }

    private static void Decode_RejectsOffsetsBeforeTheOutputBuffer()
    {
        InvalidOperationException? caught = null;
        try
        {
            Lz77.Decode([new Lz77Token(4, 1, (byte)'A')]);
        }
        catch (InvalidOperationException ex)
        {
            caught = ex;
        }

        Expect(caught).ToNotBeNull();
        Expect(caught!.Message).ToContain("before the output buffer");
    }
}
