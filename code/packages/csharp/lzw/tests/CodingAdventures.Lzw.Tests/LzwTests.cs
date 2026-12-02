using System.Buffers.Binary;
using System.Text;
using CodingAdventures.Lzw;
using CodingAdventures.TestBootstrap.L0;
using static CodingAdventures.TestBootstrap.L0.Assertions;

namespace CodingAdventures.Lzw.Tests;

public static class ConstantTests
{
    public static void Register(Suite suite)
    {
        suite.Add("ConstantTests/ConstantsMatchCmp03", _ =>
        {
            Expect(Lzw.CLEAR_CODE).ToBe(256);
            Expect(Lzw.STOP_CODE).ToBe(257);
            Expect(Lzw.INITIAL_NEXT_CODE).ToBe(258);
            Expect(Lzw.INITIAL_CODE_SIZE).ToBe(9);
            Expect(Lzw.MAX_CODE_SIZE).ToBe(16);
            return Verdict.Pass;
        });
    }
}

public static class BitIoTests
{
    public static void Register(Suite suite)
    {
        suite.Add("BitIoTests/SingleNineBitCodeRoundTrips", _ =>
        {
            var writer = new BitWriter();
            writer.Write(256, 9);
            writer.Flush();

            var reader = new BitReader(writer.ToArray());
            Expect(reader.Read(9)).ToBe(256);
            return Verdict.Pass;
        });

        suite.Add("BitIoTests/MultipleNineBitCodesRoundTrip", _ =>
        {
            var writer = new BitWriter();
            foreach (var code in new[] { Lzw.CLEAR_CODE, 65, 66, 258, Lzw.STOP_CODE })
            {
                writer.Write(code, 9);
            }

            writer.Flush();
            var reader = new BitReader(writer.ToArray());

            Expect(reader.Read(9)).ToBe(Lzw.CLEAR_CODE);
            Expect(reader.Read(9)).ToBe(65);
            Expect(reader.Read(9)).ToBe(66);
            Expect(reader.Read(9)).ToBe(258);
            Expect(reader.Read(9)).ToBe(Lzw.STOP_CODE);
            return Verdict.Pass;
        });

        suite.Add("BitIoTests/ExhaustedReaderThrows", _ =>
        {
            var reader = new BitReader([]);
            Expect(() => reader.Read(9)).ToThrow<InvalidOperationException>();
            return Verdict.Pass;
        });
    }
}

public static class EncodeDecodeCodeTests
{
    private static byte[] Bytes(string value) => Encoding.UTF8.GetBytes(value);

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
        suite.Add("EncodeDecodeCodeTests/EmptyInputEncodesToClearAndStop", _ =>
        {
            var (codes, originalLength) = Lzw.EncodeCodes([]);
            Expect(originalLength).ToBe(0);
            Expect(codes).ToEqual(new[] { Lzw.CLEAR_CODE, Lzw.STOP_CODE });
            return Verdict.Pass;
        });

        suite.Add("EncodeDecodeCodeTests/AbEncodesToExpectedVector", _ =>
        {
            var (codes, _) = Lzw.EncodeCodes(Bytes("AB"));
            Expect(codes).ToEqual(new[] { Lzw.CLEAR_CODE, 65, 66, Lzw.STOP_CODE });
            return Verdict.Pass;
        });

        suite.Add("EncodeDecodeCodeTests/AbababEncodesToExpectedVector", _ =>
        {
            var (codes, _) = Lzw.EncodeCodes(Bytes("ABABAB"));
            Expect(codes).ToEqual(new[] { Lzw.CLEAR_CODE, 65, 66, 258, 258, Lzw.STOP_CODE });
            return Verdict.Pass;
        });

        suite.Add("EncodeDecodeCodeTests/AaaaaaaEncodesToTrickyTokenVector", _ =>
        {
            var (codes, _) = Lzw.EncodeCodes(Bytes("AAAAAAA"));
            Expect(codes).ToEqual(new[] { Lzw.CLEAR_CODE, 65, 258, 259, 65, Lzw.STOP_CODE });
            return Verdict.Pass;
        });

        suite.Add("EncodeDecodeCodeTests/AbababDecodesFromExpectedVector", _ =>
        {
            var decoded = Lzw.DecodeCodes([Lzw.CLEAR_CODE, 65, 66, 258, 258, Lzw.STOP_CODE]);
            Expect(decoded).ToEqual(Bytes("ABABAB"));
            return Verdict.Pass;
        });

        suite.Add("EncodeDecodeCodeTests/TrickyTokenVectorDecodes", _ =>
        {
            var decoded = Lzw.DecodeCodes([Lzw.CLEAR_CODE, 65, 258, 259, 65, Lzw.STOP_CODE]);
            Expect(decoded).ToEqual(Bytes("AAAAAAA"));
            return Verdict.Pass;
        });

        suite.Add("EncodeDecodeCodeTests/ClearResetsDictionary", _ =>
        {
            var decoded = Lzw.DecodeCodes([Lzw.CLEAR_CODE, 65, Lzw.CLEAR_CODE, 66, Lzw.STOP_CODE]);
            Expect(decoded).ToEqual(Bytes("AB"));
            return Verdict.Pass;
        });

        suite.Add("EncodeDecodeCodeTests/InvalidCodeThrows", _ =>
        {
            var error = ExpectThrows<InvalidOperationException>(() => Lzw.DecodeCodes([Lzw.CLEAR_CODE, 9999, 65, Lzw.STOP_CODE]));
            Expect(error.Message).ToContain("invalid LZW code");
            return Verdict.Pass;
        });
    }
}

public static class PackUnpackTests
{
    public static void Register(Suite suite)
    {
        suite.Add("PackUnpackTests/HeaderStoresOriginalLengthBigEndian", _ =>
        {
            var packed = Lzw.PackCodes([Lzw.CLEAR_CODE, Lzw.STOP_CODE], 42);
            Expect(BinaryPrimitives.ReadUInt32BigEndian(packed.AsSpan(0, 4))).ToBe(42u);
            return Verdict.Pass;
        });

        suite.Add("PackUnpackTests/AbababCodesRoundTripThroughWireFormat", _ =>
        {
            var codes = new List<int> { Lzw.CLEAR_CODE, 65, 66, 258, 258, Lzw.STOP_CODE };
            var packed = Lzw.PackCodes(codes, 6);
            var (unpacked, originalLength) = Lzw.UnpackCodes(packed);

            Expect(originalLength).ToBe(6);
            Expect(unpacked).ToEqual(codes);
            return Verdict.Pass;
        });

        suite.Add("PackUnpackTests/TruncatedDataDoesNotCrashUnpack", _ =>
        {
            var (codes, originalLength) = Lzw.UnpackCodes([0, 0]);
            Expect(codes).ToHaveLength(0);
            Expect(originalLength).ToBe(0);
            return Verdict.Pass;
        });
    }
}

public static class CompressDecompressTests
{
    private static byte[] Bytes(string value) => Encoding.UTF8.GetBytes(value);

    public static void Register(Suite suite)
    {
        (string Id, string Value)[] roundTripCases =
        [
            ("empty", string.Empty),
            ("A", "A"),
            ("AB", "AB"),
            ("ABABAB", "ABABAB"),
            ("AAAAAAA", "AAAAAAA"),
            ("AABABC", "AABABC")
        ];
        foreach (var (id, value) in roundTripCases)
        {
            suite.Add($"CompressDecompressTests/StringVectorsRoundTrip/{id}", _ =>
            {
                var bytes = Bytes(value);
                Expect(Lzw.Decompress(Lzw.Compress(bytes))).ToEqual(bytes);
                return Verdict.Pass;
            });
        }

        suite.Add("CompressDecompressTests/RepetitiveTextRoundTrips", _ =>
        {
            var value = Bytes(string.Concat(Enumerable.Repeat("the quick brown fox jumps over the lazy dog ", 20)));
            Expect(Lzw.Decompress(Lzw.Compress(value))).ToEqual(value);
            return Verdict.Pass;
        });

        suite.Add("CompressDecompressTests/BinaryDataRoundTrips", _ =>
        {
            var value = new byte[1024];
            for (var index = 0; index < value.Length; index++)
            {
                value[index] = (byte)(index % 256);
            }

            Expect(Lzw.Decompress(Lzw.Compress(value))).ToEqual(value);
            return Verdict.Pass;
        });

        suite.Add("CompressDecompressTests/HeaderContainsOriginalLength", _ =>
        {
            var input = Bytes("hello world");
            var compressed = Lzw.Compress(input);
            Expect(BinaryPrimitives.ReadUInt32BigEndian(compressed.AsSpan(0, 4))).ToBe((uint)input.Length);
            return Verdict.Pass;
        });
    }
}

public static class LzwTests
{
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
        ConstantTests.Register(suite);
        BitIoTests.Register(suite);
        EncodeDecodeCodeTests.Register(suite);
        PackUnpackTests.Register(suite);
        CompressDecompressTests.Register(suite);
        HostileHeadersTests.Register(suite);
        return RunMain.Run(suite, args);
    }
}
